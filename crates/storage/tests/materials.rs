use anyhow::Result;
use layerwork_storage::{restore, Library, Project};

fn seed(db: &Library) -> Result<()> {
    db.save_profile("body", br#"{"name":"PLA+"}"#)?;
    db.save_profile("inlay", br#"{"name":"Silk PLA"}"#)?;
    db.save_process("slow", br#"{"outer_mm_s":40}"#)?;
    db.save_link(
        "joint",
        &["body".into(), "inlay".into()],
        "slow",
        br#"{"bed_c":55}"#,
    )
}

#[test]
fn exact_link_order_and_profile_lineage_survive_archival_and_restore() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let db = Library::open(&root.join("library.sqlite3"))?;
    let p = Project::create(&root.join("project"), "Rack", b"{}")?;
    seed(&db)?;
    seed(&db)?;
    let original = db.profile("body")?;
    let link = db.links()?[0].clone();
    assert_eq!(link.members, ["body", "inlay"]);
    assert_eq!(link.process_id, "slow");
    let rows = db.links()?.len();
    assert!(db
        .save_link(
            "joint",
            &["inlay".into(), "body".into()],
            "slow",
            br#"{"bed_c":55}"#
        )
        .is_err());
    assert!(db
        .save_link("invalid", &["body".into(), "missing".into()], "slow", b"{}")
        .is_err());
    assert!(db
        .save_link("duplicate", &["body".into(), "body".into()], "slow", b"{}")
        .is_err());
    assert_eq!(db.links()?.len(), rows);
    assert!(db.save_process("slow", b"{}").is_err());
    assert!(db
        .save_profile_revision("other", "inlay", Some("body"), b"{}")
        .is_err());
    assert!(db
        .save_profile_revision("other", "inlay", Some("other"), b"{}")
        .is_err());
    assert!(db
        .save_profile_revision("body", "changed", None, &original)
        .is_err());
    db.save_profile_revision("follow-up", "body", Some("body"), br#"{"bed":56}"#)?;
    db.set_profile_archived("body", true)?;
    assert_eq!(db.links()?[0], link);
    assert_eq!(db.profile("body")?, original);
    assert_eq!(db.profile_records()?[0].parent.as_deref(), Some("body"));
    assert!(db
        .profile_records()?
        .iter()
        .any(|p| p.archived && p.id == "body"));
    db.backup(&p, &root.join("archive"))?;
    restore(&root.join("archive"), &root.join("copy"))?;
    let copy = Library::open(&root.join("copy/data-home/layerwork/library.sqlite3"))?;
    assert_eq!(db.profile_records()?, copy.profile_records()?);
    assert_eq!(db.links()?, copy.links()?);
    assert_eq!(db.processes()?, copy.processes()?);
    Ok(())
}

#[test]
fn old_portable_profiles_remain_available_as_root_revisions() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let p = Project::create(&root.join("project"), "Rack", b"{}")?;
    let db = Library::open(&root.join("library.sqlite3"))?;
    db.backup(&p, &root.join("old"))?;
    let file = root.join("old/backup.json");
    let mut old: serde_json::Value = serde_json::from_slice(&std::fs::read(&file)?)?;
    old["version"] = 1.into();
    old.as_object_mut().unwrap().remove("printers");
    old.as_object_mut().unwrap().remove("materials");
    old.as_object_mut().unwrap().remove("archived");
    old["profiles"] = serde_json::json!([["example", b"{}", "2026-12-24 12:34:56"]]);
    std::fs::write(&file, serde_json::to_vec(&old)?)?;
    restore(&root.join("old"), &root.join("restored"))?;
    let copy = Library::open(&root.join("restored/data-home/layerwork/library.sqlite3"))?;
    let rev = &copy.profile_records()?[0];
    assert_eq!(rev.id, rev.filament_id);
    assert_eq!(rev.profile, b"{}");
    assert_eq!(rev.created_at, "2026-12-24 12:34:56");
    assert!(!rev.archived);
    Ok(())
}

#[test]
fn calibrated_candidates_and_joint_failures_are_bound_to_exact_inputs() -> Result<()> {
    use layerwork_storage::{digest, MaterialTest};
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let p = Project::create(&root.join("project"), "Rack", b"{}")?;
    let db = Library::open(&root.join("library.sqlite3"))?;
    seed(&db)?;
    let bytes = include_bytes!("test-photo.png");
    let photo = root.join("tower.png");
    std::fs::write(&photo, bytes)?;
    let mut test = MaterialTest {
        profile_id: Some("body".into()),
        link_id: None,
        printer: "A1".into(),
        nozzle_mm: 0.4,
        surface: "Textured PEI".into(),
        process_id: "slow".into(),
        outcome: "inconclusive".into(),
        notes: "Band and crossbar differ".into(),
        details: br#"{"candidates_c":[205,210],"chosen_c":null}"#.to_vec(),
    };
    let first = db.record_material_test(&test, Some(&photo))?;
    let key = db.save_label_photo(&photo)?;
    assert_eq!(key, digest(bytes));
    assert_eq!(db.material_photo(&key)?, bytes);
    assert_eq!(db.material_tests()?[0].test, test);
    test.link_id = Some("joint".into());
    assert!(db.record_material_test(&test, None).is_err());
    test.profile_id = None;
    db.save_process("other", b"{}")?;
    test.process_id = "other".into();
    assert!(db.record_material_test(&test, None).is_err());
    test.process_id = "slow".into();
    test.notes = "Separation at the seam".into();
    test.outcome = "failure".into();
    test.details = b"{}".to_vec();
    db.record_material_test(&test, None)?;
    db.save_profile_revision("revised", "body", Some("body"), br#"{"nozzle_c":215}"#)?;
    db.save_link(
        "new-joint",
        &["revised".into(), "inlay".into()],
        "slow",
        b"{}",
    )?;
    let tests = db.material_tests()?;
    assert_eq!(tests.len(), 2);
    assert_eq!(tests[0].test, test);
    assert_eq!(tests[1].id, first);
    assert_eq!(tests[1].photo_sha256.as_ref(), Some(&key));
    assert!(tests[1].recorded_at.ends_with('Z'));
    db.backup(&p, &root.join("backup"))?;
    std::fs::remove_file(photo)?;
    restore(&root.join("backup"), &root.join("restored"))?;
    let copy = Library::open(&root.join("restored/data-home/layerwork/library.sqlite3"))?;
    assert_eq!(copy.material_tests()?, tests);
    assert_eq!(copy.material_photo(&key)?, bytes);
    std::fs::write(root.join("backup/objects").join(&key), b"changed")?;
    let invalid = root.join("invalid");
    assert!(restore(&root.join("backup"), &invalid).is_err());
    assert!(!invalid.exists());
    Ok(())
}

#[test]
fn invalid_media_and_invalid_test_references_leave_no_records() -> Result<()> {
    use layerwork_storage::{digest, MaterialTest};
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let db = Library::open(&root.join("library.sqlite3"))?;
    let path = root.join("test");
    std::fs::write(&path, b"invalid")?;
    assert!(db.save_label_photo(&path).is_err());
    let bytes = include_bytes!("test-photo.png");
    std::fs::write(&path, bytes)?;
    let invalid = MaterialTest {
        profile_id: Some("unknown".into()),
        link_id: None,
        printer: "A1".into(),
        nozzle_mm: 0.4,
        surface: "Textured PEI".into(),
        process_id: "unknown".into(),
        outcome: "failure".into(),
        notes: "Unlinked example".into(),
        details: b"{}".to_vec(),
    };
    assert!(db.record_material_test(&invalid, Some(&path)).is_err());
    assert!(db.material_photo(&digest(bytes)).is_err());
    assert!(db.material_tests()?.is_empty());
    std::fs::OpenOptions::new()
        .write(true)
        .open(&path)?
        .set_len(16 * 1024 * 1024 + 1)?;
    assert!(db.save_label_photo(&path).is_err());
    Ok(())
}
