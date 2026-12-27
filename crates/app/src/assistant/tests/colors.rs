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
fn palette_describes_incompatible_stock_but_only_compatible_colors_can_be_applied() -> Result<()> {
    let t = tempfile::tempdir()?;
    let mut b = Bench::create(&t.path().join("part"), true, t.path())?;
    let [a, c] = palette(&b)?;
    b.assign(0, &c)?;
    set_available(&b, &c, false)?;
    let [mut incompatible, _] = example_filaments();
    incompatible.settings.as_mut().unwrap().printer = Some(layerwork_domain::Printer::A1Mini);
    let other = b.save_profile(incompatible)?;
    set_available(&b, &other, true)?;
    let r = Request::capture(&b, &input(), 0, &[])?;
    let data: Value = serde_json::from_str(&r.text)?;
    let colors = data["available_colors"].as_array().unwrap();
    assert_eq!(colors.len(), 2);
    assert_eq!(colors[0]["profile_id"], a);
    assert_eq!(colors[0]["compatible"], true);
    assert_eq!(colors[1]["profile_id"], other);
    assert_eq!(colors[1]["compatible"], false);
    assert_eq!(r.shared_colors().len(), 1);
    assert!(proposal(&b, &r, recolor("pin-3", &other)).is_err());
    // The assigned revision remains visible even while it is out of stock.
    assert_eq!(data["project"]["parts"][0]["material"], c);
    assert_eq!(
        data["project"]["parts"][0]["current_colors"],
        json!({"hex":"#F2B950"})
    );
    assert!(data["materials"]["profiles"][0]["tuning"].is_object());
    for private in ["Private PLA lot", "Private shelf number"] {
        assert!(!r.text.contains(private), "{private}");
    }
    set_available(&b, &c, true)?;
    // An unavailable ID stays forbidden even if it comes back into stock.
    assert!(proposal(&b, &r, recolor("pin-3", &c)).is_err());
    let next = Request::capture(&b, &input(), 0, &[])?;
    assert!(proposal(&b, &next, recolor("pin-3", &c)).is_ok());
    Ok(())
}

#[test]
fn every_live_intent_has_context_while_only_design_and_reference_allow_color_edits() -> Result<()> {
    let t = tempfile::tempdir()?;
    let mut b = Bench::create(&t.path().join("part"), true, t.path())?;
    let [a, c] = palette(&b)?;
    b.assign(0, &a)?;
    for intent in [
        Intent::Design,
        Intent::Reference,
        Intent::Inspect,
        Intent::History,
        Intent::Test,
        Intent::Export,
        Intent::Label,
    ] {
        let options = Input {
            intent,
            reference_mm: 35.,
            hidden: "unknown".into(),
            tolerance: "unchanged".into(),
            ..input()
        };
        let r = Request::capture(&b, &options, 0, &["Selected photo".into()])?;
        let data: Value = serde_json::from_str(&r.text)?;
        assert_eq!(data["available_colors"].as_array().unwrap().len(), 2);
        assert_eq!(
            data["project"]["parts"][0]["current_colors"]["hex"],
            "#388B85"
        );
        assert!(data["history"]["commits"].is_array());
        assert!(data["tests"].is_array());
        assert!(data["materials"]["profiles"].is_array());
        let editable = matches!(intent, Intent::Design | Intent::Reference);
        assert_eq!(proposal(&b, &r, recolor("pin-3", &c)).is_ok(), editable);
        assert_eq!(
            proposal(&b, &r, bands("pin-3", &[4.], &[&a, &c])).is_ok(),
            editable
        );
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
    assert_eq!(data["project"]["parts"][0]["link"], link.id);
    assert_eq!(data["materials"]["links"][0]["members"], json!([a, c]));
    assert_eq!(data["materials"]["links"][0]["common_bed"], json!([55, 55]));
    assert!(data["materials"]["process"]["settings"].is_object());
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
        recolor("unseen", &a),
        bands("unseen", &[4.], &[&a, &c]),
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
    let r = Request::capture(&b, &input(), 0, &[])?;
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
fn large_palettes_keep_distinct_spool_ids_without_filters() -> Result<()> {
    let t = tempfile::tempdir()?;
    let b = Bench::create(&t.path().join("part"), true, t.path())?;
    for n in 1..=129 {
        let f = Filament {
            name: format!("PLA sample {n}"),
            ..Filament::default()
        };
        b.save_profile(f)?;
    }
    let r = Request::capture(&b, &input(), 0, &[])?;
    let choices = r.shared_colors();
    assert_eq!(choices.len(), 129);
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
    let r = Request::capture(&b, &input(), 0, &[])?;
    let split = bands("pin-3", &[4., 8., 12.], &[&a, &c, &third, &fourth]);
    let other = recolor("copy", &c);
    // The unchanged copy adds a fifth project filament, independent of trays.
    let fifth = proposal(&b, &r, split.clone())?;
    assert_eq!(fifth.next.used().len(), 5);
    assert!(fifth
        .warnings
        .iter()
        .any(|w| w.contains("Multiple filaments")));
    assert!(!fifth.warnings.iter().any(|w| w.contains("unassigned")));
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

#[test]
fn a_final_plate_still_reports_material_advisories_from_a_previous_one() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut b = Bench::create(&temp.path().join("Colors"), true, temp.path())?;
    let [a, c] = palette(&b)?;
    let extra = |hex: &str| {
        b.save_profile(Filament {
            color: hex.into(),
            ..Default::default()
        })
    };
    let (red, blue) = (extra("#E22021")?, extra("#203EC0")?);
    let mut next = b.design.clone();
    next.apply_edit(Edit::Duplicate {
        id: "pin-3".into(),
        new_id: "copy".into(),
        offset_mm: [36., 0., 0.],
    })?;
    b.draft(next)?;
    let r = Request::capture(&b, &input(), 0, &[])?;
    let ops = json!([bands("pin-3",&[4.,8.,12.],&[&a,&c,&red,&blue]),{"tool":"add_plate"},
        {"tool":"add_box","name":"Test","xyz":[20,20,0],"size_mm":[12,12,10]}]);
    let Answer::Draft(review) = r.interpret(&b, &reply(&r, ops, &["pin-3"]))? else {
        bail!("Expected a multi-plate preview");
    };
    assert!(review
        .warnings
        .iter()
        .any(|w| w.contains("Plate 1 · Multiple filaments")));
    assert_eq!(review.next.plate(), 2);
    assert_eq!(b.design.count(), 1);
    Ok(())
}

#[test]
fn compatible_colors_follow_the_target_printer_even_after_navigation() -> Result<()> {
    use layerwork_domain::Printer;
    let temp = tempfile::tempdir()?;
    let mut b = Bench::create(&temp.path().join("Two printers"), true, temp.path())?;
    let [mut f, _] = example_filaments();
    f.settings.as_mut().unwrap().printer = Some(Printer::A1);
    let id = b.save_profile(f)?;
    set_available(&b, &id, true)?;
    let mut draft = b.design.clone();
    draft.add_plate()?;
    draft.scene.printer = Printer::A1Mini;
    b.draft(draft)?;
    let r = Request::capture(&b, &input(), 0, &[])?;
    let data: Value = serde_json::from_str(&r.text)?;
    let color = data["available_colors"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["profile_id"] == id)
        .unwrap();
    assert_eq!(color["compatible"], false);
    assert_eq!(color["compatible_plates"], json!([1]));
    let ops = json!([{"tool":"select_plate","plate":1},recolor("pin-3",&id)]);
    let Answer::Draft(review) = r.interpret(&b, &reply(&r, ops, &["pin-3"]))? else {
        panic!()
    };
    assert_eq!(review.next.scene.parts[0].material, id);
    assert_eq!(b.design.plate(), 2);
    b.design.select(1)?;
    let r = Request::capture(&b, &input(), 0, &[])?;
    b.design.select(2)?;
    b.accept(proposal(&b, &r, recolor("pin-3", &id))?)?;
    assert_eq!(b.design.plate(), 1);
    assert_eq!(b.design.scene.parts[0].material, id);
    Ok(())
}

#[test]
fn shared_profile_approval_is_scoped_and_invalidated_by_parent_change() -> Result<()> {
    let t = tempfile::tempdir()?;
    let mut b = Bench::create(&t.path().join("part"), true, t.path())?;
    let mut ids = Vec::new();
    for (name, temp) in [("White", 220), ("Teal", 215)] {
        let mut f = Filament {
            name: name.into(),
            nozzle_c: temp,
            ..Default::default()
        };
        let mut props = f.properties();
        props.claims.manufacturer = "Insignia".into();
        props.claims.color = name.into();
        f.settings = Some(props);
        ids.push(b.save_profile(f)?);
    }
    let revision = b.project.scene("HEAD")?;
    let propose = |b: &Bench, profile_id: &str, scope: &str, value: u16| -> Result<Box<Pending>> {
        let request = Request::capture(b, &input(), 0, &[])?;
        let op = json!({"tool":"filament","change":{"scope":scope,"profile_id":profile_id,"field":"Nozzle","value":value}});
        let answer = request.interpret(b, &reply(&request, json!([op]), &[]))?;
        let Answer::Approval(p) = answer else {
            bail!("Shared edits must always request approval")
        };
        Ok(p)
    };
    assert!(propose(&b, "unknown", "color", 219).is_err());
    assert!(propose(&b, &ids[1], "color", 320).is_err());
    let before = b.lib.profile_records()?.len();
    drop(propose(&b, &ids[1], "color", 218)?);
    assert!(propose(&b, &ids[1], "color", 218)?.accept(&mut b).is_err());
    assert_eq!(b.lib.profile_records()?.len(), before);
    let mut teal = propose(&b, &ids[1], "color", 218)?;
    if let profile::Change::Color { value, .. } = &mut teal.profile_mut().unwrap().change {
        *value = 219.;
    }
    let mut other = Bench::create(&t.path().join("second"), true, t.path())?;
    let mut parent = propose(&other, &ids[0], "parent", 225)?;
    let plan = parent.profile_mut().unwrap().comparison()?;
    assert_eq!(plan.affected, ["White"]);
    assert_eq!(plan.exceptions, ["Teal (215 °C)"]);
    assert!(parent.apply_profile(&mut other)?);
    assert!(!teal.apply_profile(&mut b)?);
    assert!(teal.profile_mut().unwrap().refreshed);
    assert_eq!(b.lib.profile_records()?.len(), before + 2);
    assert!(teal.apply_profile(&mut b)?);
    let saved: Filament = serde_json::from_slice(&b.lib.profile_records()?[0].profile)?;
    assert_eq!(saved.name, "Teal");
    assert_eq!(saved.nozzle_c, 219);
    assert_eq!(saved.properties().inheritance.unwrap().defaults.nozzle, 225);
    assert_eq!(b.project.scene("HEAD")?, revision);
    Ok(())
}

#[test]
fn new_shared_filament_needs_review_and_rejects_injected_consent() -> Result<()> {
    let t = tempfile::tempdir()?;
    let mut b = Bench::create(&t.path().join("part"), true, t.path())?;
    let request = Request::capture(&b, &input(), 0, &[])?;
    let mut op = json!({"tool":"filament","change":{"scope":"create","name":"Teal","family":"PLA","hex":"#188080","nozzle_c":215,"bed_c":55}});
    let Answer::Approval(mut p) = request.interpret(&b, &reply(&request, json!([op]), &[]))? else {
        bail!("Expected manual approval")
    };
    op["approved"] = true.into();
    assert!(request
        .interpret(&b, &reply(&request, json!([op]), &[]))
        .is_err());
    assert!(p.apply_profile(&mut b)?);
    let saved: Filament = serde_json::from_slice(&b.lib.profile_records()?[0].profile)?;
    assert_eq!(saved.name, "Teal");
    Ok(())
}
