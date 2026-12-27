use super::*;
use crate::materials::{example_filaments, Link};
use serde_json::{json, Value};

type Slots = BTreeMap<String, Option<u8>>;

/// Three plates with overlapping and disjoint material sets.
/// 1 = linked joint, 2 = body only, 3 = inlay filament only.
fn three_plates(dir: &Path) -> Result<(Bench, Slots)> {
    let mut b = Bench::create(&dir.join("plates"), true, &dir.join("library"))?;
    let [a, c] = example_filaments();
    let body = b.save_profile(a)?;
    let inlay = b.save_profile(c)?;
    let link = b.save_link(Link {
        members: [body.clone(), inlay.clone()],
        rationale: "Check temperature resolution across plates".into(),
        confirmed: true,
        ..Link::default()
    })?;
    b.pins()?;
    b.accept(b.link_preview(&link.id, 0, false, true)?)?;
    let mut next = b.design.clone();
    next.add_plate()?;
    next.add_plate()?;
    next.select(1)?;
    next.move_part("pin-1", 2)?;
    next.select(1)?;
    next.move_part("pin-2", 3)?;
    b.draft(next)?;
    b.assign(0, &inlay)?;
    let mut next = b.design.clone();
    next.select(2)?;
    b.draft(next)?;
    b.assign(0, &body)?;
    b.commit("Split into three plates")?;
    Ok((b, BTreeMap::from([(body, Some(1)), (inlay, Some(3))])))
}

#[test]
fn ordered_subset_uses_one_checkpoint_and_global_slots_and_replays_after_changes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut b, plan) = three_plates(dir.path())?;
    let rev = b.project.head()?;
    let before = b.design.bytes()?;
    let output = b.export_plates("HEAD", &[3, 1], None, &plan, dir.path())?;
    let row = b.lib.exports(b.project.id())?.remove(0);
    let receipt: Value = serde_json::from_slice(&row.manifest)?;
    assert_eq!(row.revision, rev);
    assert_eq!(receipt["plate"], 3);
    assert_eq!(receipt["plates"], json!([3, 1]));
    for (i, source) in [3, 1].into_iter().enumerate() {
        let review = &receipt["plate_reviews"][i];
        assert_eq!(review["source_plate"], source);
        assert_eq!(review["studio_plate"], i + 1);
        assert!(!review["warnings"].as_array().unwrap().is_empty());
    }
    let file = &receipt["studio"];
    assert_eq!(file["materials"][0]["slot"], 3);
    assert_eq!(file["materials"][1]["slot"], 1);
    assert_eq!(file["plates"][0]["material_indices"], json!([1]));
    assert_eq!(file["plates"][1]["material_indices"], json!([2, 1]));
    assert_eq!(file["plates"][1]["groups"].as_array().unwrap().len(), 3);
    assert_eq!(b.design.bytes()?, before);
    assert!(b.project.draft()?.is_none());

    let mut next = b.design.clone();
    next.select(1)?;
    next.move_part("pin-3", 3)?;
    b.draft(next)?;
    b.commit("Change plate membership")?;
    let replay = b.reproduce(&output.id, dir.path())?;
    assert_eq!(output.digest, replay.digest);
    assert_eq!(fs::read(output.path)?, fs::read(replay.path)?);
    Ok(())
}

#[test]
fn invalid_choices_and_cross_plate_slot_conflicts_publish_nothing() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut b, plan) = three_plates(dir.path())?;
    let out = dir.path().join("unpublished");
    let mut next = b.design.clone();
    next.add_plate()?;
    assert_eq!(next.nonempty_plates(), [1, 2, 3]);
    b.draft(next)?;
    b.commit("Leave plate four empty")?;
    for invalid in [&[][..], &[0], &[4], &[5], &[1, 2, 1], &[1; 37]] {
        assert!(b.export_plates("HEAD", invalid, None, &plan, &out).is_err());
    }
    // Each plate can use its spool on its own, but the pair must not alias.
    for duplicate in [Some(1), Some(5)] {
        let bad = plan.keys().map(|id| (id.clone(), duplicate)).collect();
        assert!(b.export_plates("HEAD", &[2, 3], None, &bad, &out).is_err());
    }
    let mut missing = plan.clone();
    missing.pop_first();
    assert!(b
        .export_plates("HEAD", &[2, 3], None, &missing, &out)
        .is_err());
    assert!(b.export_plates("HEAD", &[2], None, &plan, &out).is_err());
    assert!(b.lib.exports(b.project.id())?.is_empty());
    assert!(!out.exists());
    Ok(())
}

#[test]
fn studio_filaments_are_independent_of_the_four_tray_positions() -> Result<()> {
    let mut design = Design::new(Scene::pins());
    for part in &mut design.scene.parts {
        part.material = format!("filament-{}", part.id);
        let profile = Filament {
            id: part.material.clone(),
            ..Filament::default()
        };
        design.profiles.insert(profile.id.clone(), profile);
    }
    design.add_plate()?;
    design.select(1)?;
    design.move_part("pin-5", 2)?;
    assert_eq!(design.selected_materials(&[1])?.len(), 4);
    assert_eq!(design.selected_materials(&[2])?.len(), 1);
    assert_eq!(design.selected_materials(&[2, 1])?.len(), 5);
    assert_eq!(design.plate(), 2);
    design.scene.parts[0].material = "filament-pin-1".into();
    assert_eq!(design.selected_materials(&[2, 1])?.len(), 4);
    Ok(())
}

#[test]
fn review_restores_editor_and_checks_machine_temperature_and_late_fit_errors() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut b, plan) = three_plates(dir.path())?;
    let out = dir.path().join("unpublished");
    let mut next = b.design.clone();
    next.select(3)?;
    next.scene.printer = Printer::A1Mini;
    next.select(2)?;
    let before = next.bytes()?;
    assert!(next.resolve_plates(&[1, 3], None, &plan).is_err());
    // The link cannot be silently moved to a different printer.
    assert!(next
        .resolve_plates(&[3, 1], Some(Printer::A1Mini), &plan)
        .is_err());
    next.resolve_plates(&[3, 1], Some(Printer::A1), &plan)?;
    assert_eq!(next.bytes()?, before);
    next.select(3)?;
    next.scene.parts[0].placement.xyz[0] = 300.;
    b.draft(next)?;
    let rev = b.commit("Invalid placement on plate three")?;
    let err = b
        .export_plates(&rev, &[2, 3], Some(Printer::A1), &plan, &out)
        .err()
        .context("Expected out-of-bounds plate")?;
    assert!(err.to_string().contains("Plate 3"), "{err}");
    assert!(!out.exists());
    assert!(b.lib.exports(b.project.id())?.is_empty());

    // Incompatible values on other plates cannot block a healthy subset.
    let single = plan
        .iter()
        .filter(|(_, n)| **n == Some(1))
        .map(|(id, _)| (id.clone(), None))
        .collect();
    b.export_plates(&rev, &[2], None, &single, &out)?;

    let inlay = b.design.scene.parts[0].material.clone();
    for first in [true, false] {
        let mut sample = b.design.clone();
        let f = sample.profiles.get_mut(&inlay).unwrap();
        if first {
            f.settings.as_mut().unwrap().tuning.first_bed_c = 60;
        } else {
            f.bed_c = 60;
        }
        let profiles = sample.resolve_plates(&[2, 3], Some(Printer::A1), &plan)?;
        assert!(profiles
            .iter()
            .flat_map(|p| &p.warnings)
            .any(|w| w.contains("different bed temperatures")));
        let material = &profiles[1].materials[0];
        let filament = &profiles[1].settings.as_ref().unwrap().filaments[0];
        assert_eq!(material.revision, inlay);
        assert_eq!(
            if first {
                filament.first_bed_c
            } else {
                material.bed_c
            },
            60
        );
    }
    Ok(())
}

#[test]
fn subset_changes_only_its_trays_and_replay_never_overwrites_a_new_confirmation() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (b, plan) = three_plates(dir.path())?;
    let initial = b.export_plates("HEAD", &[1, 2, 3], None, &plan, dir.path())?;
    let read =
        || -> Result<Slots> { Ok(serde_json::from_slice(&b.lib.slot_plan("A1")?.unwrap())?) };
    let body = b.design.scene.parts[0].material.clone();
    assert_eq!(plan[&body], Some(1));
    let mut single = Slots::from([(body.clone(), Some(1))]);
    b.export("HEAD", 2, None, &single, dir.path())?;
    assert_eq!(read()?, plan);
    single.insert(body.clone(), Some(4));
    b.export("HEAD", 2, None, &single, dir.path())?;
    let moved = read()?;
    assert_eq!(moved.len(), 2);
    assert_eq!(moved[&body], Some(4));
    assert!(moved.values().any(|s| *s == Some(3)));
    assert_eq!(b.reproduce(&initial.id, dir.path())?.digest, initial.digest);
    assert_eq!(read()?, moved);
    single.insert(body.clone(), Some(3));
    b.export("HEAD", 2, None, &single, dir.path())?;
    assert_eq!(read()?, single);
    single.insert(body, None);
    b.export("HEAD", 2, None, &single, dir.path())?;
    assert_eq!(read()?, single);
    Ok(())
}

#[test]
fn cancel_and_publication_are_mutually_exclusive() -> Result<()> {
    let gate = ExportGate::default();
    assert!(gate.preparing());
    gate.cancel();
    assert!(gate.begin_publication().is_err());
    let dir = tempfile::tempdir()?;
    let (b, slots) = three_plates(dir.path())?;
    let output = dir.path().join("canceled");
    assert!(b
        .write_export(
            "HEAD",
            &[1, 2, 3],
            None,
            &slots,
            &output,
            ExportMode::Interactive(&gate)
        )
        .is_err());
    assert!(!output.exists());
    assert!(b.lib.exports(b.project.id())?.is_empty());
    let published = ExportGate::default();
    let result = b.write_export(
        "HEAD",
        &[1, 2, 3],
        None,
        &slots,
        &output,
        ExportMode::Interactive(&published),
    )?;
    published.cancel();
    assert!(!published.cancelled() && !published.preparing());
    assert!(result.path.is_file());
    assert_eq!(b.lib.exports(b.project.id())?.len(), 1);
    Ok(())
}

#[test]
fn unknown_regions_can_be_inspected_but_never_silently_flattened_or_transferred() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut b, slots) = three_plates(dir.path())?;
    let head = b.project.head()?;
    let mut doc = serde_json::to_value(&b.design)?;
    doc["schema"] = json!(crate::document::SCHEMA + 1);
    doc["newer_regions"] = json!([{"profile":"invisible-to-this-build"}]);
    let newer = b
        .project
        .commit(&serde_json::to_vec(&doc)?, "Future regions")?;
    b.reload()?;
    assert_eq!(b.design.count(), 3);
    assert!(b.writable().is_err());
    let out = dir.path().join("blocked");
    assert!(b
        .export_plates("HEAD", &[1, 2, 3], None, &slots, &out)
        .is_err());
    assert!(b.commit("lossy").is_err());
    assert_eq!(b.project.head()?, newer);
    b.project.fork("older", &head)?;
    b.reload()?;
    assert!(b.writable().is_ok());
    assert!(b
        .export_plates(&newer, &[1, 2, 3], None, &slots, &out)
        .is_err());
    assert!(b.transfer_preview(&newer, "pin-3", true).is_err());
    assert!(b.restore_preview(&newer).is_err());
    assert!(b.lib.exports(b.project.id())?.is_empty());
    assert!(!out.exists());
    let saved: Value = serde_json::from_slice(&b.project.scene(&newer)?)?;
    assert_eq!(doc, saved);
    Ok(())
}

#[test]
fn incomplete_trays_warn_and_do_not_replace_confirmed_assignments_during_export_or_replay(
) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (b, plan) = three_plates(dir.path())?;
    b.export_plates("HEAD", &[1, 2, 3], None, &plan, dir.path())?;
    let old = b.lib.slot_confirmation("A1")?.unwrap();
    let mut mixed = plan;
    *mixed.values_mut().next().unwrap() = None;
    for partial in [true, false] {
        if !partial {
            mixed.values_mut().for_each(|n| *n = None);
        }
        let result = b.export_plates("HEAD", &[2, 3], None, &mixed, dir.path())?;
        assert!(result
            .warnings
            .iter()
            .any(|m| m.contains("Multiple filaments")));
        assert!(result.warnings.iter().any(|m| m.contains("unassigned")));
        let record = b
            .lib
            .exports(b.project.id())?
            .into_iter()
            .find(|e| e.id == result.id)
            .unwrap();
        let receipt: Value = serde_json::from_slice(&record.manifest)?;
        assert_eq!(receipt["slot_plan"], json!(mixed));
        let unassigned = &receipt["studio"]["filament_review"]["unassigned_material_indices"];
        assert_eq!(
            unassigned.as_array().unwrap().len(),
            if partial { 1 } else { 2 }
        );
        assert_eq!(b.lib.slot_confirmation("A1")?.unwrap(), old);
        assert_eq!(b.reproduce(&result.id, dir.path())?.digest, result.digest);
        assert_eq!(b.lib.slot_confirmation("A1")?.unwrap(), old);
    }
    Ok(())
}

#[test]
fn linked_and_unlinked_uses_of_one_revision_cannot_export_two_different_temperatures() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    let (b, plan) = three_plates(dir.path())?;
    let mut sample = b.design.clone();
    sample.select(2)?;
    let body = sample.scene.parts[0].material.clone();
    sample.profiles.get_mut(&body).unwrap().bed_c = 58;
    let error = sample
        .resolve_plates(&[1, 2], None, &plan)
        .err()
        .context("Expected a conflicting shared revision")?;
    assert!(
        error.to_string().contains("same filament revision"),
        "{error}"
    );
    assert_eq!(sample.plate(), 2);
    Ok(())
}

#[test]
fn duplicate_plate_preserves_overrides_and_can_be_removed_undone_and_exported() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut bench, plan) = three_plates(dir.path())?;
    let mut d = bench.design.clone();
    d.select(1)?;
    d.scene.spacing_mm = 1.;
    let original = d.scene.clone();
    d.duplicate_plate()?;
    assert_eq!(d.plate(), 4);
    assert_eq!(d.scene.spacing_mm, 1.);
    assert_eq!(d.scene.parts.len(), original.parts.len());
    for (part, source) in d.scene.parts.iter().zip(&original.parts) {
        assert_ne!(part.id, source.id);
        let mut copy = part.clone();
        copy.id.clone_from(&source.id);
        assert_eq!(serde_json::to_value(copy)?, serde_json::to_value(source)?);
        assert_eq!(
            serde_json::to_value(d.links.get(&part.id))?,
            serde_json::to_value(d.links.get(&source.id))?
        );
    }
    d.scene.spacing_mm = 2.;
    d.scene.parts[0].name = "Edited copy".into();
    bench.draft(d)?;
    let before = bench.design.bytes()?;
    let mut d = bench.design.clone();
    d.remove_plate()?;
    assert_eq!(d.plate(), 3);
    bench.draft(d)?;
    bench.undo()?;
    assert_eq!(bench.design.bytes()?, before);
    assert_eq!(
        serde_json::to_value(bench.design.plates().next())?,
        serde_json::to_value(original)?
    );
    bench.commit("Duplicate the first plate")?;
    bench.export_plates("HEAD", &[1, 2, 3, 4], None, &plan, dir.path())?;
    let row = bench.lib.exports(bench.project.id())?.remove(0);
    let receipt: Value = serde_json::from_slice(&row.manifest)?;
    assert_eq!(receipt["plates"], json!([1, 2, 3, 4]));
    Ok(())
}

#[test]
fn portable_handoffs_preserve_geometry_and_replay_original_target_on_launch_failure() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    let (b, _) = three_plates(dir.path())?;
    for target in studio::Slicer::ALL.into_iter().filter(|s| s.portable()) {
        assert!(b
            .write_native("HEAD", &[1, 2], Some(target), dir.path(), ExportMode::Fresh)
            .is_err());
        for plate in [1, 2] {
            let saved = b.write_native(
                "HEAD",
                &[plate],
                Some(target),
                dir.path(),
                ExportMode::Fresh,
            )?;
            let imported = layerwork_import::read(&saved.path, 1.)?;
            assert_eq!(imported.parts.len(), if plate == 1 { 6 } else { 1 });
            if plate == 2 {
                let part = &b.design.plates().nth(1).unwrap().parts[0];
                assert_eq!(
                    part.placed_mesh().map_err(anyhow::Error::msg)?,
                    imported.parts[0].mesh
                );
            }
            assert!(b
                .launch(&saved.id, &dir.path().join("absent-slicer"))
                .is_err());
            let row = b
                .lib
                .exports(b.project.id())?
                .into_iter()
                .find(|r| r.id == saved.id)
                .unwrap();
            assert_eq!(row.state, "launch_failed");
            let receipt: Value = serde_json::from_slice(&row.manifest)?;
            assert_eq!(receipt["portable_target"], json!(target));
            let replay = b.reproduce(&saved.id, dir.path())?;
            assert_eq!(replay.digest, saved.digest);
        }
    }
    Ok(())
}
