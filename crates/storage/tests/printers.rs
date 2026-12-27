use anyhow::Result;
use layerwork_domain::{BuildSurface, Hardware, Nozzle, Printer};
use layerwork_storage::{Library, PrinterRevision, SlotAssignment};
use rusqlite::Connection;
use serde_json::json;
use std::fs;

fn slot(id: &str, color: &str, slot: Option<u8>) -> SlotAssignment {
    SlotAssignment {
        profile_revision_id: id.into(),
        color: color.into(),
        slot,
    }
}

#[test]
fn nozzle_and_plate_combinations_roundtrip_without_replacing_old_snapshots() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("library.sqlite3");
    let db = Library::open(&path)?;
    let mut ids = std::collections::BTreeSet::new();
    for printer in Printer::ALL {
        let name = printer.studio_name();
        let nominal = PrinterRevision::nominal(name)?;
        assert_eq!(
            PrinterRevision::configured(name, Hardware::default())?,
            nominal
        );
        for nozzle in Nozzle::ALL {
            for surface in BuildSurface::ALL {
                let hardware = Hardware { nozzle, surface };
                let result = PrinterRevision::configured(name, hardware);
                assert_eq!(
                    result.is_ok(),
                    (surface.supports(printer) && printer.supports_nozzle(nozzle)),
                    "{name} {surface:?}"
                );
                if !(surface.supports(printer) && printer.supports_nozzle(nozzle)) {
                    assert!(result.is_err());
                    continue;
                }
                let snapshot = result?;
                assert_eq!(snapshot.nozzle_mm, nozzle.mm());
                assert_eq!(snapshot.surface, surface.studio_name());
                assert_eq!(snapshot.bed_polygon_mm, nominal.bed_polygon_mm);
                assert_eq!(snapshot.keep_out_polygons_mm, nominal.keep_out_polygons_mm);
                assert_eq!(snapshot.usable_z_mm, nominal.usable_z_mm);
                assert!(ids.insert(snapshot.revision_id.clone()));
                assert_eq!(db.save_printer_revision(&snapshot)?.snapshot, snapshot);
            }
        }
        assert_eq!(db.printer_revision(&nominal.revision_id)?.snapshot, nominal);
        let mut invalid = nominal;
        invalid.revision_id = "invalid".into();
        invalid.nozzle_mm = 0.5;
        assert!(db.save_printer_revision(&invalid).is_err());
    }
    drop(db);
    assert_eq!(Library::open(&path)?.printer_revisions()?.len(), ids.len());
    Ok(())
}

#[test]
fn original_printer_receipts_keep_their_serialized_bytes() -> Result<()> {
    for (name, model, edge) in [("A1", "a1", 256), ("A1 mini", "a1-mini", 180)] {
        for (nozzle, surface, revision, source) in [
            (
                Nozzle::Mm04,
                BuildSurface::Textured,
                "04-textured-pei-v1",
                "Layerwork design v1.0 p. 8 · nominal envelope · Bambu Studio 02.09.02.65",
            ),
            (
                Nozzle::Mm06,
                BuildSurface::Smooth,
                "0.6-high-temp-plate-v2",
                "Layerwork printer defaults v2 · Bambu Studio BBL machine profiles",
            ),
        ] {
            let hardware = Hardware { nozzle, surface };
            let saved = PrinterRevision::configured(name, hardware)?;
            let expected = format!(
                r#"{{"printer_id":"{name}","revision_id":"{model}-{revision}","bed_polygon_mm":[[0.0,0.0],[{edge}.0,0.0],[{edge}.0,{edge}.0],[0.0,{edge}.0]],"keep_out_polygons_mm":[],"keep_outs_checked":false,"origin":"lower-left","usable_z_mm":{edge}.0,"nozzle_mm":{},"surface":"{}","source":"{source}"}}"#,
                nozzle.mm(),
                surface.studio_name()
            );
            assert_eq!(serde_json::to_string(&saved)?, expected);
        }
    }
    Ok(())
}

#[test]
fn bed_limits_and_usable_height_are_independent() -> Result<()> {
    let mut wide = PrinterRevision::nominal("H2D")?;
    assert_eq!(
        wide.bed_polygon_mm,
        [[0., 0.], [350., 0.], [350., 320.], [0., 320.]]
    );
    assert_eq!(wide.usable_z_mm, 325.);
    wide.revision_id = "fixture".into();
    wide.keep_outs_checked = true;
    wide.keep_out_polygons_mm = vec![vec![[340., 310.], [350., 310.], [350., 320.]]];
    wide.validate()?;
    for point in [[351., 320.], [350., 321.], [350., f64::INFINITY]] {
        wide.keep_out_polygons_mm[0][2] = point;
        assert!(wide.validate().is_err());
    }
    wide.keep_out_polygons_mm.clear();
    wide.usable_z_mm = 350.;
    assert!(wide.validate().is_err());
    Ok(())
}

#[test]
fn new_printer_snapshots_retain_mandatory_exclusions_across_revisions() -> Result<()> {
    let corner = vec![[0., 0.], [18., 0.], [18., 28.], [0., 28.]];
    for name in ["X1", "X1 Carbon", "X1E", "P1P", "P1S"] {
        let mut trial = PrinterRevision::nominal(name)?;
        assert!(trial
            .source
            .contains("9d78c04efd9d0bb9354c1b7ee547a291c5d9f50e"));
        assert_eq!(trial.usable_z_mm, 250.);
        assert!(trial.keep_outs_checked);
        assert_eq!(trial.keep_out_polygons_mm, std::slice::from_ref(&corner));
        trial.revision_id = "local".into();
        trial
            .keep_out_polygons_mm
            .push(vec![[250., 250.], [256., 250.], [256., 256.]]);
        trial.validate()?;
        trial.keep_outs_checked = false;
        assert!(trial.validate().is_err());
        trial.keep_outs_checked = true;
        trial.keep_out_polygons_mm.remove(0);
        assert!(trial.validate().is_err());
    }
    let mut trial = PrinterRevision::nominal("A1")?;
    trial.revision_id = PrinterRevision::nominal("P1S")?.revision_id;
    assert!(trial.validate().is_err());
    Ok(())
}

#[test]
fn nominal_surfaces_are_checked_and_immutable() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("library.sqlite3");
    let db = Library::open(&path)?;
    let seeded = db.printer_revisions()?;
    assert_eq!(seeded.len(), Printer::ALL.len());
    for printer in Printer::ALL {
        let nominal = PrinterRevision::nominal(printer.studio_name())?;
        assert_eq!(db.printer_revision(&nominal.revision_id)?.snapshot, nominal);
        assert!(db.slot_confirmation(printer.studio_name())?.is_none());
    }
    for (name, edge) in [("A1", 256.), ("A1 mini", 180.)] {
        let expected = PrinterRevision::nominal(name)?;
        let printer = db.printer_revision(&expected.revision_id)?;
        assert_eq!(printer.snapshot, expected);
        assert_eq!(
            expected.bed_polygon_mm,
            [[0., 0.], [edge, 0.], [edge, edge], [0., edge]]
        );
        assert_eq!(expected.usable_z_mm, edge);
        assert_eq!(expected.nozzle_mm, 0.4);
        assert_eq!(expected.origin, "lower-left");
        assert_eq!(expected.surface, "Textured PEI Plate");
        assert!(!expected.keep_outs_checked);
        assert!(expected.keep_out_polygons_mm.is_empty());
        assert!(printer.created_at.ends_with('Z'));
        assert_eq!(db.save_printer_revision(&expected)?, printer);
    }
    let mut trial = PrinterRevision::nominal("A1")?;
    trial.source = "Workshop fixture v2".into();
    assert!(db.save_printer_revision(&trial).is_err());
    trial.revision_id = "trial-v2".into();
    trial
        .keep_out_polygons_mm
        .push(vec![[0., 1.], [30., 5.], [30., 25.], [0., 25.]]);
    assert!(db.save_printer_revision(&trial).is_err());
    trial.keep_outs_checked = true;
    let record = db.save_printer_revision(&trial)?;
    assert_eq!(db.save_printer_revision(&trial)?, record);
    trial.source = "Other source".into();
    assert!(db.save_printer_revision(&trial).is_err());
    let raw = Connection::open(&path)?;
    for statement in [
        "UPDATE printer_revision SET created_at='2026-12-25T01:00:00.000Z'",
        "DELETE FROM printer_revision",
        "INSERT OR REPLACE INTO printer_revision SELECT * FROM printer_revision",
    ] {
        assert!(raw.execute_batch(statement).is_err());
    }
    drop(raw);
    drop(db);
    assert_eq!(Library::open(&path)?.printer_revision("trial-v2")?, record);
    Ok(())
}

#[test]
fn malformed_geometry_cannot_become_a_saved_preset() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let db = Library::open(&tmp.path().join("library.sqlite3"))?;
    assert!(PrinterRevision::nominal("unknown").is_err());
    let mut trial = PrinterRevision::nominal("A1 mini")?;
    trial.revision_id = "local".into();
    trial.keep_outs_checked = true;
    for invalid in [
        vec![],
        vec![[1., 2.], [2., 4.], [3., 6.]],
        vec![[0., 1.], [181., 1.], [0., 4.]],
        vec![[0., 1.], [f64::NAN, 3.], [0., 4.]],
        vec![[0., 0.], [5., 1.], [5., 1.], [0., 4.]],
        vec![[0., 0.], [5., 5.], [5., 0.], [0., 4.]],
    ] {
        trial.keep_out_polygons_mm = vec![invalid];
        assert!(db.save_printer_revision(&trial).is_err());
    }
    trial.keep_out_polygons_mm.clear();
    trial.usable_z_mm = 200.;
    assert!(db.save_printer_revision(&trial).is_err());
    trial.usable_z_mm = 180.;
    trial.origin = "top-right".into();
    assert!(db.save_printer_revision(&trial).is_err());
    assert_eq!(db.printer_revisions()?.len(), Printer::ALL.len());
    Ok(())
}

#[test]
fn atomic_slot_updates_preserve_previous_plan_and_other_printers() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("library.sqlite3");
    let db = Library::open(&path)?;
    let a1 = PrinterRevision::nominal("A1")?.revision_id;
    let mini = PrinterRevision::nominal("A1 mini")?.revision_id;
    db.save_profile("body", br##"{"color":"#00FFFF"}"##)?;
    db.save_profile("ring", br##"{"color":"#FFCC00"}"##)?;
    let a = slot("body", "#00FFFF", Some(1));
    let b = slot("ring", "#FFCC00", Some(3));
    let external = slot("body", "#00FFFF", None);
    let ams = db.confirm_slots(&a1, &[b.clone(), a.clone()])?;
    let spool = db.confirm_slots(&mini, std::slice::from_ref(&external))?;
    assert!(ams.confirmed_at.ends_with('Z'));
    assert_eq!(ams.slots, [a.clone(), b.clone()]);
    let map = serde_json::to_vec_pretty(&json!({"body":1,"ring":3}))?;
    assert_eq!(db.slot_plan("A1")?.as_deref(), Some(map.as_slice()));
    assert_eq!(
        db.slot_plan("A1 mini")?.unwrap(),
        serde_json::to_vec_pretty(&json!({"body":null}))?
    );
    for bad in [
        vec![],
        vec![a.clone(), external.clone()],
        vec![b.clone(), external],
        vec![slot("unknown", "#CCCCCC", Some(2))],
        vec![slot("body", "#FFFFFF", Some(4))],
        vec![slot("body", "#00FFFF", Some(0))],
        vec![slot("ring", "#FFCC00", Some(5))],
        vec![slot("body", "invalid", Some(2))],
        vec![a.clone(), slot("ring", "#FFCC00", Some(1))],
        vec![a.clone(), slot("body", "#00FFFF", Some(2))],
    ] {
        assert!(db.confirm_slots(&a1, &bad).is_err());
        assert_eq!(db.slot_confirmation("A1")?.as_ref(), Some(&ams));
        assert_eq!(db.slot_plan("A1")?.as_deref(), Some(map.as_slice()));
    }
    db.set_profile_archived("body", true)?;
    drop(db);
    let db = Library::open(&path)?;
    assert_eq!(db.slot_confirmation("A1 mini")?, Some(spool.clone()));
    assert_eq!(db.slot_confirmation("A1")?, Some(ams));
    db.save_slot_plan("A1", br#"{"other": 1}"#)?;
    assert_eq!(db.slot_confirmation("A1")?, None);
    assert_eq!(db.slot_confirmation("A1 mini")?, Some(spool));
    let raw = Connection::open(&path)?;
    assert!(!raw.prepare("PRAGMA foreign_key_check")?.exists([])?);
    Ok(())
}

#[test]
fn clearing_a_plan_removes_its_assignments_but_keeps_profiles_and_other_printers() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("library.sqlite3");
    let db = Library::open(&path)?;
    let a1 = PrinterRevision::nominal("A1")?.revision_id;
    let mini = PrinterRevision::nominal("A1 mini")?.revision_id;
    db.save_profile("body", br##"{"color":"#00FFFF"}"##)?;
    db.confirm_slots(&a1, &[slot("body", "#00FFFF", Some(3))])?;
    let spool = db.confirm_slots(&mini, &[slot("body", "#00FFFF", None)])?;
    assert!(db.clear_slot_plan("unknown").is_err());
    assert!(db.slot_confirmation("A1")?.is_some());
    db.clear_slot_plan("A1")?;
    db.clear_slot_plan("A1")?;
    assert!(db.slot_plan("A1")?.is_none());
    assert!(db.slot_confirmation("A1")?.is_none());
    let raw = Connection::open(&path)?;
    assert!(!raw
        .prepare("SELECT 1 FROM slot_assignment WHERE printer_id='A1'")?
        .exists([])?);
    db.save_slot_plan("A1", br#"{"body":3}"#)?;
    db.clear_slot_plan("A1")?;
    drop(db);
    let db = Library::open(&path)?;
    assert!(db.slot_plan("A1")?.is_none());
    assert_eq!(db.slot_confirmation("A1 mini")?, Some(spool));
    assert_eq!(db.profiles()?.len(), 1);
    Ok(())
}

#[test]
fn v8_upgrade_preserves_every_bambu_snapshot_and_adds_prusa_models() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("library.sqlite3");
    let raw = Connection::open(&path)?;
    for migration in [
        include_str!("../migrations/001-library.sql"),
        include_str!("../migrations/002-projects.sql"),
        include_str!("../migrations/003-materials.sql"),
        include_str!("../migrations/004-export-publication.sql"),
        include_str!("../migrations/005-inventory.sql"),
        include_str!("../migrations/006-printers.sql"),
        include_str!("../migrations/007-stock-history.sql"),
        include_str!("../migrations/008-printer-catalog.sql"),
    ] {
        raw.execute_batch(migration)?;
    }
    let timestamp = "2024-01-01T00:00:00.000Z";
    let mut old = vec![];
    for printer in Printer::ALL
        .into_iter()
        .filter(|p| p.brand() == layerwork_domain::Brand::BambuLab)
    {
        let snapshot = PrinterRevision::nominal(printer.studio_name())?;
        raw.execute(
            "INSERT INTO printer_revision(printer_id,revision_id,profile,created_at) VALUES(?,?,?,?)",
            rusqlite::params![snapshot.printer_id,snapshot.revision_id,serde_json::to_string(&snapshot)?,timestamp],
        )?;
        old.push(snapshot);
    }
    assert_eq!(old.len(), 16);
    drop(raw);
    let db = Library::open(&path)?;
    assert_eq!(db.printer_revisions()?.len(), 25);
    for snapshot in old {
        let saved = db.printer_revision(&snapshot.revision_id)?;
        assert_eq!(saved.snapshot, snapshot);
        assert_eq!(saved.created_at, timestamp);
    }
    Ok(())
}

#[test]
fn v5_upgrade_keeps_opaque_plans_verbatim_and_does_not_infer_confirmation() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("library.sqlite3");
    let raw = Connection::open(&path)?;
    for migration in [
        include_str!("../migrations/001-library.sql"),
        include_str!("../migrations/002-projects.sql"),
        include_str!("../migrations/003-materials.sql"),
        include_str!("../migrations/004-export-publication.sql"),
        include_str!("../migrations/005-inventory.sql"),
    ] {
        raw.execute_batch(migration)?;
    }
    let plan = br#" { "body" : 2 } "#;
    raw.execute(
        "INSERT INTO slot_plan(printer_id,plan) VALUES('A1',?)",
        [plan.as_slice()],
    )?;
    drop(raw);
    let db = Library::open(&path)?;
    assert_eq!(db.slot_plan("A1")?.as_deref(), Some(plan.as_slice()));
    assert!(db.slot_confirmation("A1")?.is_none());
    assert_eq!(db.printer_revisions()?.len(), Printer::ALL.len());
    let copy = fs::read_dir(tmp.path())?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|ext| ext == "bak"))
        .unwrap();
    let old = Connection::open(copy)?;
    assert_eq!(
        old.query_row("PRAGMA user_version", [], |r| r.get::<_, i32>(0))?,
        5
    );
    assert!(old.prepare("SELECT * FROM printer_revision").is_err());
    Ok(())
}
