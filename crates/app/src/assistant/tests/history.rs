//! Exercise the provider boundary with local JSON replies and real Git refs.
use super::*;

fn sample(root: &std::path::Path) -> Result<(Bench, String)> {
    let mut b = Bench::create(&root.join("rack"), true, root)?;
    b.pins()?;
    let mut design = b.design.clone();
    design.add_plate()?;
    for part in ["pin-3", "pin-2"] {
        design.select(1)?;
        design.move_part(part, 2)?;
    }
    let [a, c] = crate::materials::example_filaments();
    let ids = [b.save_profile(a)?, b.save_profile(c)?];
    b.set_colors(&mut design, "pin-3", Axis::Z, &[8.], &ids)?;
    design.select(1)?;
    b.draft(design)?;
    let saved = b.commit("Two plates")?;
    b.project.tag("saved-pair", &saved)?;
    let mut later = b.design.clone();
    later.select(2)?;
    later.scene.parts[0].placement.xyz[0] = 120.;
    b.draft(later)?;
    b.commit("Private later work")?;
    b.project.tag("later-tag", "HEAD")?;
    let mut draft = b.design.clone();
    draft.select(1)?;
    draft.scene.spacing_mm = 5.;
    b.draft(draft)?;
    Ok((b, saved))
}

fn input() -> Input {
    Input {
        prompt: "Branch and tag this checkpoint".into(),
        intent: Intent::History,
        ..Default::default()
    }
}

fn pair() -> Value {
    json!({"tool":"branch_and_tag","branch":"fit-trial","tag":"fit-baseline"})
}

fn pending(b: &Bench, request: &Request, op: Value) -> Result<Box<Pending>> {
    match request.interpret(b, &reply(request, json!([op]), &[]))? {
        Answer::Approval(pending) => Ok(pending),
        _ => bail!("Expected a local approval"),
    }
}

#[test]
fn historical_context_is_limited_to_the_approved_plate_part_and_ancestry() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let (b, saved) = sample(tmp.path())?;
    for (revision, part, note) in [
        (saved.as_str(), "pin-3", "Control fit"),
        (&saved, "pin-2", "Sibling fit"),
        (&saved, "pin-1", "Other plate"),
        ("HEAD", "pin-3", "Later observation"),
    ] {
        b.project
            .record_test(revision, part, "success", note, None)?;
    }
    let mut options = Input {
        include_colors: true,
        ..input()
    };
    let r = Request::capture_at(&b, &options, 0, &[], &saved, 2)?;
    assert!(r.matches(&b.base()?));
    assert!(r.shared_colors().is_empty());
    let data: Value = serde_json::from_str(&r.text)?;
    assert_eq!(
        data["source_sha256"],
        layerwork_storage::digest(&b.project.scene(&saved)?)
    );
    assert_ne!(data["source_sha256"], b.base()?.hash);
    let project = &data["project"];
    assert_eq!(project["checkpoint"], saved);
    assert_eq!(project["read_only"], true);
    assert_eq!(project["dirty"], false);
    assert!(project.get("branch").is_none());
    assert_eq!(project["plate"], 2);
    assert_eq!(project["selected_id"], "pin-3");
    assert_eq!(project["parts"].as_array().unwrap().len(), 1);
    assert_ne!(project["parts"][0]["placement"]["xyz"][0], 120.);
    for field in [
        "materials",
        "history",
        "comparison",
        "tests",
        "available_colors",
    ] {
        assert!(data.get(field).is_none());
    }
    options.tests = true;
    options.include_history = true;
    options.profiles = true;
    options.compare = "HEAD~1".into();
    let r = Request::capture_at(&b, &options, 0, &[], &saved, 2)?;
    let data: Value = serde_json::from_str(&r.text)?;
    assert_eq!(data["history"]["commits"][0][0], saved);
    assert_eq!(
        data["comparison"]["revision"],
        b.project.resolve(&format!("{saved}~1"))?
    );
    assert_eq!(data["comparison"]["matching_parts"][0]["id"], "pin-3");
    assert_eq!(data["tests"][0]["notes"], "Control fit");
    assert_eq!(
        data["materials"]["assignments"][0]["bands"]["profiles"][1]["color"],
        "#F2B950"
    );
    assert!(r.text.contains("saved-pair"));
    for private in [
        "pin-1",
        "pin-2",
        "pivot-pin",
        "later-tag",
        "Sibling fit",
        "Other plate",
        "Later observation",
        "Private later work",
    ] {
        assert!(!r.text.contains(private), "Unexpected {private}");
    }
    options.full_plate = true;
    let all = Request::capture_at(&b, &options, 0, &[], &saved, 2)?;
    assert!(all.text.contains("pin-2") && all.text.contains("Sibling fit"));
    assert!(!all.text.contains("pin-1") && !all.text.contains("Other plate"));
    options.compare = b.project.head()?;
    assert!(Request::capture_at(&b, &options, 0, &[], &saved, 2).is_err());
    Ok(())
}

#[test]
fn historical_intents_cannot_edit_or_override_the_pinned_source() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let (b, saved) = sample(tmp.path())?;
    for intent in [
        Intent::Design,
        Intent::Label,
        Intent::Reference,
        Intent::Export,
        Intent::Test,
    ] {
        assert!(Request::capture_at(&b, &Input { intent, ..input() }, 0, &[], &saved, 2).is_err());
    }
    for invalid in ["HEAD", "saved-pair", &saved[..8]] {
        assert!(Request::capture_at(&b, &input(), 0, &[], invalid, 2).is_err());
    }
    for (selected, plate) in [(0, 0), (2, 2), (0, 3)] {
        assert!(Request::capture_at(&b, &input(), selected, &[], &saved, plate).is_err());
    }
    let inspect = Request::capture_at(
        &b,
        &Input {
            intent: Intent::Inspect,
            ..input()
        },
        0,
        &[],
        &saved,
        2,
    )?;
    assert!(pending(&b, &inspect, pair()).is_err());
    assert!(matches!(
        inspect.interpret(&b, &reply(&inspect, json!([]), &[]))?,
        Answer::Explanation(_)
    ));
    let r = Request::capture_at(&b, &input(), 0, &[], &saved, 2)?;
    let mut forged: Value = serde_json::from_str(&reply(&r, json!([pair()]), &[]))?;
    forged["source_sha256"] = json!(b.base()?.hash);
    assert!(r.interpret(&b, &forged.to_string()).is_err());
    assert!(r
        .interpret(&b, &reply(&r, json!([pin(9.)]), &["pin-3"]))
        .is_err());
    for op in [
        json!({"tool":"commit","message":"Publish the draft"}),
        json!({"tool":"prepare_export"}),
        json!({"tool":"branch","name":"trial","revision":"HEAD"}),
        json!({"tool":"branch_and_tag","branch":"trial","tag":"baseline","from":"HEAD"}),
        json!({"tool":"branch_and_tag","branch":"trial","tag":"trial"}),
        json!({"tool":"branch_and_tag","branch":"trial","tag":"main"}),
        json!({"tool":"branch_and_tag","branch":"saved-pair","tag":"new-tag"}),
        json!({"tool":"branch_and_tag","branch":"bad/name","tag":"new-tag"}),
        json!({"tool":"branch_and_tag","branch":"trial","tag":"bad..name"}),
    ] {
        assert!(pending(&b, &r, op).is_err());
    }
    let two = json!([{"tool":"branch","name":"trial"},{"tool":"tag","name":"baseline"}]);
    assert!(r.interpret(&b, &reply(&r, two, &[])).is_err());
    Ok(())
}

#[test]
fn approving_a_pair_or_single_ref_preserves_the_live_draft_and_all_plates() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let (mut b, saved) = sample(tmp.path())?;
    let draft = b.project.draft()?;
    let bytes = b.design.bytes()?;
    let current = b.project.head()?;
    for (op, branch, tag) in [
        (pair(), Some("fit-trial"), Some("fit-baseline")),
        (
            json!({"tool":"branch","name":"single"}),
            Some("single"),
            None,
        ),
        (json!({"tool":"tag","name":"mark"}), None, Some("mark")),
    ] {
        let r = Request::capture_at(&b, &input(), 0, &[], &saved, 2)?;
        let action = pending(&b, &r, op.clone())?;
        let duplicate = pending(&b, &r, op)?;
        let plan = action.history_plan().unwrap();
        assert_eq!(
            (plan.branch, plan.tag, plan.revision),
            (branch, tag, saved.as_str())
        );
        assert!(action.description.contains(&saved));
        for name in branch.into_iter().chain(tag) {
            assert!(b.project.resolve(name).is_err());
        }
        action.accept(&mut b)?;
        assert!(duplicate.accept(&mut b).is_err());
        for name in branch.into_iter().chain(tag) {
            assert_eq!(b.project.resolve(name)?, saved);
            assert_eq!(Design::read(&b.project.scene(name)?)?.count(), 2);
        }
        assert_eq!(b.project.head()?, current);
        assert_eq!(b.project.branch()?, "pivot-pin");
        assert_eq!(b.project.draft()?, draft);
        assert_eq!(b.design.bytes()?, bytes);
        assert!(b.edits.can_undo());
    }
    b.undo()?;
    Ok(())
}

#[test]
fn stale_draft_or_late_collision_refuses_the_entire_pair() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let (mut b, saved) = sample(tmp.path())?;
    let r = Request::capture_at(&b, &input(), 0, &[], &saved, 2)?;
    let action = pending(&b, &r, pair())?;
    b.undo()?;
    assert!(pending(&b, &r, pair()).is_err());
    b.redo()?;
    assert!(action.accept(&mut b).is_err());
    let r = Request::capture_at(&b, &input(), 0, &[], &saved, 2)?;
    let action = pending(&b, &r, pair())?;
    b.project.tag("fit-baseline", "HEAD")?;
    assert!(action.accept(&mut b).is_err());
    assert!(!b.project.branches()?.contains(&"fit-trial".into()));
    assert_eq!(b.project.resolve("fit-baseline")?, b.project.head()?);
    Ok(())
}

#[test]
fn approvals_recheck_the_saved_scene_and_the_local_draft_on_disk() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let (mut b, saved) = sample(tmp.path())?;
    let r = Request::capture_at(&b, &input(), 0, &[], &saved, 2)?;
    let action = pending(&b, &r, pair())?;
    b.project.save_draft(&b.project.scene("HEAD")?)?;
    assert!(r.current(&b).is_err());
    assert!(action.accept(&mut b).is_err());

    b.reload()?;
    let r = Request::capture_at(&b, &input(), 0, &[], &saved, 2)?;
    let action = pending(&b, &r, pair())?;
    // A Git replacement can change the scene returned for an unchanged ID.
    let parent = b.project.resolve(&format!("{saved}~1"))?;
    assert!(std::process::Command::new("git")
        .current_dir(b.project.root())
        .args(["-c", "core.hooksPath=/dev/null", "replace", &saved, &parent])
        .output()?
        .status
        .success());
    assert!(r.current(&b).is_err());
    assert!(action.accept(&mut b).is_err());
    assert!(b.project.resolve("fit-trial").is_err());
    assert!(b.project.resolve("fit-baseline").is_err());
    Ok(())
}

#[test]
fn a_live_history_request_can_still_tag_and_commit_the_draft() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let (mut b, _) = sample(tmp.path())?;
    let head = b.project.head()?;
    let r = make_request(&b, Intent::History)?;
    let tag = pending(&b, &r, json!({"tool":"tag","name":"tag-only"}))?;
    assert_eq!(tag.history_plan().unwrap().revision, head);
    tag.accept(&mut b)?;
    assert_eq!(b.project.resolve("tag-only")?, head);
    let r = make_request(&b, Intent::History)?;
    pending(&b, &r, pair())?.accept(&mut b)?;
    assert_eq!(b.project.resolve("fit-trial")?, head);
    assert_eq!(b.project.resolve("fit-baseline")?, head);
    let r = make_request(&b, Intent::History)?;
    let commit = pending(&b, &r, json!({"tool":"commit","message":"New revision"}))?;
    assert!(commit.history_plan().is_none());
    commit.accept(&mut b)?;
    assert_ne!(b.project.head()?, head);
    assert!(b.project.draft()?.is_none());
    Ok(())
}

#[test]
fn a_locally_named_pair_needs_approval_and_stays_at_the_selected_revision() -> Result<()> {
    let t = tempfile::tempdir()?;
    let (mut b, saved) = sample(t.path())?;
    let original = b.base()?;
    assert!(Pending::named_pair(&b, "HEAD", "tight", "proof").is_err());
    assert!(Pending::named_pair(&b, &saved, "same", "same").is_err());
    let pending = Pending::named_pair(&b, &saved, "tight", "proof")?;
    assert!(b.project.resolve("tight").is_err());
    assert!(b.project.resolve("proof").is_err());
    assert_eq!(pending.history_plan().unwrap().revision, saved);
    pending.accept(&mut b)?;
    for name in ["tight", "proof"] {
        assert_eq!(b.project.resolve(name)?, saved);
    }
    assert_eq!(original.head, b.project.head()?);
    assert_eq!(original.hash, b.base()?.hash);
    Ok(())
}
