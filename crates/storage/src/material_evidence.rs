//! Observations reference exact revisions. The optional image is stored once
//! by content hash and committed with the observation in one transaction.
use crate::{check_asset_hash, digest, evidence::read_photo, Library};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::path::Path;
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MaterialTest {
    pub profile_id: Option<String>,
    pub link_id: Option<String>,
    pub process_id: String,
    pub printer: String,
    pub nozzle_mm: f64,
    pub surface: String,
    pub outcome: String,
    pub notes: String,
    /// Caller-owned observation JSON, including candidate values and their status.
    pub details: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MaterialObservation {
    pub id: String,
    pub test: MaterialTest,
    pub recorded_at: String,
    pub photo_sha256: Option<String>,
}

pub(super) fn insert_photo(db: &Connection, bytes: &[u8]) -> Result<String> {
    let hash = digest(bytes);
    let inserted = db.execute(
        "INSERT INTO material_media(sha256,content) VALUES(?,?) ON CONFLICT(sha256) DO NOTHING",
        params![hash, bytes],
    )?;
    if inserted == 0 {
        let same: bool = db.query_row(
            "SELECT content=? FROM material_media WHERE sha256=?",
            params![bytes, hash],
            |row| row.get(0),
        )?;
        ensure!(
            same,
            "A stored photo failed its checksum. Restore its original from a backup."
        );
    }
    Ok(hash)
}

pub(super) fn insert_observation(
    db: &Connection,
    id: &str,
    test: &MaterialTest,
    photo: Option<&str>,
    date: Option<&str>,
) -> Result<()> {
    ensure!(
        test.profile_id.is_some() ^ test.link_id.is_some(),
        "Choose a single profile or a linked revision"
    );
    ensure!(
        !test.printer.trim().is_empty()
            && !test.surface.trim().is_empty()
            && test.nozzle_mm.is_finite()
            && test.nozzle_mm > 0.,
        "Record the printer, nozzle diameter and plate surface"
    );
    ensure!(
        matches!(
            test.outcome.as_str(),
            "success" | "failure" | "inconclusive"
        ),
        "Select a test outcome"
    );
    ensure!(
        test.notes.len() <= 16 * 1024,
        "Keep the observation note under 16 KiB"
    );
    ensure!(
        test.details.len() <= 1024 * 1024,
        "Observation details exceed 1 MiB"
    );
    serde_json::from_slice::<serde::de::IgnoredAny>(&test.details)
        .context("Invalid observation JSON")?;
    db.execute(
        "INSERT INTO test_result(test_id,profile_id,link_id,process_id,printer,nozzle_mm,surface,
             outcome,notes,details,photo_sha256,recorded_at)
         VALUES(?,?,?,?,?,?,?,?,?,?,?,COALESCE(?,strftime('%Y-%m-%dT%H:%M:%fZ','now')))",
        params![
            id,
            test.profile_id,
            test.link_id,
            test.process_id,
            test.printer,
            test.nozzle_mm,
            test.surface,
            test.outcome,
            test.notes,
            test.details,
            photo,
            date
        ],
    )
    .context("Check the selected profile or link and its process revision")?;
    Ok(())
}

impl Library {
    pub fn save_label_photo(&self, path: &Path) -> Result<String> {
        insert_photo(&self.connection, &read_photo(path)?)
    }

    /// Locally re-encoded JPEG evidence, including camera and cropped stills.
    pub fn save_reviewed_label(&self, jpeg: &[u8]) -> Result<String> {
        ensure!(
            jpeg.len() <= 8 * 1024 * 1024
                && jpeg.starts_with(b"\xff\xd8\xff")
                && jpeg.ends_with(b"\xff\xd9"),
            "Choose a reviewed JPEG up to 8 MiB"
        );
        insert_photo(&self.connection, jpeg)
    }

    pub fn material_photo(&self, hash: &str) -> Result<Vec<u8>> {
        check_asset_hash(hash)?;
        let bytes: Vec<u8> = self
            .connection
            .query_row(
                "SELECT content FROM material_media WHERE sha256=?",
                [hash],
                |row| row.get(0),
            )
            .context("The original label or test photo is missing. Restore it from a backup.")?;
        ensure!(digest(&bytes) == hash, "Material photo checksum mismatch");
        Ok(bytes)
    }

    pub fn record_material_test(
        &self,
        test: &MaterialTest,
        photo: Option<&Path>,
    ) -> Result<String> {
        let image = photo.map(read_photo).transpose()?;
        let id = Uuid::new_v4().to_string();
        let tx = self.connection.unchecked_transaction()?;
        let key = image.map(|bytes| insert_photo(&tx, &bytes)).transpose()?;
        insert_observation(&tx, &id, test, key.as_deref(), None)?;
        tx.commit()?;
        Ok(id)
    }

    pub fn material_tests(&self) -> Result<Vec<MaterialObservation>> {
        let mut stmt = self.connection.prepare(
            "SELECT test_id,profile_id,link_id,process_id,printer,nozzle_mm,surface,outcome,
                 notes,details,photo_sha256,recorded_at FROM test_result ORDER BY rowid DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(MaterialObservation {
                id: row.get(0)?,
                test: MaterialTest {
                    profile_id: row.get(1)?,
                    link_id: row.get(2)?,
                    process_id: row.get(3)?,
                    printer: row.get(4)?,
                    nozzle_mm: row.get(5)?,
                    surface: row.get(6)?,
                    outcome: row.get(7)?,
                    notes: row.get(8)?,
                    details: row.get(9)?,
                },
                photo_sha256: row.get(10)?,
                recorded_at: row.get(11)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}
