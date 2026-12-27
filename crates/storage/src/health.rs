//! Read-only checks for local SQLite files. The caller receives only fixed
//! states and timing, never table data, filenames or SQLite error messages.
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use std::{
    path::Path,
    time::{Duration, Instant},
};

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DatabaseState {
    Absent,
    Passed,
    Inconsistent,
    Unavailable,
}

#[derive(Serialize)]
pub struct Health {
    pub library: DatabaseState,
    pub knowledge: DatabaseState,
    pub local_search_us: Option<u128>,
    pub elapsed_ms: u128,
}

fn inspect(path: &Path, search: bool) -> (DatabaseState, Option<u128>) {
    use DatabaseState::*;
    match path.try_exists() {
        Ok(false) => return (Absent, None),
        Ok(true) if layerwork_fs::is_plain_file(path) => {}
        _ => return (Unavailable, None),
    }
    let Ok(db) = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return (Unavailable, None);
    };
    if db.busy_timeout(Duration::from_millis(500)).is_err()
        || db
            .execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF;")
            .is_err()
    {
        return (Unavailable, None);
    }
    // SQLite validates a virtual FTS5 index by attempting a write. Check
    // the actual note table read-only, then exercise the index separately.
    let sql = if search {
        "PRAGMA quick_check('notes')"
    } else {
        "PRAGMA quick_check(1)"
    };
    match db.query_row(sql, [], |r| r.get::<_, String>(0)) {
        Ok(report) if report == "ok" => {}
        Ok(_) => return (Inconsistent, None),
        Err(_) => return (Unavailable, None),
    }
    if !search {
        return (Passed, None);
    }
    let start = Instant::now();
    let query = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM words WHERE words MATCH 'clearance' LIMIT 1)",
        [],
        |r| r.get::<_, bool>(0),
    );
    (Passed, query.ok().map(|_| start.elapsed().as_micros()))
}

pub fn check(folder: &Path) -> Health {
    let start = Instant::now();
    let (library, _) = inspect(&folder.join("library.sqlite3"), false);
    let (knowledge, local_search_us) = inspect(&folder.join("knowledge.sqlite3"), true);
    Health {
        library,
        knowledge,
        local_search_us,
        elapsed_ms: start.elapsed().as_millis(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn absence_and_private_records_do_not_escape_or_create_data() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let absent = check(root.path());
        assert_eq!(absent.library, DatabaseState::Absent);
        assert_eq!(std::fs::read_dir(root.path())?.count(), 0);
        let path = root.path().join("knowledge.sqlite3");
        let db = Connection::open(&path)?;
        db.execute_batch(
            "CREATE TABLE notes(id INTEGER PRIMARY KEY, body TEXT);
         CREATE VIRTUAL TABLE words USING fts5(body,content='notes',content_rowid='id');
         INSERT INTO notes(body) VALUES('private clearance and private project');
         INSERT INTO words(words) VALUES ('rebuild');",
        )?;
        drop(db);
        let before = std::fs::read(&path)?;
        let report = check(root.path());
        assert_eq!(report.knowledge, DatabaseState::Passed);
        assert!(report.local_search_us.is_some());
        assert!(!serde_json::to_string(&report)?.contains("private"));
        assert_eq!(before, std::fs::read(&path)?);
        Ok(())
    }
}
