//! Each schema transition runs inside one SQLite writer transaction. A
//! separate reader captures the pre-upgrade snapshot, including live WAL pages.
use anyhow::{ensure, Context, Result};
use rusqlite::{Connection, DatabaseName, OpenFlags, TransactionBehavior};
use std::path::Path;
use tempfile::NamedTempFile;
use uuid::Uuid;

const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/001-library.sql"),
    include_str!("../migrations/002-projects.sql"),
    include_str!("../migrations/003-materials.sql"),
    include_str!("../migrations/004-export-publication.sql"),
    include_str!("../migrations/005-inventory.sql"),
    include_str!("../migrations/006-printers.sql"),
    include_str!("../migrations/007-stock-history.sql"),
    include_str!("../migrations/008-printer-catalog.sql"),
    include_str!("../migrations/009-prusa.sql"),
];

fn version(connection: &Connection) -> Result<usize> {
    Ok(connection.query_row("PRAGMA user_version", [], |row| row.get(0))?)
}

fn backup_before_upgrade(path: &Path, old_version: usize) -> Result<()> {
    let directory = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let staged = NamedTempFile::new_in(directory)?;
    let source = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    source.backup(DatabaseName::Main, staged.path(), None)?;
    let backup = Connection::open_with_flags(staged.path(), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let check: String = backup.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    ensure!(
        check == "ok" && version(&backup)? == old_version,
        "Library backup validation failed"
    );
    drop(backup);
    staged.as_file().sync_all()?;
    let name = format!("library-v{old_version}-{}.sqlite3.bak", Uuid::new_v4());
    staged.persist_noclobber(directory.join(name))?;
    layerwork_fs::sync_directory(directory)?;
    Ok(())
}

/// Return the effective read-only state, including libraries from later releases.
pub(super) fn migrate(
    connection: &mut Connection,
    path: &Path,
    records: Option<&[crate::PrinterRecord]>,
) -> Result<bool> {
    let found = version(connection)?;
    if found > MIGRATIONS.len() || connection.is_readonly(DatabaseName::Main)? {
        connection.pragma_update(None, "query_only", true)?;
        return Ok(true);
    }
    if found == MIGRATIONS.len() {
        return Ok(false);
    }
    let tx = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Another project may already have upgraded the shared library.
    let from = version(&tx)?;
    if from > MIGRATIONS.len() {
        tx.rollback()?;
        connection.pragma_update(None, "query_only", true)?;
        return Ok(true);
    }
    if from == 0 {
        let tables: usize = tx.query_row(
            "SELECT COUNT(*) FROM sqlite_schema WHERE type='table'",
            [],
            |r| r.get(0),
        )?;
        ensure!(
            tables == 0,
            "Unrecognized library. Choose a fresh database path."
        );
    } else if from < MIGRATIONS.len() {
        backup_before_upgrade(path, from)
            .context("Cannot save the library backup. Check free space and directory access.")?;
    }
    for (i, migration) in MIGRATIONS.iter().enumerate().skip(from) {
        tx.execute_batch(migration)?;
        match i + 1 {
            6 => crate::printers::seed(&tx, records)?,
            9 => crate::printers::extend_catalog(&tx)?,
            _ => {}
        }
        ensure!(version(&tx)? == i + 1, "Unexpected schema after migration");
    }
    tx.commit()?;
    Ok(false)
}
