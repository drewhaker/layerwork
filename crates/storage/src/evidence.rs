//! Physical observations are append-only Git objects parented to the tested
//! checkpoint. Their private refs travel with the backup's repository bundle.
use crate::{digest, git, git_index, line, write_atomic, Project};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{fs::File, io::Read, path::Path};
use uuid::Uuid;

const PHOTO_LIMIT: u64 = 16 * 1024 * 1024;
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TestObservation {
    pub id: String,
    pub revision: String,
    pub part_id: String,
    pub outcome: String,
    pub notes: String,
    pub recorded_at: String,
    pub photo_sha256: Option<String>,
}
fn read_photo(path: &Path) -> Result<Vec<u8>> {
    let file = File::open(path).context("Open the test photo")?;
    ensure!(file.metadata()?.is_file(), "Choose a local photo file");
    let mut bytes = Vec::new();
    file.take(PHOTO_LIMIT + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= PHOTO_LIMIT,
        "Choose a photo up to 16 MiB"
    );
    ensure!(
        bytes.starts_with(b"\x89PNG\r\n\x1a\n")
            || bytes.starts_with(b"\xff\xd8\xff")
            || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP")),
        "Choose a JPEG, PNG or WebP photo"
    );
    Ok(bytes)
}
impl Project {
    pub fn record_test(
        &self,
        revision: &str,
        part_id: &str,
        outcome: &str,
        notes: &str,
        photo: Option<&Path>,
    ) -> Result<String> {
        self.check_writable()?;
        ensure!(
            matches!(outcome, "success" | "failure" | "inconclusive"),
            "Choose success, failure or inconclusive"
        );
        ensure!(
            !part_id.trim().is_empty() && part_id.len() <= 256,
            "Choose a part"
        );
        ensure!(
            !notes.trim().is_empty() && notes.len() <= 16 * 1024,
            "Describe what you observed in at most 16 KiB"
        );
        let revision = self.resolve(revision)?;
        let id = Uuid::new_v4().to_string();
        let photo = photo.map(read_photo).transpose()?;
        let record = TestObservation {
            id: id.clone(),
            revision: revision.clone(),
            part_id: part_id.to_owned(),
            outcome: outcome.to_owned(),
            notes: notes.to_owned(),
            recorded_at: String::new(),
            photo_sha256: photo.as_ref().map(|p| digest(p)),
        };
        let temp = tempfile::tempdir_in(self.root().join(".git/layerwork"))?;
        let index = temp.path().join("index");
        let mut files = vec![("observation.json", serde_json::to_vec(&record)?)];
        if let Some(bytes) = photo {
            files.push(("photo", bytes));
        }
        for (name, bytes) in files {
            let path = temp.path().join(name);
            write_atomic(&path, &bytes)?;
            let object = line(
                self.root(),
                &[
                    "hash-object",
                    "-w",
                    "--no-filters",
                    "--",
                    path.to_str().context("Unsupported path encoding")?,
                ],
            )?;
            git_index(
                self.root(),
                &[
                    "update-index",
                    "--add",
                    "--cacheinfo",
                    "100644",
                    &object,
                    name,
                ],
                Some(&index),
            )?;
        }
        let tree = String::from_utf8(git_index(self.root(), &["write-tree"], Some(&index))?)?;
        let commit = line(
            self.root(),
            &[
                "commit-tree",
                tree.trim(),
                "-p",
                &revision,
                "-m",
                "Record physical test",
            ],
        )?;
        git(
            self.root(),
            &[
                "update-ref",
                &format!("refs/layerwork/tests/{id}"),
                &commit,
                "",
            ],
        )?;
        Ok(id)
    }
    pub fn tests(&self, revision: &str) -> Result<Vec<TestObservation>> {
        let revision = self.resolve(revision)?;
        let refs = line(
            self.root(),
            &[
                "for-each-ref",
                "--sort=-committerdate",
                "--format=%(objectname)%09%(committerdate:iso-strict)%09%(parent)",
                "refs/layerwork/tests/",
            ],
        )?;
        let mut rows = vec![];
        for row in refs.lines() {
            let mut fields = row.split('\t');
            let commit = fields.next().context("Missing test commit")?;
            let time = fields.next().context("Missing test date")?;
            if fields.next() != Some(revision.as_str()) {
                continue;
            }
            let bytes = git(
                self.root(),
                &["show", &format!("{commit}:observation.json")],
            )?;
            let mut record: TestObservation = serde_json::from_slice(&bytes)?;
            ensure!(
                record.revision == revision,
                "Observation references a different checkpoint"
            );
            record.recorded_at = time.to_owned();
            rows.push(record);
        }
        Ok(rows)
    }
}
