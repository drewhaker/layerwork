//! Project names follow the project across branches. A private commit avoids
//! rewriting every branch and invalidating its pending draft when renamed.
use crate::{backup::build_new, git, line, source_hashes, Metadata, Project};
use anyhow::{ensure, Result};
use std::path::Path;

const METADATA_REF: &str = "refs/layerwork/metadata";

pub(super) fn valid_name(name: &str) -> Result<&str> {
    let name = name.trim();
    ensure!(
        !name.is_empty() && name.chars().count() <= 256 && !name.chars().any(char::is_control),
        "Enter a project name of 1–256 printable characters"
    );
    Ok(name)
}

impl Project {
    pub(super) fn load_metadata(&mut self) -> Result<()> {
        let commit = line(
            self.root(),
            &["for-each-ref", "--format=%(objectname)", METADATA_REF],
        )?;
        if commit.is_empty() {
            return Ok(());
        }
        let bytes = git(
            self.root(),
            &["cat-file", "blob", &format!("{commit}:project.json")],
        )?;
        let metadata: Metadata = serde_json::from_slice(&bytes)?;
        ensure!(
            metadata.project_id == self.id() && metadata.schema_version == self.meta.schema_version,
            "Display name belongs to a different project or schema"
        );
        self.meta.display_name = valid_name(&metadata.display_name)?.to_owned();
        self.metadata_commit = Some(commit);
        Ok(())
    }

    pub fn rename(&mut self, name: &str) -> Result<()> {
        self.check_head()?;
        let name = valid_name(name)?;
        if self.name() == name {
            return Ok(());
        }
        let mut metadata = serde_json::to_value(&self.meta)?;
        metadata["display_name"] = name.into();
        let previous = self.metadata_commit.as_deref();
        let commit = self.prepare_record(
            vec![("project.json", serde_json::to_vec_pretty(&metadata)?)],
            previous,
            "Rename project",
        )?;
        git(
            self.root(),
            &["update-ref", METADATA_REF, &commit, previous.unwrap_or("")],
        )?;
        self.meta.display_name = name.to_owned();
        self.metadata_commit = Some(commit);
        Ok(())
    }

    /// Start an independent project with one checkpoint. A backup/restore is
    /// the operation for moving all branches, observations and export history.
    pub fn duplicate(&self, path: &Path, name: &str, revision: &str) -> Result<Project> {
        self.check_head()?;
        let revision = self.resolve(revision)?;
        let scene = self.scene(&revision)?;
        let keys = match source_hashes(&serde_json::from_slice(&scene)?)? {
            Some(hashes) => hashes.into_iter().map(str::to_owned).collect(),
            None => self.asset_keys(&revision)?,
        };
        build_new(path, |stage, target| {
            ensure!(
                !target.starts_with(self.root()),
                "Choose a new folder outside the original project"
            );
            let assets = keys.into_iter().map(|key| {
                let bytes = self.asset(&revision, &key)?;
                Ok((key, bytes))
            });
            Self::initialize(stage, name, &scene, assets)
        })?;
        Self::open(path)
    }
}
