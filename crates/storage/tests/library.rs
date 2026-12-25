use anyhow::Result;
use layerwork_storage::{digest, Library};
use std::fs;
use tempfile::tempdir;

#[test]
fn profile_revisions_and_export_events_survive_reopen() -> Result<()> {
    let tmp = tempdir()?;
    let path = tmp.path().join("library.sqlite");
    let db = Library::open(&path)?;
    db.save_profile("pla-1", br#"{"bed":55}"#)?;
    db.save_profile("pla-1", br#"{ "bed": 55 }"#)?;
    assert!(db.save_profile("pla-1", br#"{"bed":60}"#).is_err());
    db.save_slot_plan("mini", br#"["pla-1"]"#)?;
    let export = tmp.path().join("spice rack.3mf");
    fs::write(&export, b"fixture")?;
    assert!(db
        .record_export("x", "p", "commit", &export, "wrong", b"{}")
        .is_err());
    db.record_export("x", "p", "commit", &export, &digest(b"fixture"), b"{}")?;
    db.export_event("x", "failed", "Locate Studio")?;
    assert!(db.export_event("absent", "retry", "").is_err());
    drop(db);
    let db = Library::open(&path)?;
    assert!(db.slot_plan("mini")?.is_some());
    assert!(db.slot_plan("a1")?.is_none());
    assert_eq!(db.profiles()?.len(), 1);
    assert_eq!(db.profile("pla-1")?, db.profiles()?[0].1);
    let record = &db.exports("p")?[0];
    assert_eq!(record.state, "failed");
    record.verify()?;
    fs::write(&export, b"changed")?;
    assert!(record.verify().is_err());
    Ok(())
}
