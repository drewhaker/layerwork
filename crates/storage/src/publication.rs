//! Crash recovery for the interval between validation, publishing the 3MF
//! directory, and adding the corresponding export and events to SQLite.
use crate::{backup::file_hash, canonical, check_asset_hash, digest, git, Library, Project};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension, Row, Transaction, TransactionBehavior};
use std::{
    io,
    path::{Path, PathBuf},
};

#[derive(PartialEq)]
struct Publication {
    id: String,
    project_id: String,
    revision: String,
    path: PathBuf,
    hash: String,
    manifest: Vec<u8>,
}

impl Publication {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            project_id: row.get(1)?,
            revision: row.get(2)?,
            path: crate::paths::get(row, 3)?,
            hash: row.get(4)?,
            manifest: row.get(5)?,
        })
    }
    fn pending(&self, db: &Connection) -> Result<Option<Self>> {
        Ok(db
            .query_row(
                "SELECT operation_id,project_id,revision,path,digest,manifest
                 FROM pending_operation WHERE operation_id=? OR path=?",
                params![self.id, layerwork_fs::encode_path(&self.path)],
                Self::read,
            )
            .optional()?)
    }
    fn published(&self, db: &Connection) -> Result<Option<Self>> {
        Ok(db
            .query_row(
                "SELECT export_id,project_id,revision,path,digest,manifest
                 FROM export WHERE export_id=? OR path=?",
                params![self.id, layerwork_fs::encode_path(&self.path)],
                Self::read,
            )
            .optional()?)
    }
    fn finish(&self, db: &Connection) -> Result<()> {
        let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
        if let Some(pending) = self.pending(&tx)? {
            ensure!(
                pending == *self,
                "Export differs from the pending publication"
            );
        }
        if let Some(existing) = self.published(&tx)? {
            ensure!(existing == *self, "An export already owns this ID or path");
        } else {
            tx.execute(
                "INSERT INTO export(export_id,project_id,revision,path,digest,manifest,state)
                 VALUES(?,?,?,?,?,?,'validated')",
                params![
                    self.id,
                    self.project_id,
                    self.revision,
                    layerwork_fs::encode_path(&self.path),
                    self.hash,
                    self.manifest
                ],
            )?;
            for state in ["generated", "validated"] {
                tx.execute(
                    "INSERT INTO export_event(export_id,state,detail) VALUES(?,?,'')",
                    params![self.id, state],
                )?;
            }
        }
        tx.execute(
            "DELETE FROM pending_operation WHERE operation_id=?",
            [&self.id],
        )?;
        tx.commit()?;
        Ok(())
    }
    fn discard_intent(&self, db: &Connection, project: &Project) -> Result<()> {
        let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate)?;
        if self.pending(&tx)?.as_ref() == Some(self) && self.published(&tx)?.is_none() {
            // Remove only our own provisional ref. Target files are never deleted.
            let reference = format!("refs/layerwork/exports/{}", digest(self.id.as_bytes()));
            if project.resolve(&reference).ok().as_ref() == Some(&self.revision) {
                git(
                    project.root(),
                    &["update-ref", "-d", &reference, &self.revision],
                )?;
            }
            tx.execute(
                "DELETE FROM pending_operation WHERE operation_id=?",
                [&self.id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    fn recover(&self, db: &Connection, project: &Project) -> Result<String> {
        let metadata = match self.path.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                self.discard_intent(db, project)?;
                return Ok(format!(
                    "Export {} stopped before the file was published. Generate a new copy.",
                    self.id
                ));
            }
            result => result?,
        };
        if !metadata.is_file()
            || !layerwork_fs::is_plain_file(&self.path)
            || self.path.canonicalize()? != self.path
            || file_hash(&self.path)? != self.hash
        {
            self.discard_intent(db, project)?;
            return Ok(format!(
                "Export {} failed its integrity check. Generate a new copy.",
                self.id
            ));
        }
        project.pin_export(&self.id, &self.revision)?;
        self.finish(db)?;
        Ok(format!(
            "Recovered validated export {} in export history.",
            self.id
        ))
    }
}

// The serializer may still be holding the final directory under a temporary
// name. Normalize its existing parent before reserving the final file path.
fn destination(path: &Path) -> Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    let file = absolute.file_name().context("Choose an export file name")?;
    let dir = absolute.parent().context("Choose an export folder")?;
    let canonical = match dir.symlink_metadata() {
        Ok(_) => {
            ensure!(
                layerwork_fs::is_plain_dir(dir),
                "Choose a regular export directory"
            );
            dir.canonicalize()?
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => dir
            .parent()
            .context("Missing output folder")?
            .canonicalize()?
            .join(dir.file_name().context("Missing final folder name")?),
        Err(e) => return Err(e.into()),
    };
    let target = canonical.join(file);
    match target.symlink_metadata() {
        Ok(_) => anyhow::bail!("The target export already exists"),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(target),
        Err(e) => Err(e.into()),
    }
}

impl Library {
    /// Called by the serializer after validation and before its atomic rename.
    pub fn begin_export(
        &self,
        project: &Project,
        id: &str,
        revision: &str,
        path: &Path,
        hash: &str,
        manifest: &[u8],
    ) -> Result<()> {
        project.check_writable()?;
        ensure!(!id.trim().is_empty(), "Missing export ID");
        check_asset_hash(hash)?;
        let intent = Publication {
            id: id.into(),
            project_id: project.id().into(),
            revision: project.resolve(revision)?,
            path: destination(path)?,
            hash: hash.into(),
            manifest: canonical(manifest)?,
        };
        let tx = Transaction::new_unchecked(&self.connection, TransactionBehavior::Immediate)?;
        ensure!(
            intent.published(&tx)?.is_none(),
            "An export already owns this ID or path"
        );
        if let Some(pending) = intent.pending(&tx)? {
            ensure!(
                pending == intent,
                "Another pending export owns this ID or path"
            );
        } else {
            tx.execute(
                "INSERT INTO pending_operation(operation_id,project_id,revision,path,digest,manifest)
                 VALUES(?,?,?,?,?,?)",
                params![
                    id, project.id(), intent.revision, layerwork_fs::encode_path(&intent.path),
                    hash, intent.manifest,
                ],
            )?;
        }
        tx.commit()?;
        if let Err(e) = project.pin_export(id, &intent.revision) {
            intent.discard_intent(&self.connection, project)?;
            return Err(e);
        }
        Ok(())
    }

    /// Direct recording remains supported for pre-journal callers. A pending
    /// publication requires the exact same immutable inputs and checksum.
    pub fn record_export(
        &self,
        id: &str,
        project_id: &str,
        revision: &str,
        path: &Path,
        hash: &str,
        manifest: &[u8],
    ) -> Result<()> {
        ensure!(
            file_hash(path)? == hash,
            "Generated artifact checksum mismatch"
        );
        let publication = Publication {
            id: id.into(),
            project_id: project_id.into(),
            revision: revision.into(),
            path: path.canonicalize()?,
            hash: hash.into(),
            manifest: canonical(manifest)?,
        };
        publication.finish(&self.connection)
    }

    /// Call once while opening a project under its editor lock. A recoverable
    /// error leaves that intent available for another attempt on next open.
    pub fn recover_exports(&self, project: &Project) -> Result<Vec<String>> {
        if project.is_read_only() || self.is_read_only() {
            return Ok(Vec::new());
        }
        let mut stmt = self.connection.prepare(
            "SELECT operation_id,project_id,revision,path,digest,manifest
             FROM pending_operation WHERE project_id=? ORDER BY rowid",
        )?;
        let intents = stmt
            .query_map([project.id()], Publication::read)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        let mut notices = Vec::new();
        for intent in intents {
            let message = intent
                .recover(&self.connection, project)
                .unwrap_or_else(|e| {
                    format!(
                        "Recovery pending for export {}. Reopen the project to retry. {e}",
                        intent.id
                    )
                });
            notices.push(message);
        }
        Ok(notices)
    }
}
