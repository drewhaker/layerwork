//! Offline assistant responses carry the exact request ID and working hash.
//! The tests go through capture, typed interpretation and the same approval
//! path as desktop edits, without signing in or contacting a provider.
use super::*;
use crate::materials::{example_filaments, Link};

fn set_available(b: &Bench, id: &str, available: bool) -> Result<()> {
    let identity = b
        .lib
        .profile_records()?
        .into_iter()
        .find(|r| r.id == id)
        .context("Missing test profile")?
        .filament_id;
    let mut stock = b.lib.stock(&identity)?;
    stock.available = available;
    stock.spool_label = "Private shelf number".into();
    b.lib.save_stock(&stock)
}

fn palette(b: &Bench) -> Result<[String; 2]> {
    let [mut a, c] = example_filaments();
    a.settings.as_mut().unwrap().claims.lot = "Private PLA lot".into();
    let lagoon = b.save_profile(a)?;
    let honey = b.save_profile(c)?;
    for id in [&lagoon, &honey] {
        set_available(b, id, true)?;
    }
    Ok([lagoon, honey])
}

fn input() -> Input {
    Input {
        prompt: "Use my colors on this part".into(),
        include_colors: true,
        ..Default::default()
    }
}

fn recolor(id: &str, profile_id: &str) -> Value {
    json!({"tool":"recolor","id":id,"profile_id":profile_id})
}

fn bands(id: &str, offsets: &[f64], profiles: &[&str]) -> Value {
    json!({"tool":"split_colors","id":id,"axis":"Z","offsets_mm":offsets,"profile_ids":profiles})
}

fn proposal(b: &Bench, r: &Request, operation: Value) -> Result<Review> {
    let id = operation["id"].as_str().unwrap();
    match r.interpret(b, &reply(r, json!([operation]), &[id]))? {
        Answer::Draft(review) => Ok(*review),
        _ => bail!("Expected a reviewable edit"),
    }
}

#[test]
fn only_shared_eligible_colors_leave_the_library() -> Result<()> {
    let t = tempfile::tempdir()?;
    let mut b = Bench::create(&t.path().join("part"), true, t.path())?;
    let [a, c] = palette(&b)?;
    b.assign(0, &c)?;
    set_available(&b, &c, false)?;
    let [mut incompatible, _] = example_filaments();
    incompatible.settings.as_mut().unwrap().printer = Some(layerwork_domain::Printer::A1Mini);
    let other = b.save_profile(incompatible)?;
    set_available(&b, &other, true)?;
    let mut options = input();
    let r = Request::capture(&b, &options, 0, &[])?;
    let data: Value = serde_json::from_str(&r.text)?;
    assert_eq!(
        data["available_colors"],
        json!([
            {"profile_id":a,"name":"PLA+ · Lagoon","hex":"#388B85"}
        ])
    );
    assert_eq!(
        data["project"]["parts"][0]["current_colors"],
        json!({"hex":"#F2B950"})
    );
    for private in [
        &c,
        &other,
        "Private PLA lot",
        "Private shelf number",
        "Silk PLA",
        "nozzle_c",
        "tuning",
    ] {
        assert!(!r.text.contains(private), "{private}");
    }
    set_available(&b, &c, true)?;
    // An unshared ID stays forbidden even if it comes back into stock.
    assert!(proposal(&b, &r, recolor("pin-3", &c)).is_err());
    options.color_filter = "hOnEy".into();
    let filtered = Request::capture(&b, &options, 0, &[])?;
    assert!(filtered.text.contains(&c) && !filtered.text.contains(&a));
    assert!(proposal(&b, &filtered, recolor("pin-3", &a)).is_err());
    options.color_filter = "private shelf".into();
    assert!(Request::capture(&b, &options, 0, &[]).is_err());
    Ok(())
}

#[test]
fn inventory_permission_is_independent_of_profile_settings_and_intent() -> Result<()> {
    let t = tempfile::tempdir()?;
    let mut b = Bench::create(&t.path().join("part"), true, t.path())?;
    let [a, c] = palette(&b)?;
    b.assign(0, &a)?;
    for intent in [
        Intent::Design,
        Intent::Inspect,
        Intent::History,
        Intent::Test,
        Intent::Export,
        Intent::Label,
    ] {
        let options = Input {
            intent,
            include_colors: intent != Intent::Design,
            profiles: true,
            ..input()
        };
        let r = Request::capture(&b, &options, 0, &["Approved photo".into()])?;
        assert!(!r.text.contains("available_colors"));
        assert!(!r.text.contains("current_colors"));
        assert!(!r.text.contains(&c));
        assert!(proposal(&b, &r, recolor("pin-3", &a)).is_err());
        assert!(proposal(&b, &r, bands("pin-3", &[4.], &[&a, &c])).is_err());
    }
    Ok(())
}

#[test]
fn linked_pin_can_be_banded_and_recolored_only_through_review() -> Result<()> {
    let t = tempfile::tempdir()?;
    let mut b = Bench::create(&t.path().join("part"), true, t.path())?;
    let [a, c] = palette(&b)?;
    let link = b.save_link(Link {
        members: [a.clone(), c.clone()],
        rationale: "Review seam".into(),
        confirmed: true,
        ..Default::default()
    })?;
    b.accept(b.link_preview(&link.id, 0, false, false)?)?;
    b.commit("Linked pin")?;
    let before = b.design.bytes()?;
    let r = Request::capture(&b, &input(), 0, &[])?;
    let data: Value = serde_json::from_str(&r.text)?;
    assert_eq!(
        data["project"]["parts"][0]["current_colors"],
        json!({"body_hex":"#388B85","inlay_hex":"#F2B950"})
    );
    let cut = bands("pin-3", &[3., 5.], &[&a, &c, &a]);
    let preview = proposal(&b, &r, cut.clone())?;
    assert!(preview.next.links.is_empty());
    assert_eq!(
        preview.next.colors["pin-3"].profiles,
        [a.clone(), c.clone(), a.clone()]
    );
    assert_eq!(preview.next.scene.parts.len(), 1);
    assert_eq!(b.design.bytes()?, before);
    assert!(b.project.draft()?.is_none());
    b.accept(preview)?;
    assert!(proposal(&b, &r, cut).is_err());
    let striped = b.design.bytes()?;
    let photo = Input {
        intent: Intent::Reference,
        reference_mm: 18.,
        hidden: "Unknown".into(),
        tolerance: "Unchanged".into(),
        ..input()
    };
    let r = Request::capture(&b, &photo, 0, &["Approved crop".into()])?;
    let data: Value = serde_json::from_str(&r.text)?;
    assert_eq!(
        data["project"]["parts"][0]["current_colors"],
        json!({"axis":"Z","offsets_mm":[3.,5.],"bands_hex":["#388B85","#F2B950","#388B85"]})
    );
    let solid = proposal(&b, &r, recolor("pin-3", &c))?;
    assert_eq!(b.design.bytes()?, striped);
    b.accept(solid)?;
    assert_eq!(b.design.scene.parts[0].material, c);
    assert!(b.design.colors.is_empty());
    b.undo()?;
    assert_eq!(b.design.bytes()?, striped);
    b.undo()?;
    assert_eq!(b.design.bytes()?, before);
    Ok(())
}

#[test]
fn invalid_cuts_and_unshared_targets_abort_the_whole_batch() -> Result<()> {
    let t = tempfile::tempdir()?;
    let mut b = Bench::create(&t.path().join("part"), true, t.path())?;
    let [a, c] = palette(&b)?;
    b.pins()?;
    b.commit("A plate with several pins")?;
    let before = b.design.bytes()?;
    let r = Request::capture(&b, &input(), 0, &[])?;
    for op in [
        recolor("pin-2", &a),
        bands("pin-2", &[4.], &[&a, &c]),
        recolor("pin-1", "#F2B950"),
        bands("pin-1", &[4.], &[&a, "other-library"]),
        bands("pin-1", &[], &[&a]),
        bands("pin-1", &[4.], &[&a]),
        bands("pin-1", &[5., 4.], &[&a, &c, &a]),
        bands("pin-1", &[0.], &[&a, &c]),
        bands("pin-1", &[999.], &[&a, &c]),
        bands("pin-1", &[1., 3., 4., 5.], &[&a, &c, &a, &c, &a]),
        json!({"tool":"recolor","id":"pin-1","profile_id":c,"save":true}),
    ] {
        assert!(
            proposal(&b, &r, op.clone()).is_err(),
            "Unexpected operation accepted: {op}"
        );
    }
    let all = Input {
        full_plate: true,
        ..input()
    };
    let r = Request::capture(&b, &all, 0, &[])?;
    let invalid = reply(
        &r,
        json!([recolor("pin-1", &a), bands("pin-2", &[100.], &[&a, &c])]),
        &["pin-1", "pin-2"],
    );
    assert!(r.interpret(&b, &invalid).is_err());
    assert_eq!(b.design.bytes()?, before);
    assert!(b.project.draft()?.is_none());
    let batch = reply(
        &r,
        json!([recolor("pin-1", &c), bands("pin-2", &[4.], &[&a, &c])]),
        &["pin-1", "pin-2"],
    );
    let Answer::Draft(review) = r.interpret(&b, &batch)? else {
        panic!()
    };
    b.accept(*review)?;
    assert_eq!(b.design.scene.parts[0].material, c);
    assert!(b.design.colors.contains_key("pin-2"));
    b.undo()?;
    assert_eq!(b.design.bytes()?, before);
    Ok(())
}

#[test]
fn a_second_operation_cannot_hide_a_cut_or_change_its_target() -> Result<()> {
    let t = tempfile::tempdir()?;
    let b = Bench::create(&t.path().join("part"), true, t.path())?;
    let [a, c] = palette(&b)?;
    let options = Input {
        full_plate: true,
        ..input()
    };
    let r = Request::capture(&b, &options, 0, &[])?;
    let cut = bands("pin-3", &[4.], &[&a, &c]);
    for ops in [
        json!([bands("pin-3", &[900.], &[&a, &c]), recolor("pin-3", &c)]),
        json!([cut, cut]),
        json!([recolor("pin-3", &a), recolor("pin-3", &c)]),
        json!([cut, pin(9.)]),
        json!([{"tool":"variants","id":"pin-3"}, cut]),
        json!([cut, {"tool":"arrange","spacing_mm":2}]),
    ] {
        assert!(r.interpret(&b, &reply(&r, ops, &["pin-3"])).is_err());
    }
    assert!(b.project.draft()?.is_none());
    Ok(())
}

#[test]
fn large_palettes_need_a_filter_and_separate_spools_keep_distinct_ids() -> Result<()> {
    let t = tempfile::tempdir()?;
    let b = Bench::create(&t.path().join("part"), true, t.path())?;
    for n in 1..=129 {
        let f = Filament {
            name: format!("PLA sample {n}"),
            ..Filament::default()
        };
        b.save_profile(f)?;
    }
    assert!(Request::capture(&b, &input(), 0, &[]).is_err());
    let options = Input {
        color_filter: "sample 12".into(),
        ..input()
    };
    let r = Request::capture(&b, &options, 0, &[])?;
    let choices = r.shared_colors();
    assert_eq!(choices.len(), 11);
    assert_eq!(choices[0].hex, choices[1].hex);
    assert_ne!(choices[0].profile_id, choices[1].profile_id);
    assert!(r.text.len() <= 72 * 1024);
    Ok(())
}

#[test]
fn inventory_is_rechecked_on_proposal_and_on_apply() -> Result<()> {
    let t = tempfile::tempdir()?;
    let mut b = Bench::create(&t.path().join("part"), true, t.path())?;
    let [a, c] = palette(&b)?;
    let before = b.design.bytes()?;
    let r = Request::capture(&b, &input(), 0, &[])?;
    let op = bands("pin-3", &[4.], &[&a, &c]);
    let review = proposal(&b, &r, op.clone())?;
    set_available(&b, &c, false)?;
    assert!(proposal(&b, &r, op).is_err());
    assert!(b.accept(review).is_err());
    let solid = proposal(&b, &r, recolor("pin-3", &a))?;
    b.lib.set_profile_archived(&a, true)?;
    assert!(b.accept(solid).is_err());
    assert_eq!(b.design.bytes()?, before);
    assert!(b.project.draft()?.is_none());
    Ok(())
}

#[test]
fn check_material_constraints_on_the_final_plate_regardless_of_operation_order() -> Result<()> {
    let t = tempfile::tempdir()?;
    let mut b = Bench::create(&t.path().join("Batch"), true, t.path())?;
    b.accept(b.edit_preview(Edit::Duplicate {
        id: "pin-3".into(),
        new_id: "copy".into(),
        offset_mm: [36., 0., 0.],
    })?)?;
    let [a, c] = palette(&b)?;
    let third = b.save_profile(Filament {
        color: "#E22021".into(),
        ..Default::default()
    })?;
    let fourth = b.save_profile(Filament {
        color: "#203EC0".into(),
        ..Default::default()
    })?;
    let options = Input {
        full_plate: true,
        ..input()
    };
    let r = Request::capture(&b, &options, 0, &[])?;
    let split = bands("pin-3", &[4., 8., 12.], &[&a, &c, &third, &fourth]);
    let other = recolor("copy", &c);
    // The unchanged copy would require the example spool as a fifth slot.
    assert!(proposal(&b, &r, split.clone()).is_err());
    let preview = |ops: Value| -> Result<Review> {
        let Answer::Draft(review) = r.interpret(&b, &reply(&r, ops, &["pin-3", "copy"]))? else {
            bail!("Expected a color proposal")
        };
        Ok(*review)
    };
    let forward = preview(json!([split, other]))?;
    let reverse = preview(json!([other, split]))?;
    assert_eq!(forward.next.bytes()?, reverse.next.bytes()?);
    assert_eq!(forward.next.used().len(), 4);
    let before = b.design.bytes()?;
    b.accept(forward)?;
    assert!(b.accept(reverse).is_err());
    b.undo()?;
    assert_eq!(before, b.design.bytes()?);
    Ok(())
}
