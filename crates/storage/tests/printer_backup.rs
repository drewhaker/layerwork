use anyhow::Result;
use layerwork_storage::{restore, Library, PrinterRevision, Project, SlotAssignment};
use serde_json::{json, Value};
use std::{fs, path::Path};

fn backup(root: &Path) -> Result<Library> {
    let library = Library::open(&root.join("library.sqlite3"))?;
    let project = Project::create(&root.join("project"), "Printer test", b"{}")?;
    let mut machine = PrinterRevision::nominal("A1 mini")?;
    machine.revision_id = "bench-mini-v2".into();
    machine.source = "Reviewed fixture v2".into();
    machine.keep_outs_checked = true;
    machine.keep_out_polygons_mm = vec![vec![[0., 0.], [0., 10.], [7., 10.], [7., 0.]]];
    library.save_printer_revision(&machine)?;
    library.save_profile("a", br##"{"color":"#ABCDEF"}"##)?;
    library.save_profile("b", br##"{"color":"#0055FF"}"##)?;
    library.confirm_slots(
        &machine.revision_id,
        &[
            SlotAssignment {
                slot: Some(1),
                profile_revision_id: "a".into(),
                color: "#ABCDEF".into(),
            },
            SlotAssignment {
                slot: Some(3),
                profile_revision_id: "b".into(),
                color: "#0055FF".into(),
            },
        ],
    )?;
    library.confirm_slots(
        &PrinterRevision::nominal("A1")?.revision_id,
        &[SlotAssignment {
            slot: None,
            profile_revision_id: "a".into(),
            color: "#ABCDEF".into(),
        }],
    )?;
    library.save_slot_plan("legacy", br#"["a","b"]"#)?;
    library.set_profile_archived("b", true)?;
    library.backup(&project, &root.join("backup"))?;
    Ok(library)
}

#[test]
fn registry_restores_original_dates_checked_areas_and_colors_with_legacy_plans() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let before = backup(root)?;
    restore(&root.join("backup"), &root.join("copy"))?;
    let after = Library::open(&root.join("copy/data-home/layerwork/library.sqlite3"))?;
    assert_eq!(before.printer_revisions()?, after.printer_revisions()?);
    assert_eq!(after.printer_revisions()?.len(), 3);
    for key in ["A1", "A1 mini", "legacy"] {
        assert_eq!(before.slot_plan(key)?, after.slot_plan(key)?);
        assert_eq!(
            before.slot_confirmation(key)?,
            after.slot_confirmation(key)?
        );
    }
    assert_eq!(after.slot_confirmation("A1 mini")?.unwrap().slots.len(), 2);
    assert_eq!(after.slot_confirmation("A1")?.unwrap().slots[0].slot, None);
    assert!(after.slot_confirmation("legacy")?.is_none());
    Ok(())
}

#[test]
fn corrupted_registry_never_publishes_a_partial_library() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let _library = backup(root)?;
    let manifest = root.join("backup/backup.json");
    let valid: Value = serde_json::from_slice(&fs::read(&manifest)?)?;
    let bad = root.join("partial");
    for (key, value) in [
        ("/printers", Value::Null),
        ("/printers/revisions", json!([])),
        ("/printers/revisions/0/created_at", json!("unknown")),
        ("/printers/revisions/0/snapshot/nozzle_mm", json!(0.8)),
        (
            "/printers/confirmations/0/printer_revision_id",
            json!("missing"),
        ),
        ("/printers/confirmations/0/confirmed_at", json!("broken")),
        ("/printers/confirmations/1/slots/1/slot", json!(1)),
        (
            "/printers/confirmations/1/slots/0/profile_revision_id",
            json!("unknown"),
        ),
        ("/printers/confirmations/1/slots/0/color", json!("#FFFF00")),
    ] {
        let mut tampered = valid.clone();
        *tampered.pointer_mut(key).unwrap() = value;
        fs::write(&manifest, serde_json::to_vec(&tampered)?)?;
        assert!(
            restore(&root.join("backup"), &bad).is_err(),
            "accepted {key}"
        );
        assert!(!bad.exists());
    }
    Ok(())
}
