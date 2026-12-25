//! Move only the open project's own directory. Its editor lock follows the
//! file identity, so another editor cannot intervene during the move and reindex.
use crate::{management::valid_name, Library, Metadata, Project, ProjectRecord};
use anyhow::{ensure, Context, Result};
use layerwork_fs::{is_plain_dir, is_plain_file, open_regular, rename_noreplace, sync_directory};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use std::{
    collections::HashMap,
    fs,
    path::{Component, Path},
};

fn child(folder: &str) -> Result<()> {
    #[cfg(windows)]
    ensure!(
        layerwork_fs::valid_windows_filename(folder),
        "Invalid Windows project folder name"
    );
    let mut parts = Path::new(folder).components();
    ensure!(
        matches!(parts.next(),Some(Component::Normal(n)) if n==folder)
            && parts.next().is_none()
            && !folder.starts_with('.')
            && !folder.chars().any(char::is_control),
        "Invalid project folder name"
    );
    Ok(())
}

pub(super) fn inspect(root: &Path) -> Option<Metadata> {
    if !is_plain_dir(root) || !is_plain_dir(&root.join(".git")) {
        return None;
    }
    let file = open_regular(&root.join("project.json")).ok()?;
    if file.metadata().ok()?.len() > 1024 * 1024 {
        return None;
    }
    let meta: Metadata = serde_json::from_reader(std::io::BufReader::new(file)).ok()?;
    uuid::Uuid::parse_str(&meta.project_id).ok()?;
    valid_name(&meta.display_name).ok()?;
    (meta.schema_version > 0).then_some(meta)
}

impl ProjectRecord {
    fn location_match_at(&self, root: &Path) -> Option<bool> {
        root.symlink_metadata().ok()?;
        if !is_plain_dir(root) {
            return Some(false);
        }
        inspect(root).map(|meta| meta.project_id == self.id)
    }

    /// A positive identity check for choosing between two discovered paths.
    pub fn matches_location(&self) -> bool {
        self.location_match_at(&self.root) == Some(true)
    }

    /// An unavailable drive does not prove that the project was replaced.
    /// Hide a reused path only after scanning all locations for the original.
    pub fn location_replaced(&self) -> bool {
        self.location_match_at(&self.root) == Some(false)
    }
}

impl Library {
    /// A project discovered in a configured location may never have been
    /// opened in this library. Archiving it only updates the local index.
    pub fn set_listed_archived(&self, row: &ProjectRecord, archived: bool) -> Result<()> {
        let stored: Option<Vec<u8>> = self
            .connection
            .query_row(
                "SELECT root FROM project_index WHERE project_id=?1",
                [&row.id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(root) = stored {
            let old = layerwork_fs::decode_path(root.clone())?;
            let valid = if row.root == old {
                !row.location_replaced()
            } else {
                // Only a confirmed move can replace an indexed location.
                // Never redirect it to a second copy with the same identity.
                row.matches_location()
                    && (row.location_match_at(&old) == Some(false) || !old.try_exists()?)
            };
            ensure!(valid, "Project changed. Refresh Projects.");
            let updated = self.connection.execute(
                "UPDATE project_index SET archived=?1, root=?2 WHERE project_id=?3 AND root=?4",
                rusqlite::params![archived, layerwork_fs::encode_path(&row.root), row.id, root],
            )?;
            ensure!(updated == 1, "Project moved. Refresh Projects.");
            return Ok(());
        }
        ensure!(
            row.head.is_empty() && archived,
            "Project changed. Refresh Projects."
        );
        ensure!(is_plain_dir(&row.root), "Project unavailable");
        let meta = inspect(&row.root).context("Could not read project information")?;
        ensure!(
            meta.project_id == row.id,
            "Project changed. Refresh Projects."
        );
        let updated = self.connection.execute(
            "INSERT INTO project_index(project_id,root,display_name,last_known_head,last_opened,archived)
             VALUES(?1,?2,?3,'','',1)
             ON CONFLICT(project_id) DO UPDATE SET archived=1 WHERE root=excluded.root",
            rusqlite::params![meta.project_id, layerwork_fs::encode_path(&row.root), meta.display_name],
        )?;
        ensure!(updated == 1, "Project moved. Refresh Projects.");
        Ok(())
    }

    /// A restored bundle retains its original project ID. Inspect its own
    /// index without opening an editor, migrating it, or creating a database.
    pub fn recovered_name(folder: &Path) -> Result<String> {
        ensure!(is_plain_dir(folder), "Invalid recovered folder");
        for child in ["project", "data-home", "data-home/layerwork"] {
            ensure!(
                is_plain_dir(&folder.join(child)),
                "Invalid recovered folder"
            );
        }
        let meta = inspect(&folder.join("project")).context("Missing recovered project")?;
        let database = folder.join("data-home/layerwork/library.sqlite3");
        ensure!(is_plain_file(&database), "Missing recovered library");
        let db = Connection::open_with_flags(
            database,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        db.busy_timeout(std::time::Duration::ZERO)?;
        let display: Option<String> = db.query_row(
            "SELECT display_name FROM project_index WHERE project_id = ?1",
            [meta.project_id],
            |row| row.get(0),
        )?;
        Ok(valid_name(display.as_deref().unwrap_or(&meta.display_name))?.to_owned())
    }

    /// Unlike changing a display label, this operation is for folders that
    /// Layerwork manages. Never replace an existing file, link or directory.
    pub fn rename_managed(&self, project: &mut Project, name: &str, folder: &str) -> Result<()> {
        child(folder)?;
        project.check_head()?;
        let name = valid_name(name)?;
        let before = project.name().to_owned();
        let old = project.root().to_owned();
        let parent = old
            .parent()
            .context("The project has no enclosing folder")?;
        let new = parent.join(folder);
        let locked = project.editor_lock.as_ref().context("Read-only project")?;
        ensure!(
            is_plain_dir(&old)
                && is_plain_dir(&old.join(".git"))
                && is_plain_dir(&old.join(".git/layerwork"))
                && locked.matches(&old.join(".git/layerwork/editor.lock"))?,
            "This project moved. Reopen it before renaming."
        );
        let relocate = |from: &Path, to: &Path| -> Result<()> {
            if from != to {
                rename_noreplace(from, to)
                    .context("Could not move the project. No existing folder was replaced.")?;
            }
            Ok(())
        };
        relocate(&old, &new)?;
        project.root = new.clone();
        if let Err(error) = project
            .rename(name)
            .and_then(|()| self.index_project(project))
        {
            // Changing a display name is a private metadata ref operation.
            // Even if a second failure prevents rollback, the live Project
            // always points at the actual folder, and HEAD is unchanged.
            let label = project.rename(&before);
            relocate(&new, &old).context("Could not undo the folder move. Reopen this project.")?;
            project.root = old;
            label?;
            return Err(error);
        }
        sync_directory(parent)?;
        Ok(())
    }

    /// Merge the opened-project index with direct children of the configured
    /// directory. Listing never invokes Git, acquires a project lock, or
    /// follows a symlink. Only opening a chosen project updates its index.
    pub fn projects_in(&self, base: &Path) -> Result<Vec<ProjectRecord>> {
        let mut rows = self.recent_projects()?;
        Self::discover_projects(base, &mut rows)?;
        rows.retain(|r| !r.location_replaced());
        Ok(rows)
    }

    /// Extend an existing listing from another project location. This never
    /// indexes a project or changes the ordering of previously opened ones.
    pub fn discover_projects(base: &Path, rows: &mut Vec<ProjectRecord>) -> Result<()> {
        let mut ids: HashMap<_, _> = rows
            .iter()
            .enumerate()
            .map(|(i, row)| (row.id.clone(), i))
            .collect();
        let entries = match fs::read_dir(base) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        let original = rows.len();
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let root = entry.path();
            let Some(meta) = inspect(&root) else {
                continue;
            };
            let Ok(root) = root.canonicalize() else {
                continue;
            };
            if let Some(&i) = ids.get(&meta.project_id) {
                if rows[i].root != root && !rows[i].matches_location() {
                    rows[i].root = root;
                }
            } else {
                ids.insert(meta.project_id.clone(), rows.len());
                rows.push(ProjectRecord {
                    id: meta.project_id,
                    name: meta.display_name,
                    root,
                    head: String::new(),
                    last_opened: String::new(),
                    archived: false,
                });
            }
        }
        rows[original..].sort_by(|a, b| a.name.cmp(&b.name));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const SCENE: &[u8] = br#"{"parts":[]}"#;

    #[test]
    fn archive_a_discovered_project_without_opening_it_or_saving_a_picker_suffix() -> Result<()> {
        let t = tempfile::tempdir()?;
        let root = t.path().canonicalize()?.join("Projects");
        let project = Project::create(&root.join("Tray"), "Tray", SCENE)?;
        let library = Library::open(&t.path().join("library.sqlite3"))?;
        let mut row = library.projects_in(&root)?.remove(0);
        row.name = "Tray · Projects".into();
        let id = std::mem::replace(&mut row.id, "missing".into());
        assert!(library.set_listed_archived(&row, true).is_err());
        assert!(library.recent_projects()?.is_empty());
        row.id = id;
        library.set_listed_archived(&row, true)?;
        let entry = library.recent_projects()?.remove(0);
        assert_eq!(entry.name, "Tray");
        assert!(entry.archived);
        assert!(entry.last_opened.is_empty());
        library.set_listed_archived(&entry, false)?;
        library.index_project(&project)?;
        let opened = library.recent_projects()?.remove(0);
        assert!(!opened.archived);
        assert_eq!(opened.head, project.head()?);
        Ok(())
    }

    #[test]
    fn managed_rename_moves_drafts_and_keeps_the_project_locked() -> Result<()> {
        let t = tempfile::tempdir()?;
        let root = t.path().canonicalize()?.join("Projects");
        let mut project = Project::create(&root.join("Tray"), "Tray", SCENE)?;
        let library = Library::open(&t.path().join("library.sqlite3"))?;
        assert!(library.recent_projects()?.is_empty());
        assert_eq!(library.projects_in(&root)?[0].name, "Tray");
        library.index_project(&project)?;
        let head = project.head()?;
        project.save_draft(br#"{"edit":1}"#)?;
        let draft = project.draft()?;
        library.rename_managed(&mut project, "Tray / clips", "Tray - clips")?;
        let new = root.join("Tray - clips");
        assert!(!root.join("Tray").exists());
        assert!(Project::open(&new).is_err());
        assert_eq!(project.root(), new);
        assert_eq!(project.head()?, head);
        let indexed = library.projects_in(&root)?;
        assert_eq!(indexed.len(), 1);
        assert_eq!(indexed[0].root, new);
        assert_eq!(indexed[0].name, "Tray / clips");
        drop(project);
        let reopened = Project::open(&new)?;
        assert_eq!(reopened.name(), "Tray / clips");
        assert_eq!(reopened.draft()?, draft);
        Ok(())
    }

    #[test]
    fn listing_and_rename_leave_links_and_occupied_directories_alone() -> Result<()> {
        let t = tempfile::tempdir()?;
        let mut p = Project::create(&t.path().join("Dish"), "Dish", SCENE)?;
        let library = Library::open(&t.path().join("library.sqlite3"))?;
        fs::create_dir(t.path().join("Shelf"))?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(p.root(), t.path().join("Alias"))?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(t.path().join("Absent"), t.path().join("Missing"))?;
        for candidate in [
            "Shelf",
            "/",
            "..",
            "../test",
            ".git",
            "A/",
            "a/b",
            "",
            #[cfg(unix)]
            "Missing",
            #[cfg(unix)]
            "Alias",
            #[cfg(windows)]
            "LPT1.txt",
            #[cfg(windows)]
            "NUL",
            #[cfg(windows)]
            "Data:stream",
            #[cfg(windows)]
            "Trailing.",
        ] {
            assert!(
                library.rename_managed(&mut p, "Other", candidate).is_err(),
                "{candidate}"
            );
            assert_eq!(p.name(), "Dish");
            assert!(p.root().ends_with("Dish"));
        }
        let rows = library.projects_in(t.path())?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].root, p.root());
        Ok(())
    }

    #[test]
    fn a_reused_folder_cannot_open_the_replacement_as_the_original() -> Result<()> {
        let t = tempfile::tempdir()?;
        let root = t.path().canonicalize()?.join("Projects");
        let old = root.join("Tray");
        let moved = root.join("Old tray");
        let library = Library::open(&t.path().join("db"))?;
        let original = Project::create(&old, "Tray", SCENE)?;
        library.index_project(&original)?;
        let stale = library.recent_projects()?.remove(0);
        library.set_archived(&stale.id, true)?;
        drop(original);
        fs::rename(&old, &moved)?;
        let replacement = Project::create(&old, "Tray", SCENE)?;
        library.index_project(&replacement)?;
        assert!(library.set_listed_archived(&stale, false).is_err());
        let rows = library.projects_in(&root)?;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].root, old);
        assert_eq!(rows[0].id, replacement.id());
        assert_eq!(rows[1].id, stale.id);
        assert!(rows[1].archived);
        assert_eq!(rows[1].root, moved);
        // An unavailable location stays indexed for reconnection, but a
        // known replacement must never be offered under the stale identity.
        fs::rename(&moved, t.path().join("offline"))?;
        assert_eq!(library.projects_in(&root)?.len(), 1);
        assert_eq!(library.recent_projects()?.len(), 2);
        Ok(())
    }

    #[test]
    fn archiving_a_discovered_project_after_a_move_updates_its_index() -> Result<()> {
        let t = tempfile::tempdir()?;
        let root = t.path().canonicalize()?.join("Projects");
        let old = root.join("Tray");
        let moved = root.join("Renamed");
        drop(Project::create(&old, "Tray", SCENE)?);
        let library = Library::open(&t.path().join("db"))?;
        let row = library.projects_in(&root)?.remove(0);
        library.set_listed_archived(&row, true)?;
        fs::rename(&old, &moved)?;
        let row = library.projects_in(&root)?.remove(0);
        assert!(row.archived);
        assert_eq!(row.root, moved);
        library.set_listed_archived(&row, false)?;
        assert_eq!(library.recent_projects()?[0].root, moved);
        let row = library.projects_in(&root)?.remove(0);
        assert!(!row.archived);
        library.set_listed_archived(&row, true)?;
        let latest = library.recent_projects()?.remove(0);
        assert_eq!(latest.root, moved);
        assert!(latest.archived);
        assert!(latest.head.is_empty());
        // A copied tree can share a project ID but cannot displace the
        // valid indexed directory via a stale archive request.
        fs::create_dir_all(old.join(".git"))?;
        fs::copy(moved.join("project.json"), old.join("project.json"))?;
        let mut alias = latest;
        alias.root = old;
        assert!(library.set_listed_archived(&alias, false).is_err());
        assert_eq!(library.recent_projects()?[0].root, moved);
        Ok(())
    }

    #[test]
    fn replacing_the_editor_lock_does_not_transfer_permission_to_rename() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path().join("Rack");
        let mut project = Project::create(&dir, "Rack", SCENE)?;
        let db = Library::open(&tmp.path().join("library.sqlite3"))?;
        let lock = dir.join(".git/layerwork/editor.lock");
        fs::rename(&lock, tmp.path().join("old lock"))?;
        fs::write(&lock, b"changed")?;
        assert!(db.rename_managed(&mut project, "Dish", "Dish").is_err());
        assert!(!tmp.path().join("Dish").exists());
        assert_eq!(fs::read(lock)?, b"changed");
        assert_eq!(project.name(), "Rack");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn listing_and_opening_reject_redirected_project_data() -> Result<()> {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path().join("Rack");
        let db = Library::open(&tmp.path().join("library.sqlite3"))?;
        let project = Project::create(&dir, "Rack", SCENE)?;
        db.index_project(&project)?;
        let row = db.recent_projects()?.remove(0);
        drop(project);
        let actual = tmp.path().join("Moved");
        fs::rename(&dir, &actual)?;
        symlink(&actual, &dir)?;
        assert!(Project::open_listed(&row).is_err());
        assert!(row.location_replaced());
        fs::remove_file(&dir)?;
        fs::rename(&actual, &dir)?;
        for name in [
            "project.json",
            ".git",
            ".git/layerwork",
            ".git/layerwork/editor.lock",
        ] {
            let path = dir.join(name);
            fs::rename(&path, &actual)?;
            symlink(&actual, &path)?;
            assert!(Project::open_listed(&row).is_err(), "{name}");
            fs::remove_file(&path)?;
            fs::rename(&actual, &path)?;
        }
        Project::open_listed(&row)?;
        Ok(())
    }

    #[test]
    fn failed_index_update_rolls_back_folder_metadata_and_keeps_all_files() -> Result<()> {
        let t = tempfile::tempdir()?;
        let old = t.path().canonicalize()?.join("Tray");
        let mut project = Project::create(&old, "Tray", SCENE)?;
        let library = Library::open(&t.path().join("db"))?;
        library.index_project(&project)?;
        let head = project.head()?;
        project.save_draft(br#"{"edit":1}"#)?;
        let draft = project.draft()?;
        fs::write(old.join("Notes"), b"My measurements")?;
        library.connection.execute_batch("CREATE TRIGGER block_update BEFORE UPDATE ON project_index BEGIN SELECT RAISE(ABORT, 'Simulated write error'); END;")?;
        assert!(library
            .rename_managed(&mut project, "Shelf", "Shelf")
            .is_err());
        assert!(!t.path().join("Shelf").exists());
        assert_eq!(project.root(), old);
        assert_eq!(project.name(), "Tray");
        assert!(Project::open(&old).is_err());
        drop(project);
        let reopened = Project::open(&old)?;
        assert_eq!(reopened.name(), "Tray");
        assert_eq!(reopened.head()?, head);
        assert_eq!(reopened.draft()?, draft);
        assert_eq!(fs::read(old.join("Notes"))?, b"My measurements");
        assert_eq!(library.recent_projects()?[0].root, old);
        Ok(())
    }
}
