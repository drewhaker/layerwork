use anyhow::Result;
use layerwork_storage::{Library, Project};
use rusqlite::{params, Connection};
use std::{
    fs,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::{Arc, Barrier},
};

fn old_library(path: &Path) -> Result<Connection> {
    let db = Connection::open(path)?;
    db.execute_batch(include_str!("../migrations/001-library.sql"))?;
    db.execute(
        "INSERT INTO profile_revision(revision_id,profile) VALUES('old',?1)",
        [br#"{"bed":55}"#.as_slice()],
    )?;
    Ok(db)
}

fn backups(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|extension| extension == "bak") {
            files.push(path);
        }
    }
    Ok(files)
}

#[test]
fn migration_preserves_live_wal_data_and_saves_a_consistent_v1_snapshot() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let project = Project::create(&tmp.path().join("Project A"), "My rack", b"{}")?;
    let path = tmp.path().join("library.sqlite3");
    let old = old_library(&path)?;
    old.pragma_update(None, "journal_mode", "WAL")?;
    old.execute(
        "INSERT INTO project_index(project_id,root,last_known_head) VALUES(?,?,?)",
        params![
            project.id(),
            project.root().as_os_str().as_bytes(),
            project.head()?
        ],
    )?;
    old.execute(
        "INSERT INTO profile_revision(revision_id,profile) VALUES('current',?1)",
        [b"{}".as_slice()],
    )?;
    let db = Library::open(&path)?;
    assert!(!db.is_read_only());
    assert_eq!(db.profile("current")?, b"{}");
    assert_eq!(db.profile("old")?, br#"{"bed":55}"#);
    let recent = db.recent_projects()?;
    assert_eq!(recent[0].name, "My rack");
    assert_eq!(recent[0].head, project.head()?);
    assert!(!recent[0].archived);
    drop(db);
    drop(old);
    let saved = backups(tmp.path())?;
    assert_eq!(saved.len(), 1);
    let original = Connection::open(&saved[0])?;
    let version: i64 = original.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    assert_eq!(version, 1);
    assert!(original
        .prepare("SELECT archived FROM project_index")
        .is_err());
    let check: i64 = original.query_row("SELECT COUNT(*) FROM profile_revision", [], |row| {
        row.get(0)
    })?;
    assert_eq!(check, 2);
    drop(Library::open(&path)?);
    assert_eq!(backups(tmp.path())?.len(), 1);
    Ok(())
}

#[test]
fn concurrent_migration_publishes_one_backup() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("library.sqlite3");
    drop(old_library(&path)?);
    let workers = 6;
    let start = Arc::new(Barrier::new(workers));
    let threads: Vec<_> = (0..workers)
        .map(|_| {
            let start = start.clone();
            let path = path.clone();
            std::thread::spawn(move || -> Result<()> {
                start.wait();
                let db = Library::open(&path)?;
                assert_eq!(db.profile("old")?, br#"{"bed":55}"#);
                Ok(())
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap()?;
    }
    assert_eq!(backups(tmp.path())?.len(), 1);
    Ok(())
}

#[test]
fn failed_migration_rolls_back_earlier_ddl_and_can_retry() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("library.sqlite3");
    let db = old_library(&path)?;
    db.execute_batch("CREATE INDEX project_open_order ON project_index(last_opened)")?;
    assert!(Library::open(&path).is_err());
    assert!(db
        .prepare("SELECT display_name FROM project_index")
        .is_err());
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i32>(0))?,
        1
    );
    assert_eq!(backups(tmp.path())?.len(), 1);
    db.execute_batch("DROP INDEX project_open_order")?;
    assert_eq!(Library::open(&path)?.profile("old")?, br#"{"bed":55}"#);
    Ok(())
}

#[test]
fn unknown_schema_permits_read_queries_and_prevents_edits() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("library.sqlite3");
    let db = old_library(&path)?;
    db.pragma_update(None, "user_version", 1000)?;
    drop(db);
    let original = fs::read(&path)?;
    let layerwork = Library::open(&path)?;
    assert!(layerwork.is_read_only());
    assert_eq!(layerwork.profile("old")?, br#"{"bed":55}"#);
    assert!(layerwork.save_profile("changed", b"{}").is_err());
    assert!(layerwork.save_slot_plan("A1", b"{}").is_err());
    assert_eq!(fs::read(&path)?, original);
    assert!(backups(tmp.path())?.is_empty());
    Ok(())
}
