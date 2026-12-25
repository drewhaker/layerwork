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
