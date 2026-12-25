use anyhow::Result;
use layerwork_storage::{
    digest, restore, FilamentStock, Library, MaterialTest, PrinterRevision, Project, SlotAssignment,
};
use std::{fs, path::Path};

fn seed_materials(db: &Library) -> Result<String> {
    db.save_profile("body", br##"{"color":"#332211"}"##)?;
    db.save_profile_revision("blue-1", "blue", None, b"{}")?;
    db.save_profile_revision(
        "blue-2",
        "blue",
        Some("blue-1"),
        br##"{"color":"#0055FF"}"##,
    )?;
    db.set_profile_archived("blue-1", true)?;
    db.save_stock(&FilamentStock {
        spool_label: "Blue silk – rack 3".into(),
        ..db.stock("blue")?
    })?;
    db.save_process("slow", br#"{"outer_mm_s":30}"#)?;
    db.save_link("joint", &["body".into(), "blue-2".into()], "slow", b"{}")?;
    let photo = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/test-photo.png");
    db.record_material_test(
        &MaterialTest {
            profile_id: None,
            link_id: Some("joint".into()),
            process_id: "slow".into(),
            printer: "A1".into(),
            nozzle_mm: 0.4,
            surface: "Textured PEI".into(),
            outcome: "failure".into(),
            notes: "Separated at seam".into(),
            details: b"{}".to_vec(),
        },
        Some(&photo),
    )?;
    db.confirm_slots(
        &PrinterRevision::nominal("A1")?.revision_id,
        &[SlotAssignment {
            slot: Some(2),
            profile_revision_id: "blue-2".into(),
            color: "#0055FF".into(),
        }],
    )?;
    db.save_slot_plan("legacy", br#"["body"]"#)?;
    db.save_label_photo(&photo)
}

#[test]
fn recovered_project_backs_up_its_own_receipts_and_current_shared_filaments() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let original = Project::create(&root.join("original"), "Test rack", b"{}")?;
    let live = Library::open(&root.join("live.db"))?;
    live.index_project(&original)?;
    live.save_profile("body", br##"{"color":"#332211"}"##)?;
    live.backup(&original, &root.join("first"))?;
    restore(&root.join("first"), &root.join("copy"))?;
    let project = Project::open(&root.join("copy/project"))?;
    let local = Library::open(&root.join("copy/data-home/layerwork/library.sqlite3"))?;
    local.set_archived(project.id(), true)?;
    local.save_profile("archive-only", b"{}")?;
    let old = local.inventory()?;
    let photo = seed_materials(&live)?;
    let current = live.inventory()?;

    // Same project and export IDs with different artifacts and receipts.
    for (db, name) in [(&live, "original.3mf"), (&local, "recovered.3mf")] {
        let file = root.join(name);
        fs::write(&file, name)?;
        db.record_export(
            "item",
            project.id(),
            &project.head()?,
            &file,
            &digest(name.as_bytes()),
            b"{}",
        )?;
    }
    local.export_event("item", "launch_failed", "Studio absent")?;
    let backup = root.join("combined");
    local.backup_with_materials(&project, &backup, &live)?;
    restore(&backup, &root.join("restored"))?;
    let copy = Library::open(&root.join("restored/data-home/layerwork/library.sqlite3"))?;
    let exports = copy.exports(project.id())?;
    assert_eq!(exports.len(), 1);
    exports[0].verify()?;
    assert_eq!(fs::read(&exports[0].path)?, b"recovered.3mf");
    assert_eq!(exports[0].state, "launch_failed");
    assert!(copy.recent_projects()?[0].archived);
    assert_eq!(copy.inventory()?, current);
    assert_eq!(copy.profile_records()?, live.profile_records()?);
    assert_eq!(copy.processes()?, live.processes()?);
    assert_eq!(copy.links()?, live.links()?);
    assert_eq!(copy.material_tests()?, live.material_tests()?);
    assert_eq!(copy.material_photo(&photo)?, live.material_photo(&photo)?);
    assert_eq!(copy.slot_confirmation("A1")?, live.slot_confirmation("A1")?);
    assert_eq!(copy.slot_plan("legacy")?, live.slot_plan("legacy")?);
    assert_eq!(copy.printer_revisions()?, live.printer_revisions()?);
    assert_eq!(live.inventory()?, current);
    assert_eq!(local.inventory()?, old);
    Ok(())
}

#[test]
fn explicit_import_recovers_missing_spools_and_only_their_dependencies() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let source = Library::open(&root.join("archive.db"))?;
    let test_photo = seed_materials(&source)?;
    let label = source.save_reviewed_label(b"\xff\xd8\xffblue-label\xff\xd9")?;
    let orphan = source.save_reviewed_label(b"\xff\xd8\xffunused\xff\xd9")?;
    let before = source.inventory()?;
    let mut tower = source.material_tests()?.remove(0).test;
    tower.link_id = None;
    tower.profile_id = Some("blue-1".into());
    tower.notes = "On the first revision".into();
    source.record_material_test(&tower, None)?;
    let imported_tests = source.material_tests()?;
    // An observation on a known spool and its unrelated process stay behind.
    source.save_process("other", b"{}")?;
    tower.profile_id = Some("body".into());
    tower.process_id = "other".into();
    source.record_material_test(&tower, None)?;

    let live = Library::open(&root.join("live.db"))?;
    live.save_profile("body", &source.profile("body")?)?;
    live.save_profile_revision(
        "body-latest",
        "body",
        Some("body"),
        br##"{"color":"#123456"}"##,
    )?;
    live.set_profile_archived("body", true)?;
    live.save_stock(&FilamentStock {
        spool_label: "Today’s label".into(),
        ..live.stock("body")?
    })?;
    live.save_process("slow", &source.process("slow")?)?;
    tower.profile_id = Some("body-latest".into());
    tower.process_id = "slow".into();
    live.record_material_test(&tower, None)?;
    live.confirm_slots(
        &PrinterRevision::nominal("A1")?.revision_id,
        &[SlotAssignment {
            slot: Some(1),
            profile_revision_id: "body-latest".into(),
            color: "#123456".into(),
        }],
    )?;
    live.save_slot_plan("legacy", br#"["body-latest"]"#)?;
    let stock = live.stock("body")?;
    let tray = live.slot_confirmation("A1")?;
    let legacy = live.slot_plan("legacy")?;
    let tests = live.material_tests()?;
    let profiles = live.profile_records()?;

    let count = live.import_missing_materials(&source, |archive, missing| {
        assert_eq!(archive.inventory()?, before);
        assert_eq!(missing, &["blue-1".into(), "blue-2".into()].into());
        Ok([label.clone()].into())
    })?;
    assert_eq!(count, 1);
    assert_eq!(live.inventory()?.len(), 2);
    assert_eq!(live.stock("body")?, stock);
    assert_eq!(
        live.stock("blue")?,
        FilamentStock {
            available: false,
            ..source.stock("blue")?
        }
    );
    let after = live.profile_records()?;
    assert_eq!(after[..2], source.profile_records()?[..2]);
    assert_eq!(after[2..], profiles);
    assert_eq!(live.links()?, source.links()?);
    assert!(live.process("other").is_err());
    assert_eq!(live.material_tests()?, [imported_tests, tests].concat());
    assert_eq!(
        live.material_photo(&test_photo)?,
        source.material_photo(&test_photo)?
    );
    assert_eq!(live.material_photo(&label)?, source.material_photo(&label)?);
    assert!(live.material_photo(&orphan).is_err());
    assert_eq!(live.slot_confirmation("A1")?, tray);
    assert_eq!(live.slot_plan("legacy")?, legacy);
    assert_eq!(source.inventory()?, before);

    // A later restock, rename or tray confirmation must never be rolled back.
    live.save_stock(&FilamentStock {
        available: true,
        spool_label: "Replaced blue".into(),
        ..live.stock("blue")?
    })?;
    let updated = live.inventory()?;
    assert_eq!(
        live.import_missing_materials(&source, |_, _| unreachable!())?,
        0
    );
    assert_eq!(live.inventory()?, updated);
    assert_eq!(live.profile_records()?, after);
    assert_eq!(live.material_tests()?.len(), 3);
    Ok(())
}

#[test]
fn imported_checkpoint_revisions_do_not_duplicate_physical_spools() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let source = Library::open(&tmp.path().join("archive.db"))?;
    seed_materials(&source)?;
    let live = Library::open(&tmp.path().join("live.db"))?;
    live.import_profile_snapshots(&[
        ("body", source.profile("body")?),
        ("blue-2", source.profile("blue-2")?),
    ])?;
    let before = live.inventory()?;
    assert_eq!(
        live.import_missing_materials(&source, |_, _| unreachable!())?,
        0
    );
    assert_eq!(live.inventory()?, before);
    assert_eq!(live.profile_records()?.len(), 2);
    assert!(live.links()?.is_empty());
    assert!(live.material_tests()?.is_empty());
    Ok(())
}

#[test]
fn conflicts_or_invalid_evidence_roll_back_the_whole_import() -> Result<()> {
    for failure in [
        "payload",
        "path",
        "checksum",
        "process",
        "absent process",
        "revision",
        "member",
        "observation",
    ] {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("archive.db");
        let source = Library::open(&path)?;
        let test_photo = seed_materials(&source)?;
        let live = Library::open(&tmp.path().join("live.db"))?;
        let edit = rusqlite::Connection::open(&path)?;
        match failure {
            "checksum" => {
                edit.execute("UPDATE material_media SET content=?", [b"tampered"])?;
            }
            "observation" => {
                edit.execute("UPDATE test_result SET notes=?", ["x".repeat(17000)])?;
            }
            "absent process" => {
                live.save_process("slow", &source.process("slow")?)?;
                edit.execute_batch("PRAGMA foreign_keys=OFF; DELETE FROM process_revision")?;
            }
            "revision" => live.save_profile("blue-2", b"{}")?,
            "member" => live.save_profile_revision("different", "body", None, b"{}")?,
            "process" => live.save_process("slow", b"{}")?,
            _ => {}
        }
        let inventory = live.inventory()?;
        let profiles = live.profile_records()?;
        let processes = live.processes()?;
        let result = live.import_missing_materials(&source, |_, _| match failure {
            "payload" => anyhow::bail!("Unsupported profile settings"),
            "path" => Ok(["../../untrusted".into()].into()),
            _ => Ok(Default::default()),
        });
        assert!(result.is_err(), "accepted {failure}");
        assert_eq!(live.inventory()?, inventory);
        assert_eq!(live.profile_records()?, profiles);
        assert_eq!(live.processes()?, processes);
        assert!(live.links()?.is_empty());
        assert!(live.material_tests()?.is_empty());
        assert!(live.material_photo(&test_photo).is_err());
        assert!(live.slot_plan("A1")?.is_none());
    }
    Ok(())
}
