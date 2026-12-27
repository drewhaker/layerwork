//! Immutable profile, process and linked-material revisions. The application
//! owns the JSON payloads. SQLite enforces identity, membership and ordering.
use crate::{canonical, Library};
use anyhow::{ensure, Result};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileRecord {
    pub id: String,
    pub filament_id: String,
    pub parent: Option<String>,
    pub archived: bool,
    pub profile: Vec<u8>,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkedRecord {
    pub id: String,
    pub members: Vec<String>,
    pub process_id: String,
    pub body: Vec<u8>,
    pub created_at: String,
}

fn member_ids(db: &Connection, id: &str) -> rusqlite::Result<Vec<String>> {
    let mut stmt =
        db.prepare("SELECT profile_id FROM linked_member WHERE link_id=? ORDER BY position")?;
    let rows = stmt.query_map([id], |r| r.get(0))?;
    rows.collect()
}

pub(super) fn insert_members(db: &Connection, id: &str, members: &[String]) -> Result<()> {
    ensure!(
        (2..=4).contains(&members.len()),
        "Choose two to four materials"
    );
    let mut stmt =
        db.prepare("INSERT INTO linked_member(link_id,position,profile_id) VALUES(?,?,?)")?;
    for (position, profile) in members.iter().enumerate() {
        stmt.execute(params![id, position, profile])?;
    }
    Ok(())
}

impl Library {
    /// Apply a reviewed group of color revisions as a unit. Recheck the full
    /// set of active heads while holding the writer lock so a new sibling or
    /// an intervening archive also invalidates the preview.
    pub fn revise_colors(
        &self,
        expected: &std::collections::BTreeSet<String>,
        revisions: &[(String, String, Vec<u8>)],
    ) -> Result<()> {
        ensure!(!revisions.is_empty(), "No color revisions to save");
        let tx = Transaction::new_unchecked(&self.connection, TransactionBehavior::Immediate)?;
        let mut current = {
            let mut query = tx.prepare(
                "SELECT r.revision_id FROM profile_revision r JOIN filament f USING(filament_id)
                 WHERE f.available AND NOT f.archived AND NOT r.archived AND r.rowid IN
                 (SELECT MAX(rowid) FROM profile_revision WHERE NOT archived GROUP BY filament_id)",
            )?;
            let ids = query.query_map([], |row| row.get::<_, String>(0))?;
            ids.collect::<rusqlite::Result<std::collections::BTreeSet<_>>>()?
        };
        ensure!(
            &current == expected,
            "The color library changed. Reload before reviewing again."
        );
        for (parent, id, bytes) in revisions {
            ensure!(
                current.remove(parent) && !id.trim().is_empty(),
                "Select a current color revision"
            );
            let profile = canonical(bytes)?;
            let inserted = tx.execute(
                "INSERT INTO profile_revision(revision_id,filament_id,parent_id,profile)
                 SELECT ?,filament_id,revision_id,? FROM profile_revision WHERE revision_id=?",
                params![id, profile, parent],
            )?;
            ensure!(inserted == 1, "The color revision changed");
        }
        tx.commit()?;
        Ok(())
    }

    pub fn save_profile_revision(
        &self,
        id: &str,
        filament_id: &str,
        parent: Option<&str>,
        profile: &[u8],
    ) -> Result<()> {
        self.save_profile_revision_with_stock(id, filament_id, parent, profile, None)
    }

    /// Commit a reviewed profile and the optional inventory change together.
    /// Replaying a revision must never undo a later stock change.
    pub fn save_profile_revision_with_stock(
        &self,
        id: &str,
        filament_id: &str,
        parent: Option<&str>,
        profile: &[u8],
        available: Option<bool>,
    ) -> Result<()> {
        ensure!(
            !id.trim().is_empty() && !filament_id.trim().is_empty(),
            "Enter the material and revision identifiers"
        );
        let profile = canonical(profile)?;
        let tx = self.connection.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO filament(filament_id) VALUES(?) ON CONFLICT DO NOTHING",
            [filament_id],
        )?;
        let added = tx.execute(
            "INSERT INTO profile_revision(revision_id,filament_id,parent_id,profile)
             VALUES(?,?,?,?) ON CONFLICT(revision_id) DO NOTHING",
            params![id, filament_id, parent, profile],
        )?;
        if added == 0 {
            let same:bool=tx.query_row(
                "SELECT filament_id=? AND parent_id IS ? AND profile=? FROM profile_revision WHERE revision_id=?",
                params![filament_id,parent,profile,id], |row|row.get(0))?;
            ensure!(
                same,
                "Profile revision already exists with different settings or ancestry"
            );
        } else if let Some(available) = available {
            let changed = tx.execute(
                "UPDATE filament SET available=?,managed=1 WHERE filament_id=? AND NOT archived",
                params![available, filament_id],
            )?;
            ensure!(
                changed == 1,
                "Unarchive the spool in Inventory before changing its stock"
            );
        }
        tx.commit()?;
        Ok(())
    }

    /// Bind transferred checkpoint revisions to this library without asserting
    /// that the user owns the spools. Existing ancestry and stock stay local.
    /// Reject conflicting settings before committing any newly imported rows.
    pub fn import_profile_snapshots(&self, snapshots: &[(&str, Vec<u8>)]) -> Result<()> {
        let tx = Transaction::new_unchecked(&self.connection, TransactionBehavior::Immediate)?;
        for (id, bytes) in snapshots {
            ensure!(!id.trim().is_empty(), "Choose a material revision");
            let profile = canonical(bytes)?;
            let matches: Option<bool> = tx
                .query_row(
                    "SELECT profile=? FROM profile_revision WHERE revision_id=?",
                    params![profile, id],
                    |row| row.get(0),
                )
                .optional()?;
            if let Some(same) = matches {
                ensure!(
                    same,
                    "The local material revision {id} has different settings"
                );
                continue;
            }
            // An incoming revision ID could itself be a local filament ID.
            // Assign a fresh identity instead of linking unrelated spools.
            let identity = uuid::Uuid::new_v4().to_string();
            tx.execute(
                "INSERT INTO filament(filament_id,available) VALUES(?,0)",
                [&identity],
            )?;
            tx.execute(
                "INSERT INTO profile_revision(revision_id,filament_id,profile) VALUES(?,?,?)",
                params![id, identity, profile],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn profile_records(&self) -> Result<Vec<ProfileRecord>> {
        let mut stmt=self.connection.prepare(
            "SELECT revision_id,filament_id,parent_id,archived,profile,created_at FROM profile_revision ORDER BY rowid DESC")?;
        let rows = stmt.query_map([], |row| {
            Ok(ProfileRecord {
                id: row.get(0)?,
                filament_id: row.get(1)?,
                parent: row.get(2)?,
                archived: row.get(3)?,
                profile: row.get(4)?,
                created_at: row.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn set_profile_archived(&self, id: &str, archived: bool) -> Result<()> {
        let count = self.connection.execute(
            "UPDATE profile_revision SET archived=? WHERE revision_id=?",
            params![archived, id],
        )?;
        ensure!(count == 1, "Choose an existing profile revision");
        Ok(())
    }
    pub fn save_process(&self, id: &str, bytes: &[u8]) -> Result<()> {
        ensure!(!id.trim().is_empty(), "Enter a process revision ID");
        let bytes = canonical(bytes)?;
        let added=self.connection.execute(
            "INSERT INTO process_revision(revision_id,body) VALUES(?,?) ON CONFLICT(revision_id) DO NOTHING",
            params![id,bytes])?;
        if added == 0 {
            ensure!(
                self.process(id)? == bytes,
                "Process revision already exists with different settings"
            );
        }
        Ok(())
    }
    pub fn process(&self, id: &str) -> Result<Vec<u8>> {
        Ok(self.connection.query_row(
            "SELECT body FROM process_revision WHERE revision_id=?",
            [id],
            |row| row.get(0),
        )?)
    }
    pub fn processes(&self) -> Result<Vec<(String, Vec<u8>)>> {
        let mut stmt = self
            .connection
            .prepare("SELECT revision_id,body FROM process_revision ORDER BY rowid DESC")?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn save_link(
        &self,
        id: &str,
        members: &[String],
        process_id: &str,
        body: &[u8],
    ) -> Result<()> {
        ensure!(!id.trim().is_empty(), "Enter a link revision ID");
        let body = canonical(body)?;
        let tx = self.connection.unchecked_transaction()?;
        let added = tx.execute(
            "INSERT INTO linked_revision(revision_id,process_id,body) VALUES(?,?,?)
            ON CONFLICT(revision_id) DO NOTHING",
            params![id, process_id, body],
        )?;
        if added == 0 {
            let same: bool = tx.query_row(
                "SELECT process_id=? AND body=? FROM linked_revision WHERE revision_id=?",
                params![process_id, body, id],
                |row| row.get(0),
            )?;
            ensure!(
                same && member_ids(&tx, id)? == members,
                "Link revision already exists with different settings or materials"
            );
        } else {
            insert_members(&tx, id, members)?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn links(&self) -> Result<Vec<LinkedRecord>> {
        let mut stmt=self.connection.prepare(
            "SELECT revision_id,process_id,body,created_at FROM linked_revision ORDER BY rowid DESC")?;
        let rows = stmt.query_map([], |row| {
            let id: String = row.get(0)?;
            Ok(LinkedRecord {
                members: member_ids(&self.connection, &id)?,
                id,
                process_id: row.get(1)?,
                body: row.get(2)?,
                created_at: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
