use crate::{canonical, digest, migration, Metadata, Project};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use std::{
    ffi::OsString,
    fs,
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    time::Duration,
};

pub struct Library {
    pub(crate) connection: Connection,
    read_only: bool,
}

#[derive(Debug, Clone)]
pub struct ProjectRecord {
    pub id: String,
    pub name: String,
    pub root: PathBuf,
    pub head: String,
    pub last_opened: String,
    pub archived: bool,
}

/// Version 1 stored only the path and ID. Avoid acquiring the project editor
/// lock merely to list the name, including when another project is open.
fn legacy_name(root: &Path, id: &str) -> String {
    let path = root.join("project.json");
    if path
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= 1024 * 1024)
    {
        if let Some(meta) = fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Metadata>(&bytes).ok())
        {
            if meta.project_id == id {
                return meta.display_name;
            }
        }
    }
    root.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

#[derive(Debug, Clone)]
pub struct ExportRecord {
    pub id: String,
    pub revision: String,
    pub path: PathBuf,
    pub digest: String,
    pub manifest: Vec<u8>,
    pub state: String,
}

impl ExportRecord {
    pub fn verify(&self) -> Result<()> {
        ensure!(
            digest(&fs::read(&self.path).context("locate the generated project file")?)
                == self.digest,
            "export has changed; generate a fresh copy"
        );
        Ok(())
    }
}
impl Library {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(dir)?;
        }
        let mut connection = Connection::open(path)?;
        connection.busy_timeout(Duration::from_secs(5))?;
        connection.execute_batch("PRAGMA foreign_keys=ON;")?;
        let read_only = migration::migrate(&mut connection, path)?;
        Ok(Self {
            connection,
            read_only,
        })
    }
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }
    pub fn index_project(&self, project: &Project) -> Result<()> {
        self.connection.execute(
            "INSERT INTO project_index(project_id, root, display_name, last_known_head, open_order)
             VALUES(?1, ?2, ?3, ?4, (SELECT COALESCE(MAX(open_order),0) + 1 FROM project_index))
             ON CONFLICT(project_id) DO UPDATE SET root=excluded.root, display_name=excluded.display_name,
             last_known_head=excluded.last_known_head, last_opened=CURRENT_TIMESTAMP, open_order=excluded.open_order",
            params![project.id(),project.root().as_os_str().as_bytes(),project.name(),project.head()?])?;
        Ok(())
    }
    pub fn recent_projects(&self) -> Result<Vec<ProjectRecord>> {
        let mut stmt = self.connection.prepare(
            "SELECT project_id,root,display_name,last_known_head,last_opened,archived
             FROM project_index ORDER BY open_order DESC, last_opened DESC, rowid DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            let id: String = row.get(0)?;
            let root = PathBuf::from(OsString::from_vec(row.get(1)?));
            let name: Option<String> = row.get(2)?;
            Ok(ProjectRecord {
                name: name.unwrap_or_else(|| legacy_name(&root, &id)),
                id,
                root,
                head: row.get(3)?,
                last_opened: row.get(4)?,
                archived: row.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn set_archived(&self, id: &str, archived: bool) -> Result<()> {
        let count = self.connection.execute(
            "UPDATE project_index SET archived = ? WHERE project_id = ?",
            params![archived, id],
        )?;
        ensure!(
            count == 1,
            "Choose an indexed project to archive or restore"
        );
        Ok(())
    }
    pub fn save_profile(&self, id: &str, profile: &[u8]) -> Result<()> {
        ensure!(!id.trim().is_empty(), "enter a revision ID");
        let bytes = canonical(profile)?;
        let tx = self.connection.unchecked_transaction()?;
        tx.execute("INSERT INTO profile_revision(revision_id,profile) VALUES(?1,?2) ON CONFLICT(revision_id) DO NOTHING",params![id,bytes])?;
        let existing: Vec<u8> = tx.query_row(
            "SELECT profile FROM profile_revision WHERE revision_id=?",
            [id],
            |r| r.get(0),
        )?;
        ensure!(
            existing == bytes,
            "revision exists with different settings; choose a new revision ID"
        );
        tx.commit()?;
        Ok(())
    }
    pub fn profile(&self, id: &str) -> Result<Vec<u8>> {
        Ok(self.connection.query_row(
            "SELECT profile FROM profile_revision WHERE revision_id=?",
            [id],
            |r| r.get(0),
        )?)
    }
    pub fn profiles(&self) -> Result<Vec<(String, Vec<u8>)>> {
        let mut stmt = self
            .connection
            .prepare("SELECT revision_id,profile FROM profile_revision ORDER BY revision_id")?;
        let result = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(result)
    }
    pub fn save_slot_plan(&self, printer: &str, plan: &[u8]) -> Result<()> {
        self.connection.execute("INSERT INTO slot_plan(printer_id,plan) VALUES(?1,?2) ON CONFLICT(printer_id) DO UPDATE SET plan=excluded.plan,confirmed_at=CURRENT_TIMESTAMP",params![printer,canonical(plan)?])?;
        Ok(())
    }
    pub fn slot_plan(&self, printer: &str) -> Result<Option<Vec<u8>>> {
        Ok(self
            .connection
            .query_row(
                "SELECT plan FROM slot_plan WHERE printer_id=?",
                [printer],
                |r| r.get(0),
            )
            .optional()?)
    }
    pub fn record_export(
        &self,
        id: &str,
        project_id: &str,
        revision: &str,
        path: &Path,
        hash: &str,
        manifest: &[u8],
    ) -> Result<()> {
        let path = fs::canonicalize(path)?;
        ensure!(
            digest(&fs::read(&path)?) == hash,
            "generated artifact checksum mismatch"
        );
        let tx = self.connection.unchecked_transaction()?;
        tx.execute("INSERT INTO export(export_id,project_id,revision,path,digest,manifest,state) VALUES(?1,?2,?3,?4,?5,?6,'validated')",params![id,project_id,revision,path.as_os_str().as_bytes(),hash,canonical(manifest)?])?;
        for state in ["generated", "validated"] {
            tx.execute(
                "INSERT INTO export_event(export_id,state,detail) VALUES(?1,?2,'')",
                params![id, state],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn export_event(&self, id: &str, state: &str, detail: &str) -> Result<()> {
        let tx = self.connection.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO export_event(export_id,state,detail) VALUES(?1,?2,?3)",
            params![id, state, detail],
        )?;
        tx.execute(
            "UPDATE export SET state=?1 WHERE export_id=?2",
            params![state, id],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn exports(&self, project_id: &str) -> Result<Vec<ExportRecord>> {
        let mut stmt=self.connection.prepare("SELECT export_id,revision,path,digest,manifest,state FROM export WHERE project_id=? ORDER BY rowid DESC")?;
        let rows = stmt
            .query_map([project_id], |r| {
                Ok(ExportRecord {
                    id: r.get(0)?,
                    revision: r.get(1)?,
                    path: PathBuf::from(OsString::from_vec(r.get(2)?)),
                    digest: r.get(3)?,
                    manifest: r.get(4)?,
                    state: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
}
