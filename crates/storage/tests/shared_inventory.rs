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
