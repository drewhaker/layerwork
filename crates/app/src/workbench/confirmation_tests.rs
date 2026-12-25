use super::*;
use serde_json::{json, Value};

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
