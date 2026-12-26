use super::*;
use serde_json::{json, Value};

#[test]
fn hardware_follows_checkpoint_and_printer_override_through_export_and_replay() -> Result<()> {
    use crate::document::PrinterSetups;
    use layerwork_domain::{BuildSurface, Hardware, Nozzle};
    let dir = tempfile::tempdir()?;
    let setups = PrinterSetups {
        a1: Hardware {
            nozzle: Nozzle::Mm08,
            surface: BuildSurface::Engineering,
        },
        a1_mini: Hardware {
            nozzle: Nozzle::Mm02,
            surface: BuildSurface::Smooth,
        },
        ..Default::default()
    };
    let path = dir.path().join("pins");
    let b = Bench::create_configured(&path, true, Printer::A1, setups, dir.path())?;
    let bytes = b.project.scene("HEAD")?;
    drop(b);
    let b = Bench::open(&path, dir.path())?;
    assert_eq!(b.design.hardware, setups);
    let plan = BTreeMap::from([(Filament::default().id, Some(2))]);
    for printer in [Printer::A1, Printer::A1Mini] {
        let hardware = setups.get(printer);
        let snapshot = PrinterRevision::configured(printer_name(&printer), hardware)?;
        let artifact = b.export("HEAD", 1, Some(printer), &plan, dir.path())?;
        let record = b
            .lib
            .exports(b.project.id())?
            .into_iter()
            .find(|r| r.id == artifact.id)
            .unwrap();
        let receipt: Value = serde_json::from_slice(&record.manifest)?;
        assert_eq!(receipt["printer_snapshot"], json!(snapshot));
        let studio = &receipt["studio"];
        assert_eq!(studio["nozzle_mm"], hardware.nozzle.mm());
        assert_eq!(studio["surface"], hardware.surface.studio_name());
        assert_eq!(
            studio["settings"]["process"]["layer_height_mm"],
            hardware.nozzle.mm() / 2.
        );
        let confirmation = b.lib.slot_confirmation(printer_name(&printer))?.unwrap();
        assert_eq!(confirmation.printer_revision_id, snapshot.revision_id);
        assert_eq!(
            b.reproduce(&artifact.id, dir.path())?.digest,
            artifact.digest
        );
        assert_eq!(
            b.lib.slot_confirmation(printer_name(&printer))?,
            Some(confirmation)
        );
    }
    assert_eq!(b.project.scene("HEAD")?, bytes);
    Ok(())
}

#[test]
fn receipt_records_the_effective_printer_even_for_an_override() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let b = Bench::create(&dir.path().join("pins"), true, dir.path())?;
    let plan = BTreeMap::from([(Filament::default().id, None)]);
    b.export("HEAD", 1, Some(Printer::A1Mini), &plan, dir.path())?;
    let receipt: Value = serde_json::from_slice(&b.lib.exports(b.project.id())?[0].manifest)?;
    let nominal = PrinterRevision::nominal("A1 mini")?;
    assert_eq!(receipt["printer_snapshot"], json!(nominal));
    assert_eq!(receipt["printer"], json!(Printer::A1Mini));
    assert_eq!(receipt["slot_plan"], json!(plan));
    assert!(!nominal.keep_outs_checked);
    assert_eq!(b.design.scene.printer, Printer::A1);
    Ok(())
}

#[test]
fn receipts_before_the_printer_registry_replay_with_the_original_bytes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut b = Bench::create(&dir.path().join("pins"), true, dir.path())?;
    b.pins()?;
    let mut design = b.design.clone();
    design.add_plate()?;
    design.select(1)?;
    design.move_part("pin-1", 2)?;
    let revision = b.project.commit(&design.bytes()?, "Two plates")?;

    let id = Filament::default().id;
    let old_plan = BTreeMap::from([(id.clone(), Some(3))]);
    let current = BTreeMap::from([(id, Some(2))]);
    b.export(&revision, 1, None, &current, dir.path())?;
    let before = b.lib.slot_confirmation("A1")?;
    let mut plates = Vec::new();
    for n in [1, 2] {
        design.select(n)?;
        let mut handoff = design.resolve_materials(&old_plan)?;
        let plate = design.studio_plate(b.project.id(), &revision, &mut handoff)?;
        plates.push((plate, handoff.settings.unwrap()));
    }
    // Each serializer used a different receipt shape. None of the old
    // receipts had a printer snapshot or should re-confirm a loaded tray.
    let (first, settings) = &plates[0];
    let single = studio::write_project(dir.path(), first)?;
    let multipart = studio::write_project_with(dir.path(), first, settings)?;
    let multi = studio::write_plates_tracked(dir.path(), &plates, |_| Ok(()))?;
    for (i, file) in [single, multipart, multi].iter().enumerate() {
        let id = file.manifest["export_id"].as_str().unwrap();
        let mut receipt = json!({
            "printer":Printer::A1, "studio":file.manifest, "slot_plan":old_plan
        });
        if i > 0 {
            receipt["plate"] = json!(1);
        }
        if i == 2 {
            receipt["plates"] = json!([1, 2]);
        }
        b.lib.record_export(
            id,
            b.project.id(),
            &revision,
            &file.path,
            &file.sha256,
            &serde_json::to_vec(&receipt)?,
        )?;
        let replay = b.reproduce(id, dir.path())?;
        assert_eq!(fs::read(&file.path)?, fs::read(replay.path)?);
        assert_eq!(b.lib.slot_confirmation("A1")?, before);
        assert_eq!(
            serde_json::from_slice::<Value>(&b.lib.slot_plan("A1")?.unwrap())?,
            json!(current)
        );
    }
    Ok(())
}

#[test]
fn legacy_plans_keep_known_trays_without_guessing_conflicting_or_stale_colors() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let b = Bench::create(&dir.path().join("pins"), true, dir.path())?;
    let [a, honey] = crate::materials::example_filaments();
    let parent = b.save_profile(a)?;
    let child = b.save_revision(honey.clone(), Some(&parent), &[])?;
    let duplicate = b.save_profile(honey.clone())?;
    let stale = json!({
        child.clone(): 4, parent: 2, duplicate: 2, "missing": 3, "old": "x", "invalid": 6
    });
    b.lib.save_slot_plan("A1", &serde_json::to_vec(&stale)?)?;
    assert!(b.lib.slot_confirmation("A1")?.is_none());

    let default = Filament::default();
    let plan = BTreeMap::from([(default.id.clone(), Some(1))]);
    b.export("HEAD", 1, None, &plan, dir.path())?;
    let confirmed = b.lib.slot_confirmation("A1")?.unwrap();
    assert_eq!(
        confirmed.printer_revision_id,
        PrinterRevision::nominal("A1")?.revision_id
    );
    assert!(confirmed.confirmed_at.ends_with('Z'));
    assert_eq!(confirmed.slots.len(), 2);
    assert_eq!(confirmed.slots[0].profile_revision_id, default.id);
    assert_eq!(confirmed.slots[0].slot, Some(1));
    assert_eq!(confirmed.slots[1].profile_revision_id, child);
    assert_eq!(confirmed.slots[1].slot, Some(4));
    assert_eq!(confirmed.slots[1].color, honey.color);

    let external = BTreeMap::from([(default.id, None)]);
    b.export("HEAD", 1, Some(Printer::A1Mini), &external, dir.path())?;
    assert_eq!(b.lib.slot_confirmation("A1")?.unwrap(), confirmed);
    assert_eq!(
        b.lib.slot_confirmation("A1 mini")?.unwrap().slots[0].slot,
        None
    );
    b.export("HEAD", 1, None, &external, dir.path())?;
    let spool = b.lib.slot_confirmation("A1")?.unwrap().slots;
    assert_eq!(spool.len(), 1);
    assert_eq!(spool[0].slot, None);
    Ok(())
}

#[test]
fn transferred_profile_retains_the_saved_color_and_tuning_without_claiming_stock() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pins");
    let mut origin = Bench::create(&path, true, &dir.path().join("origin"))?;
    origin.pins()?;
    let [_, mut honey] = crate::materials::example_filaments();
    honey.settings.as_mut().unwrap().claims.lot = "Local batch 1".into();
    let id = origin.save_profile(honey)?;
    origin.assign(0, &id)?;
    let revision = origin.commit("Two colors")?;
    let saved = origin.design.profiles[&id].clone();
    drop(origin);

    let data = dir.path().join("destination");
    let mut b = Bench::open(&path, &data)?;
    assert!(b.lib.profile(&id).is_err());
    let default = Filament::default();
    assert!(b.assign(0, &default.id).is_err());
    b.lib
        .import_profile_snapshots(&[(&default.id, serde_json::to_vec(&default)?)])?;
    let example = b
        .lib
        .profile_records()?
        .into_iter()
        .find(|p| p.id == default.id)
        .unwrap();
    let mut reel = b.lib.stock(&example.filament_id)?;
    reel.available = true;
    b.lib.save_stock(&reel)?;
    b.assign(0, &default.id)?;
    let plan = BTreeMap::from([(default.id.clone(), Some(4)), (id.clone(), Some(1))]);
    let file = b.export(&revision, 1, None, &plan, dir.path())?;
    assert_eq!(
        serde_json::from_slice::<Filament>(&b.lib.profile(&id)?)?,
        saved
    );
    let confirmed = b.lib.slot_confirmation("A1")?.unwrap();
    assert_eq!(confirmed.slots[0].profile_revision_id, id);
    assert_eq!(confirmed.slots[0].color, saved.color);
    assert_eq!(confirmed.slots[1].color, default.color);
    let profile = b
        .lib
        .profile_records()?
        .into_iter()
        .find(|p| p.id == id)
        .unwrap();
    let mut stock = b.lib.stock(&profile.filament_id)?;
    assert!(!stock.is_available());
    stock.available = true;
    stock.spool_label = "My second reel".into();
    b.lib.save_stock(&stock)?;

    let swapped = BTreeMap::from([(default.id, Some(1)), (id, Some(4))]);
    b.export(&revision, 1, None, &swapped, dir.path())?;
    assert_eq!(b.lib.stock(&profile.filament_id)?, stock);
    let current = b.lib.slot_confirmation("A1")?.unwrap();
    assert_eq!(current.slots[1].color, saved.color);
    drop(b);
    let b = Bench::open(&path, &data)?;
    assert_eq!(b.reproduce(&file.id, dir.path())?.digest, file.digest);
    assert_eq!(b.lib.slot_confirmation("A1")?.unwrap(), current);
    assert_eq!(b.lib.stock(&profile.filament_id)?, stock);
    Ok(())
}

#[test]
fn conflicting_local_revision_retains_the_saved_artifact_and_previous_plan() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pins");
    let b = Bench::create(&path, true, dir.path())?;
    let original = Filament::default();
    let external = BTreeMap::from([(original.id.clone(), None)]);
    b.export("HEAD", 1, None, &external, dir.path())?;
    let before = b.lib.slot_confirmation("A1")?;
    let library = b.lib.profile_records()?;

    // Even if the local color matches, another setting may conflict. Don't
    // overwrite the local profile or falsely confirm its revision was used.
    let mut transferred = b.design.clone();
    transferred.profiles.get_mut(&original.id).unwrap().nozzle_c += 1;
    let rev = b
        .project
        .commit(&transferred.bytes()?, "Different settings")?;
    let plan = BTreeMap::from([(original.id, Some(3))]);
    let error = b
        .export(&rev, 1, None, &plan, dir.path())
        .err()
        .context("Expected a conflict")?;
    assert!(error.to_string().contains("3MF is saved"));
    let artifact = b.lib.exports(b.project.id())?.remove(0);
    assert_eq!(artifact.revision, rev);
    artifact.verify()?;
    assert!(error
        .to_string()
        .contains(&artifact.path.display().to_string()));
    assert_eq!(b.lib.profile_records()?, library);
    assert_eq!(b.lib.slot_confirmation("A1")?, before);
    assert_eq!(
        b.reproduce(&artifact.id, dir.path())?.digest,
        artifact.digest
    );
    assert_eq!(b.lib.slot_confirmation("A1")?, before);
    Ok(())
}

#[test]
fn printer_setups_round_trip_by_name_and_keep_the_original_hardware_format() -> Result<()> {
    use crate::document::PrinterSetups;
    use layerwork_domain::{BuildSurface, Nozzle};

    let old = br#"{"a1":{"nozzle_mm":0.4,"surface":"Textured PEI Plate"},"a1_mini":{"nozzle_mm":0.2,"surface":"High Temp Plate"}}"#;
    let mut setups: PrinterSetups = serde_json::from_slice(old)?;
    assert_eq!(serde_json::to_vec(&setups)?, old);
    assert!(setups.get(Printer::P1S).is_default());
    setups.get_mut(Printer::P1S).surface = BuildSurface::Cool;
    setups.get_mut(Printer::H2DPro).nozzle = Nozzle::Mm06;
    let value = serde_json::to_value(setups)?;
    assert_eq!(value["additional"]["P1S"]["surface"], "Cool Plate");
    assert_eq!(value["additional"]["H2DPro"]["nozzle_mm"], 0.6);
    assert_eq!(value["additional"].as_object().unwrap().len(), 2);
    assert_eq!(serde_json::from_value::<PrinterSetups>(value)?, setups);
    assert_eq!(setups.a1_mini.nozzle, Nozzle::Mm02);
    setups.validate()?;
    setups.get_mut(Printer::H3C).surface = BuildSurface::Smooth;
    assert!(setups.validate().is_err());
    let shadowed = json!({"additional":{"A1":{"nozzle_mm":0.4,"surface":"Cool Plate"}}});
    assert!(serde_json::from_value::<PrinterSetups>(shadowed).is_err());
    Ok(())
}
