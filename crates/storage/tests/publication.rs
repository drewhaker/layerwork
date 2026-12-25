use anyhow::Result;
use layerwork_storage::{digest, Library, Project};
use std::fs;

#[test]
fn interrupted_export_after_publication_recovers_without_launch_or_duplicate_events() -> Result<()>
{
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let project = root.join("project");
    let path = root.join("library.sqlite3");
    let db = Library::open(&path)?;
    let p = Project::create(&project, "Rack", b"{}")?;
    let revision = p.head()?;
    let output = root.join("destination with spaces/export A.3mf");
    let bytes = b"proof";
    let hash = digest(bytes);
    let manifest = br#"{"printer":"A1"}"#;
    db.begin_export(&p, "first", &revision, &output, &hash, manifest)?;
    db.begin_export(&p, "first", &revision, &output, &hash, manifest)?;
    assert!(db
        .begin_export(&p, "different", &revision, &output, &hash, manifest)
        .is_err());
    assert!(db
        .begin_export(
            &p,
            "first",
            &revision,
            &root.join("different"),
            &hash,
            manifest
        )
        .is_err());
    assert!(db.exports(p.id())?.is_empty());
    fs::create_dir(output.parent().unwrap())?;
    fs::write(&output, bytes)?;
    assert!(db.backup(&p, &root.join("premature")).is_err());
    assert!(!root.join("premature").exists());
    assert!(db
        .record_export("first", p.id(), &revision, &output, &hash, b"{}")
        .is_err());
    assert!(db
        .record_export("second", p.id(), &revision, &output, &hash, manifest)
        .is_err());
    drop(db);
    drop(p);
    let p = Project::open(&project)?;
    let db = Library::open(&path)?;
    let unrelated = Project::create(&root.join("other"), "Other", b"{}")?;
    assert!(db.recover_exports(&unrelated)?.is_empty());
    let notices = db.recover_exports(&p)?;
    assert_eq!(notices.len(), 1);
    assert!(notices[0].contains("Recovered"));
    assert!(db.recover_exports(&p)?.is_empty());
    db.record_export("first", p.id(), &revision, &output, &hash, manifest)?;
    let history = db.exports(p.id())?;
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].revision, revision);
    assert_eq!(history[0].state, "validated");
    history[0].verify()?;
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&history[0].manifest)?["printer"],
        "A1"
    );
    let sql = rusqlite::Connection::open(&path)?;
    let events: i64 = sql.query_row("SELECT count(*) FROM export_event", [], |row| row.get(0))?;
    assert_eq!(events, 2);
    let remaining: i64 = sql.query_row("SELECT count(*) FROM pending_operation", [], |row| {
        row.get(0)
    })?;
    assert_eq!(remaining, 0);
    Ok(())
}

#[test]
fn interrupted_or_changed_export_releases_only_its_own_pending_ref() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let p = Project::create(&root.join("project"), "Pins", b"{}")?;
    let db = Library::open(&root.join("library.sqlite3"))?;
    let hash = digest(b"bytes");
    let file = root.join("plate.3mf");
    let rev = p.head()?;
    let pin = format!("refs/layerwork/exports/{}", digest(b"x"));
    db.begin_export(&p, "x", &rev, &file, &hash, b"{}")?;
    assert_eq!(p.resolve(&pin)?, rev);
    assert_eq!(db.recover_exports(&p)?.len(), 1);
    assert!(p.resolve(&pin).is_err());
    assert!(db.recover_exports(&p)?.is_empty());
    db.begin_export(&p, "x", &rev, &file, &hash, b"{}")?;
    fs::write(&file, b"changed")?;
    assert!(db
        .begin_export(&p, "other", &rev, &file, &hash, b"{}")
        .is_err());
    assert!(db.recover_exports(&p)?[0].contains("integrity"));
    assert_eq!(fs::read(&file)?, b"changed");
    assert!(db.exports(p.id())?.is_empty());
    assert!(p.resolve(&pin).is_err());
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let link = root.join("link.3mf");
        symlink(&file, &link)?;
        assert!(db.begin_export(&p, "x", &rev, &link, &hash, b"{}").is_err());
        fs::remove_file(&link)?;
        db.begin_export(&p, "x", &rev, &link, &hash, b"{}")?;
        symlink(&file, &link)?;
        assert!(db.recover_exports(&p)?[0].contains("integrity"));
        assert!(link.is_symlink());
        assert!(db.exports(p.id())?.is_empty());
        assert!(db.recover_exports(&p)?.is_empty());
    }
    Ok(())
}

#[test]
fn normal_publication_is_idempotent_and_reserves_existing_paths() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let p = Project::create(&root.join("project"), "Rack", b"{}")?;
    let db = Library::open(&root.join("library.sqlite3"))?;
    let hash = digest(b"file");
    let path = root.join("output.3mf");
    let revision = p.head()?;
    db.begin_export(&p, "id", &revision, &path, &hash, b"{}")?;
    fs::write(&path, b"file")?;
    db.record_export("id", p.id(), &revision, &path, &hash, b"{}")?;
    db.export_event("id", "launch_requested", "")?;
    db.record_export("id", p.id(), &revision, &path, &hash, b"{}")?;
    assert_eq!(db.exports(p.id())?[0].state, "launch_requested");
    assert!(db.recover_exports(&p)?.is_empty());
    fs::remove_file(&path)?;
    assert!(db
        .begin_export(&p, "another", &revision, &path, &hash, b"{}")
        .is_err());
    assert!(db
        .begin_export(&p, "id", &revision, &root.join("new"), &hash, b"{}")
        .is_err());
    Ok(())
}
