//! Application-local history. Pinned notes can be highlighted separately from chat history.
use anyhow::{ensure, Result};
use rusqlite::{params, Connection};
use std::path::Path;

#[derive(Clone, Debug)]
pub struct Entry {
    pub id: i64,
    pub project: String,
    pub revision: String,
    pub kind: String,
    pub body: String,
    pub approved: bool,
}
pub struct Knowledge(Connection);
impl Knowledge {
    pub fn open(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join("knowledge.sqlite3");
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            let _ = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(false)
                .mode(0o600)
                .open(&path)?;
        }
        let db = Connection::open(&path)?;
        db.execute_batch("PRAGMA secure_delete=ON;
        CREATE TABLE IF NOT EXISTS notes(
          id INTEGER PRIMARY KEY AUTOINCREMENT,project TEXT NOT NULL,revision TEXT NOT NULL,
          kind TEXT NOT NULL,body TEXT NOT NULL,approved INTEGER NOT NULL DEFAULT 0,
          saved TEXT DEFAULT CURRENT_TIMESTAMP);
        CREATE VIRTUAL TABLE IF NOT EXISTS words USING fts5(body,content='notes',content_rowid='id');
        CREATE TRIGGER IF NOT EXISTS indexed AFTER INSERT ON notes BEGIN
          INSERT INTO words(rowid,body) VALUES(new.id,new.body); END;
        CREATE TRIGGER IF NOT EXISTS unindexed AFTER DELETE ON notes BEGIN
          INSERT INTO words(words,rowid,body) VALUES('delete',old.id,old.body); END;
        CREATE TRIGGER IF NOT EXISTS reindexed AFTER UPDATE ON notes BEGIN
          INSERT INTO words(words,rowid,body) VALUES('delete',old.id,old.body);
          INSERT INTO words(rowid,body) VALUES(new.id,new.body); END;
        CREATE TABLE IF NOT EXISTS options(name TEXT PRIMARY KEY,value INTEGER NOT NULL);")?;
        Ok(Self(db))
    }
    pub fn enabled(&self, name: &str) -> Result<bool> {
        Ok(self.0.query_row(
            "SELECT coalesce((SELECT value FROM options WHERE name=?1),0)",
            [name],
            |r| r.get(0),
        )?)
    }
    pub fn enable(&self, name: &str, value: bool) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO options VALUES(?1,?2)",
            params![name, value],
        )?;
        Ok(())
    }
    fn check(body: &str) -> Result<()> {
        ensure!(
            !body.trim().is_empty() && body.len() <= 131072,
            "Use a shorter nonempty entry"
        );
        let lower = body.to_ascii_lowercase();
        ensure!(
            ![
                "bearer ",
                "sk-",
                "ghp_",
                "api_key",
                "api-key",
                "access_token",
                "password",
                "private key",
                "authorization:",
                "aws_secret"
            ]
            .iter()
            .any(|k| lower.contains(k)),
            "Remove possible credential text before saving"
        );
        Ok(())
    }
    pub fn insert(&self, project: &str, rev: &str, kind: &str, body: &str) -> Result<()> {
        Self::check(body)?;
        self.0.execute(
            "INSERT INTO notes(project,revision,kind,body) VALUES(?1,?2,?3,?4)",
            params![project, rev, kind, body],
        )?;
        Ok(())
    }
    pub fn edit(&self, id: i64, body: &str, allow: bool) -> Result<()> {
        Self::check(body)?;
        ensure!(
            !allow || body.len() <= 1024,
            "Limit approved notes to 1024 bytes"
        );
        ensure!(self.0.execute("UPDATE notes SET body=?2,approved=?3 WHERE id=?1 AND (kind!='Conversation' OR ?3=0)",params![id,body,allow])?==1,"This entry is unavailable for retrieval");
        Ok(())
    }
    pub fn delete(&self, id: i64) -> Result<()> {
        self.0.execute("DELETE FROM notes WHERE id=?1", [id])?;
        Ok(())
    }
    pub fn rebuild(&self) -> Result<()> {
        self.0
            .execute("INSERT INTO words(words) VALUES ('rebuild')", [])?;
        Ok(())
    }
    pub fn verify(&self) -> Result<()> {
        let check: String = self.0.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
        ensure!(
            check == "ok",
            "Knowledge database failed its integrity check"
        );
        self.0.execute(
            "INSERT INTO words(words,rank) VALUES('integrity-check',1)",
            [],
        )?;
        Ok(())
    }
    pub fn search(&self, project: &str, query: &str, pinned_only: bool) -> Result<Vec<Entry>> {
        if pinned_only && !self.enabled("retrieval")? {
            return Ok(vec![]);
        }
        let cross = self.enabled("cross_project")?;
        let expr = query
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty() && w.len() < 80 && (!pinned_only || w.len() >= 4))
            .take(12)
            .map(|w| format!("\"{w}\""))
            .collect::<Vec<_>>()
            .join(if pinned_only { " OR " } else { " AND " });
        if expr.is_empty() && (pinned_only || !query.trim().is_empty()) {
            return Ok(vec![]);
        }
        let mut stmt=self.0.prepare("SELECT id, project,revision,kind,body,approved FROM notes
            WHERE (?1 OR project=?2) AND (?3=0 OR (approved AND kind!='Conversation'))
            AND (?4='' OR id IN (SELECT rowid FROM words WHERE words MATCH ?4)) ORDER BY id DESC LIMIT ?5")?;
        let entries = stmt
            .query_map(
                params![
                    cross,
                    project,
                    pinned_only,
                    expr,
                    if pinned_only { 3 } else { 100 }
                ],
                |r| {
                    Ok(Entry {
                        id: r.get(0)?,
                        project: r.get(1)?,
                        revision: r.get(2)?,
                        kind: r.get(3)?,
                        body: r.get(4)?,
                        approved: r.get(5)?,
                    })
                },
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn knowledge_retrieval_requires_approval_and_respects_scope_across_restarts() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let db = Knowledge::open(temp.path())?;
        db.insert("one", "old", "Conversation", "Clearance 3 mm")?;
        db.insert("one", "new", "Decision", "Clearance 4 mm")?;
        assert!(db
            .insert("one", "new", "Decision", "Authorization: synthetic")
            .is_err());
        db.edit(2, "Clearance 5 mm", true)?;
        drop(db);
        let db = Knowledge::open(temp.path())?;
        assert!(db.search("one", "clearance", true)?.is_empty());
        db.enable("retrieval", true)?;
        assert_eq!(db.search("one", "clearance", true)?.len(), 1);
        assert!(db.search("two", "clearance", true)?.is_empty());
        db.enable("cross_project", true)?;
        assert_eq!(
            db.search("two", "clearance", true)?[0].body,
            "Clearance 5 mm"
        );
        db.delete(2)?;
        db.rebuild()?;
        db.verify()?;
        assert!(db.search("one", "clearance", true)?.is_empty());
        assert_eq!(db.search("one", "clearance", false)?.len(), 1);
        Ok(())
    }
}
