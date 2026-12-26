use anyhow::Result;
use layerwork_storage::{Library, Project};
use rusqlite::{params, Connection};
use std::{
    fs,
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
            project.root().to_str().unwrap().as_bytes(),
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

fn v7_library(path: &Path) -> Result<Connection> {
    use layerwork_domain::{BuildSurface, Hardware, Nozzle};
    use layerwork_storage::PrinterRevision;

    let db = Connection::open(path)?;
    db.pragma_update(None, "foreign_keys", true)?;
    for sql in [
        include_str!("../migrations/001-library.sql"),
        include_str!("../migrations/002-projects.sql"),
        include_str!("../migrations/003-materials.sql"),
        include_str!("../migrations/004-export-publication.sql"),
        include_str!("../migrations/005-inventory.sql"),
        include_str!("../migrations/006-printers.sql"),
        include_str!("../migrations/007-stock-history.sql"),
    ] {
        db.execute_batch(sql)?;
    }
    let date = "2025-08-02T12:34:56.789Z";
    let configured = PrinterRevision::configured(
        "A1",
        Hardware {
            nozzle: Nozzle::Mm06,
            surface: BuildSurface::Smooth,
        },
    )?;
    for printer in [
        &PrinterRevision::nominal("A1")?,
        &PrinterRevision::nominal("A1 mini")?,
        &configured,
    ] {
        // Non-canonical whitespace detects a migration that rewrites a
        // snapshot even if the deserialized values would still be equal.
        db.execute(
            "INSERT INTO printer_revision(printer_id,revision_id,profile,created_at) VALUES(?,?,?,?)",
            params![printer.printer_id, printer.revision_id, serde_json::to_string_pretty(printer)?, date],
        )?;
    }
    db.execute_batch(
        "INSERT INTO filament(filament_id) VALUES('blue');
         INSERT INTO profile_revision(revision_id,filament_id,profile) VALUES('blue','blue',x'7b7d');"
    )?;
    db.execute(
        "INSERT INTO slot_plan(printer_id,plan,confirmed_at,printer_revision_id) VALUES('A1',?,?,?)",
        params![serde_json::to_vec_pretty(&serde_json::json!({"blue": 3}))?, date, configured.revision_id],
    )?;
    db.execute(
        "INSERT INTO slot_assignment(printer_id,printer_revision_id,slot,profile_revision_id,color,confirmed_at)
         VALUES('A1',?,3,'blue','#2266AA',?)",
        params![configured.revision_id,date],
    )?;
    db.execute(
        "INSERT INTO slot_plan(printer_id,plan) VALUES('P1S',?)",
        [b"opaque plan".as_slice()],
    )?;
    Ok(db)
}

fn original_printers(db: &Connection) -> Result<Vec<(String, String)>> {
    let mut stmt = db.prepare(
        "SELECT profile,created_at FROM printer_revision
         WHERE printer_id IN ('A1', 'A1 mini') ORDER BY revision_id",
    )?;
    let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[test]
fn v7_upgrade_preserves_exact_snapshots_and_only_confirms_explicit_plans() -> Result<()> {
    use layerwork_domain::Printer;
    use layerwork_storage::PrinterRevision;

    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("library.sqlite3");
    let old = v7_library(&path)?;
    let before = original_printers(&old)?;
    drop(old);

    let db = Library::open(&path)?;
    assert_eq!(original_printers(&Connection::open(&path)?)?, before);
    let upgraded = db.printer_revisions()?;
    assert_eq!(upgraded.len(), Printer::ALL.len() + 1);
    let previous = db.slot_confirmation("A1")?.unwrap();
    assert_eq!(previous.printer_revision_id, "a1-0.6-high-temp-plate-v2");
    assert_eq!(previous.confirmed_at, "2025-08-02T12:34:56.789Z");
    assert_eq!(previous.slots[0].slot, Some(3));
    assert_eq!(db.slot_plan("P1S")?.unwrap(), b"opaque plan");
    assert!(db.slot_confirmation("P1S")?.is_none());
    let p1s = PrinterRevision::nominal("P1S")?;
    let confirmed = db.confirm_slots(&p1s.revision_id, &previous.slots)?;
    drop(db);

    let reopened = Library::open(&path)?;
    assert_eq!(reopened.printer_revisions()?, upgraded);
    assert_eq!(reopened.slot_confirmation("A1")?, Some(previous));
    assert_eq!(reopened.slot_confirmation("P1S")?, Some(confirmed));
    let saved = backups(tmp.path())?;
    assert_eq!(saved.len(), 1);
    let original = Connection::open(&saved[0])?;
    assert_eq!(
        original.query_row("PRAGMA user_version", [], |r| r.get::<_, i32>(0))?,
        7
    );
    assert_eq!(original_printers(&original)?, before);
    assert_eq!(
        original.query_row("SELECT count(*) FROM printer_revision", [], |r| r
            .get::<_, i32>(0))?,
        3
    );
    Ok(())
}

#[test]
fn failed_printer_registration_keeps_schema_and_rows_at_v7_for_retry() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("library.sqlite3");
    let old = v7_library(&path)?;
    old.execute_batch(
        "CREATE TRIGGER reject_registration BEFORE INSERT ON printer_revision
         WHEN NEW.printer_id = 'P1S' BEGIN SELECT RAISE(ABORT,'no registration'); END;",
    )?;
    assert!(Library::open(&path).is_err());
    assert_eq!(
        old.query_row("PRAGMA user_version", [], |r| r.get::<_, i32>(0))?,
        7
    );
    assert_eq!(
        old.query_row("SELECT count(*) FROM printer_revision", [], |r| r
            .get::<_, i32>(0))?,
        3
    );
    old.execute_batch("DROP TRIGGER reject_registration")?;
    let upgraded = Library::open(&path)?;
    assert_eq!(
        upgraded.printer_revisions()?.len(),
        layerwork_domain::Printer::ALL.len() + 1
    );
    Ok(())
}
