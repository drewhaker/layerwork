use super::*;

#[test]
fn one_composer_routes_questions_designs_history_tests_labels_and_exports() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let b = Bench::create(&temp.path().join("fixture"), true, temp.path())?;
    let input = Input {
        prompt: "Use this photo".into(),
        ..Default::default()
    };
    let request = Request::capture(&b, &input, 0, &["Photo 1".into()])?;
    assert_eq!(request.intent, Intent::Auto);
    assert!(request.instructions().contains("one complete JSON object"));
    assert!(request.text.contains("Return one JSON object"));
    assert!(request.instructions().contains("add_box"));
    assert!(matches!(
        request.interpret(&b, &reply(&request, json!([]), &[]))?,
        Answer::Explanation(_)
    ));
    let design = reply(&request, json!([pin(8.8)]), &["pin-3"]);
    assert!(matches!(request.interpret(&b, &design)?, Answer::Draft(_)));
    let block = format!("```json\r\n{design}\r\n```");
    assert!(matches!(request.interpret(&b, &block)?, Answer::Draft(_)));
    let wrapped = format!("\u{feff}```JSON\n{design}\n  ```");
    assert!(matches!(request.interpret(&b, &wrapped)?, Answer::Draft(_)));
    for mixed in [
        format!("Example\n{block}"),
        format!("{block}\n{block}"),
        format!("{block}\nDo this"),
        format!("{design}{design}"),
        format!(r#"{{"request_id":"other",{}"#, &design[1..]),
        json!([
            request.id,
            request.source_sha256(),
            "Preview",
            [],
            ["pin-3"],
            [pin(8.8)]
        ])
        .to_string(),
        json!({"tool":"resize_pin","id":"pin-3","shank_mm":8.8}).to_string(),
        reply(
            &request,
            json!([{"tool":"resize_pin","arguments":{"id":"pin-3","shank_mm":8.8}}]),
            &["pin-3"],
        ),
    ] {
        assert!(request.interpret(&b, &mixed).is_err());
    }
    for (op, kind) in [
        (json!({"tool":"tag","name":"baseline"}), Intent::History),
        (json!({"tool":"prepare_export"}), Intent::Export),
        (
            json!({"tool":"record_test","outcome":"success","notes":"Fits","id":"pin-3"}),
            Intent::Test,
        ),
        (
            json!({"tool":"label","fields":{"color":"Ocean blue"}}),
            Intent::Label,
        ),
    ] {
        let ids: &[&str] = if kind == Intent::Test {
            &["pin-3"]
        } else {
            &[]
        };
        let Answer::Approval(action) = request.interpret(&b, &reply(&request, json!([op]), ids))?
        else {
            panic!()
        };
        assert_eq!(action.intent(), kind);
    }
    let no_image = Request::capture(&b, &input, 0, &[])?;
    assert!(!no_image.text.contains("reply_format"));
    let label = reply(
        &no_image,
        json!([{"tool":"label","fields":{"color":"Blue"}}]),
        &[],
    );
    assert!(no_image.interpret(&b, &label).is_err());
    assert!(b.project.draft()?.is_none());
    assert!(b.project.tests("HEAD")?.is_empty());
    Ok(())
}

#[test]
fn operations_can_use_other_plates_without_borrowing_the_wrong_part_ids() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut b = Bench::create(&temp.path().join("fixture"), true, temp.path())?;
    let mut design = b.design.clone();
    design.add_plate()?;
    b.draft(design)?;
    let request = make_request(&b, Intent::Auto)?;
    let apply = |ops| request.interpret(&b, &reply(&request, ops, &["pin-3"]));
    assert!(apply(json!([pin(9.)])).is_err());
    assert!(apply(json!([{"tool":"select_plate","plate":3},pin(9.)])).is_err());
    assert!(apply(json!([{"tool":"select_plate","plate":1},pin(9.),{"tool":"select_plate","plate":2},pin(9.1)])).is_err());
    let Answer::Draft(review) = apply(json!([
        {"tool":"select_plate","plate":1},pin(9.),{"tool":"add_plate"},
        {"tool":"add_box","name":"Base","size_mm":[40,20,6],"xyz":[30,30,0]}
    ]))?
    else {
        panic!()
    };
    assert_eq!(b.design.count(), 2);
    assert_eq!(b.design.plate(), 2);
    b.accept(*review)?;
    assert_eq!(b.design.nonempty_plates(), [1, 3]);
    assert_eq!(b.design.plate(), 3);
    let original = &b.design.plates().next().unwrap().parts[0];
    assert!(matches!(original.shape,Shape::Pin(p) if p.shank_mm == 9.));
    b.undo()?;
    assert_eq!(b.design.count(), 2);
    assert_eq!(b.design.plate(), 2);
    Ok(())
}

#[test]
fn fork_before_modeling_saves_all_original_plates_and_imports_only_after_review() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut b = Bench::create(&temp.path().join("fixture"), true, temp.path())?;
    let mut second = b.design.clone();
    second.add_plate()?;
    b.draft(second)?;
    let stl = temp.path().join("assembly.stl");
    std::fs::write(
        &stl,
        include_bytes!("../../../../../fixtures/spice-rack.stl"),
    )?;
    b.accept(b.import_preview(&stl, 1., Default::default(), &Default::default())?)?;
    let original = b.design.bytes()?;
    let starting_head = b.project.head()?;
    let parent = b.project.branch()?;
    let hash = b.design.sources.values().next().unwrap().clone();
    let request = make_request(&b, Intent::Auto)?;
    let branch = |name| json!({"tool":"branch","name":name});
    let select = json!({"tool":"select_plate","plate":1});
    for bad in [
        json!([branch("invalid/name"), select, pin(9.)]),
        json!([branch("main"), select, pin(9.)]),
        json!([branch("trial"), select, pin(-5.)]),
        json!([branch("trial"), branch("two")]),
        json!([select, pin(9.), branch("trial")]),
        json!([branch("trial"),{"tool":"commit","message":"no"}]),
    ] {
        let ids: &[&str] = if bad.to_string().contains("pin-3") {
            &["pin-3"]
        } else {
            &[]
        };
        assert!(request.interpret(&b, &reply(&request, bad, ids)).is_err());
    }
    let propose = |b: &Bench, name| -> Result<_> {
        let Answer::Draft(review) = request.interpret(
            b,
            &reply(&request, json!([branch(name), select, pin(9.)]), &["pin-3"]),
        )?
        else {
            panic!()
        };
        assert!(review.branch.as_ref().unwrap().saves_checkpoint());
        Ok(*review)
    };
    drop(propose(&b, "discarded")?);
    let invalidated = propose(&b, "taken")?;
    b.project.tag("taken", "HEAD")?;
    assert!(b.accept(invalidated).is_err());
    assert_eq!(b.project.head()?, starting_head);
    assert_eq!(b.project.branch()?, parent);
    assert_eq!(
        Design::read(&b.project.draft()?.unwrap())?.bytes()?,
        original
    );
    assert!(b.project.resolve("discarded").is_err());
    b.accept(propose(&b, "trial")?)?;
    assert_eq!(b.project.branch()?, "trial");
    assert_eq!(b.project.head()?, b.project.resolve(&parent)?);
    assert_ne!(b.project.head()?, starting_head);
    assert_eq!(Design::read(&b.project.scene(&parent)?)?.bytes()?, original);
    assert_eq!(b.project.asset(&parent, &hash)?, std::fs::read(stl)?);
    assert_eq!(b.design.nonempty_plates(), [1, 2]);
    assert!(matches!(b.design.scene.parts[0].shape, Shape::Pin(p) if p.shank_mm==9.));
    assert!(b.project.draft()?.is_some());
    b.undo()?;
    assert_eq!(b.design.bytes()?, original);
    assert!(b.project.draft()?.is_none());
    Ok(())
}

#[test]
fn branch_reviews_require_a_single_transmitted_non_main_branch() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let b = Bench::create(&temp.path().join("assembly"), true, temp.path())?;
    let original = b.project.branch()?;
    let request = make_request(&b, Intent::Auto)?;
    b.project
        .create_refs(&b.project.head()?, Some("late"), None)?;
    for tool in ["merge_into_main", "delete_branch"] {
        for name in ["main", "refs/heads/main", "late", "missing", "HEAD.."] {
            let ops = json!([{"tool": tool, "name": name}]);
            assert!(request.interpret(&b, &reply(&request, ops, &[])).is_err());
        }
        let op = json!({"tool":tool, "name":original});
        for ops in [
            json!([op, op]),
            json!([{"tool":tool, "name":original,"typed":original}]),
        ] {
            assert!(request.interpret(&b, &reply(&request, ops, &[])).is_err());
        }
    }
    Ok(())
}

#[test]
fn chat_switches_only_to_reviewed_branches_and_keeps_each_draft() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut b = Bench::create(&temp.path().join("assembly"), true, temp.path())?;
    let original = b.project.branch()?;
    let mut design = b.design.clone();
    design.add_plate()?;
    b.draft(design)?;
    let draft = b.design.bytes()?;
    let request = make_request(&b, Intent::Auto)?;
    let switch = |name: &str| json!([{"tool":"switch_branch","name":name}]);
    b.project
        .create_refs(&b.project.head()?, Some("late"), None)?;
    for bad in ["HEAD..", "bad/name", &original, "late", "missing"] {
        assert!(request
            .interpret(&b, &reply(&request, switch(bad), &[]))
            .is_err());
    }
    let propose = |b: &Bench, name: &str| -> Result<_> {
        let r = make_request(b, Intent::Auto)?;
        let Answer::Approval(action) = r.interpret(b, &reply(&r, switch(name), &[]))? else {
            panic!()
        };
        assert!(action.description.contains(name));
        Ok(action)
    };
    let mut stale = propose(&b, "main")?;
    stale.destination = Some(b.project.head()?);
    assert!(stale.accept(&mut b).is_err());
    let approved = propose(&b, "main")?;
    assert_eq!(b.project.branch()?, original);
    approved.accept(&mut b)?;
    assert_eq!(b.project.branch()?, "main");
    assert!(b.project.draft()?.is_none());
    propose(&b, &original)?.accept(&mut b)?;
    assert_eq!(b.project.branch()?, original);
    assert_eq!(b.design.bytes()?, draft);
    assert!(b.project.draft()?.is_some());
    b.project
        .create_refs(&b.project.head()?, Some("holder/v2"), None)?;
    propose(&b, "holder/v2")?.accept(&mut b)?;
    assert_eq!(b.project.branch()?, "holder/v2");
    Ok(())
}
