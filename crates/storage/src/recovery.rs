//! The draft and HEAD remain authoritative. A request guard marks an
//! interruption without storing prompts, photos, replies or permissions.
use super::*;
use std::time::UNIX_EPOCH;

pub struct AssistantGuard {
    _file: NamedTempFile,
}

impl Project {
    fn operations(&self) -> PathBuf {
        self.root.join(".git/layerwork/operations")
    }

    pub fn guard_assistant(&self) -> Result<AssistantGuard> {
        self.check_head()?;
        let dir = self.operations();
        fs::create_dir_all(&dir)?;
        ensure!(is_plain_dir(&dir), "Invalid operation directory");
        let mut file = tempfile::Builder::new()
            .prefix("pending-")
            .tempfile_in(&dir)?;
        let branch = self.branch()?;
        let head = self.head()?;
        let draft = self.draft()?.as_deref().map(digest);
        serde_json::to_writer(
            file.as_file_mut(),
            &serde_json::json!({
                "branch": branch, "head": head, "draft": draft
            }),
        )?;
        file.as_file().sync_all()?;
        sync_directory(&dir)?;
        Ok(AssistantGuard { _file: file })
    }
}

impl Library {
    fn modified_utc(&self, path: &Path) -> Result<String> {
        let epoch = open_regular(path)?
            .metadata()?
            .modified()?
            .duration_since(UNIX_EPOCH)?
            .as_secs();
        Ok(self
            .connection
            .query_row("SELECT datetime(?1,'unixepoch')", [epoch], |r| r.get(0))?)
    }

    /// Only call after acquiring a fresh editor lock, before scheduling jobs.
    pub fn recovery_summary(&self, project: &Project) -> Result<Vec<String>> {
        let mut notes = Vec::new();
        if project.draft_path().try_exists()? {
            notes.push(format!(
                "Draft saved {} UTC on {}.",
                self.modified_utc(&project.draft_path())?,
                project.branch()?
            ));
        }
        let dir = project.operations();
        if dir.try_exists()? {
            project.check_head()?;
            ensure!(is_plain_dir(&dir), "Invalid operation directory");
            for entry in fs::read_dir(&dir)? {
                let entry = entry?;
                let path = entry.path();
                if !entry.file_name().to_string_lossy().starts_with("pending-")
                    || !entry.file_type()?.is_file()
                {
                    continue;
                }
                let bytes = open_regular(&path)?;
                let mut reader = std::io::Read::take(bytes, 4096);
                let marker: serde_json::Value =
                    serde_json::from_reader(&mut reader).unwrap_or_default();
                let branch = marker["branch"].as_str().unwrap_or("unknown branch");
                notes.push(format!(
                    "Assistant interrupted on {branch} at {} UTC. No pending action will resume.",
                    self.modified_utc(&path)?
                ));
                fs::remove_file(&path)?;
            }
        }
        Ok(notes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupted_assistant_keeps_last_draft_without_replaying_or_committing() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("Project");
        let lib = Library::open(&temp.path().join("library.sqlite3"))?;
        let project = Project::create(&root, "Rack", b"{}")?;
        let head = project.head()?;
        project.save_draft(br#"{"value":1}"#)?;
        let draft = project.draft()?;
        drop(project.guard_assistant()?);
        assert_eq!(lib.recovery_summary(&project)?.len(), 1);
        let marker = project.guard_assistant()?;
        marker._file.keep()?;
        drop(project);
        let project = Project::open(&root)?;
        let notes = lib.recovery_summary(&project)?;
        assert_eq!(notes.len(), 2);
        assert!(notes[1].contains("main"));
        assert_eq!(lib.recovery_summary(&project)?.len(), 1);
        assert_eq!(project.head()?, head);
        assert_eq!(project.draft()?, draft);
        Ok(())
    }
}
