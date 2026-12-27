//! Name-to-folder policy for desktop projects. The CLI remains path based.
use super::super::*;
use anyhow::ensure;
use std::fs;

#[derive(Debug)]
pub(super) struct Target {
    pub name: String,
    pub path: PathBuf,
}

/// Check the existing portion *before* creating missing directories. In
/// particular, an alias into a project's models or .git directory must never
/// cause a write, even when the requested location does not yet exist.
fn location(base: &Path) -> Result<PathBuf> {
    let mut existing = base;
    while let Err(e) = existing.symlink_metadata() {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(e.into());
        }
        existing = existing.parent().context("Missing project location")?;
    }
    let parent = existing.canonicalize()?;
    ensure!(parent.is_dir(), "Project location must be a directory");
    let rest = base.strip_prefix(existing)?;
    ensure!(
        rest.components()
            .all(|c| matches!(c, std::path::Component::Normal(_))),
        "Choose a direct path without .. after a missing folder"
    );
    outside_projects(&parent)?;
    let root = parent.join(rest);
    fs::create_dir_all(&root)?;
    ensure!(
        root.canonicalize()? == root,
        "Project location changed. Try again."
    );
    Ok(root)
}

pub(super) fn outside_projects(parent: &Path) -> Result<()> {
    for dir in parent.ancestors() {
        let project = dir.join("project.json").is_file() && dir.join(".git").is_dir();
        let backup = dir.join("project.bundle").is_file() && dir.join("backup.json").is_file();
        let recovered = dir.join("data-home/layerwork/library.sqlite3").is_file()
            && dir.join("project/project.json").is_file();
        ensure!(
            !(project || backup || recovered),
            "Choose a location outside existing projects, backups and restored copies"
        );
    }
    Ok(())
}

/// Save settings only when this directory supports discovery and creation.
/// Reserve our own empty directory and never remove an existing entry.
pub(in crate::desktop) fn check_location(base: &Path) -> Result<()> {
    let root = location(base).context("Check the project location")?;
    fs::read_dir(&root).context("Cannot list projects here")?;
    let check = root.join(format!(".layerwork-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&check).context("Cannot create projects here")?;
    fs::remove_dir(check).context("Cannot remove the temporary project folder")?;
    Ok(())
}

fn folder_name(title: &str, windows: bool) -> String {
    let mut leaf = title.replace(['/', '\\'], "-");
    if windows {
        leaf = leaf.replace(['<', '>', ':', '"', '|', '?', '*'], "-");
    }
    let leaf = leaf.trim_start_matches(['.', ' ']).trim_end();
    let leaf = &leaf[..leaf.floor_char_boundary(220)];
    let leaf = if windows {
        leaf.trim_end_matches([' ', '.'])
    } else {
        leaf
    };
    if leaf.is_empty() {
        "Project".into()
    } else if windows && !layerwork_fs::valid_windows_filename(leaf) {
        format!("_{leaf}")
    } else {
        leaf.to_owned()
    }
}

/// Project titles are labels. A slash or leading dot in one never becomes a
/// directory component, and a second copy has a distinct name in the picker.
pub(super) fn target(base: &Path, title: &str, current: Option<&Path>) -> Result<Target> {
    const MAX_TITLE: usize = 240;
    let title = title.trim();
    ensure!(
        !title.is_empty()
            && title.chars().count() <= MAX_TITLE
            && !title.chars().any(char::is_control),
        "Choose a project name of 1–{MAX_TITLE} printable characters"
    );
    let root = location(base).context("Check the default project location in Settings")?;
    let leaf = folder_name(title, cfg!(windows));
    for n in 1..=100_000 {
        let suffix = if n == 1 {
            String::new()
        } else {
            format!(" {n}")
        };
        let path = root.join(format!("{leaf}{suffix}"));
        if Some(path.as_path()) != current {
            match path.symlink_metadata() {
                Ok(_) => continue,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
        }
        // The numeric suffix also counts toward the editable title limit.
        let prefix: String = title.chars().take(MAX_TITLE - suffix.len()).collect();
        return Ok(Target {
            name: format!("{}{suffix}", prefix.trim_end()),
            path,
        });
    }
    Err(anyhow!("Could not allocate a unique project name"))
}

fn mark(p: &layerwork_storage::Project) -> Result<()> {
    let path = p.root().join(".git/layerwork/desktop-project");
    let mut file = fs::File::create_new(path)?;
    std::io::Write::write_all(&mut file, p.id().as_bytes())?;
    file.sync_all()?;
    Ok(())
}

#[cfg(test)]
pub(in crate::desktop) fn create(
    base: &Path,
    name: &str,
    printer: Printer,
    demo: bool,
    data: &Path,
) -> Result<Bench> {
    create_configured(base, name, printer, Default::default(), None, demo, data)
}

pub(in crate::desktop) fn create_configured(
    base: &Path,
    name: &str,
    printer: Printer,
    hardware: crate::document::PrinterSetups,
    machine: Option<crate::document::printers::Instance>,
    demo: bool,
    data: &Path,
) -> Result<Bench> {
    hardware.validate()?;
    let to = target(base, name, None)?;
    // Reserve this directory ourselves. If another process won a race, it
    // must not be initialized, even if that folder still appears empty.
    fs::create_dir(&to.path)?;
    let mut b = Bench::create_with_machine(&to.path, demo, printer, hardware, machine, data)?;
    mark(&b.project)?;
    if b.project.name() != to.name {
        b.project.rename(&to.name)?;
        b.refresh_index()?;
    }
    Ok(b)
}

pub(in crate::desktop) fn duplicate(
    src: &layerwork_storage::Project,
    base: &Path,
    name: &str,
    revision: &str,
    data: &Path,
) -> Result<Bench> {
    let to = target(base, name, None)?;
    let copy = src.duplicate(&to.path, &to.name, revision)?;
    mark(&copy)?;
    drop(copy);
    Bench::open(&to.path, data)
}

pub(in crate::desktop) fn is_recovery(b: &Bench) -> bool {
    let root = b.project.root();
    root.ends_with("project")
        && root
            .parent()
            .is_some_and(|parent| b.data == parent.join("data-home/layerwork"))
}

pub(super) fn rename(b: &mut Bench, base: &Path, title: &str) -> Result<()> {
    b.writable()?;
    let src = b.project.root();
    let parent = src.parent().context("Missing project location")?;
    let managed = !is_recovery(b)
        && (base.canonicalize().is_ok_and(|p| p == parent)
            || fs::read_to_string(src.join(".git/layerwork/desktop-project"))
                .is_ok_and(|id| id == b.project.id()));
    if managed {
        let to = target(parent, title, Some(src))?;
        let folder = to
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .context("Invalid folder name")?;
        b.lib.rename_managed(&mut b.project, &to.name, folder)
    } else {
        // Retain the original location of externally maintained repositories
        // and of recovered projects whose adjacent library owns their paths.
        b.project.rename(title)?;
        b.refresh_index()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_folders_accept_printable_titles_without_creating_devices_or_streams() {
        for title in [
            "CON.txt",
            " . NUL",
            "LPT1",
            "Plate:<B>?*",
            "A|B.",
            "../.",
            "茶",
        ] {
            assert!(layerwork_fs::valid_windows_filename(&folder_name(
                title, true
            )));
        }
        assert_eq!(folder_name("CON.txt", true), "_CON.txt");
        assert_eq!(folder_name("A:B", false), "A:B");
    }

    #[test]
    fn project_titles_cannot_escape_the_location_and_copies_are_distinct() -> Result<()> {
        let t = crate::desktop::temporary_root()?;
        let root = t.path().join("Projects");
        let data = t.path().join("Library");
        let mut b = create(&root, "Clips / A", Printer::A1Mini, false, &data)?;
        assert_eq!(b.project.root(), root.join("Clips - A"));
        assert_eq!(b.project.name(), "Clips / A");
        let c = duplicate(&b.project, &root, "Clips / A", "HEAD", &data)?;
        assert_eq!(c.project.name(), "Clips / A 2");
        assert_eq!(c.project.root(), root.join("Clips - A 2"));
        assert_ne!(b.project.id(), c.project.id());
        rename(&mut b, &root, "Clips / A 2")?;
        assert_eq!(b.project.root(), root.join("Clips - A 2 2"));
        rename(&mut b, &root, "../test")?;
        assert_eq!(b.project.root().parent(), Some(root.as_path()));
        #[cfg(unix)]
        std::os::unix::fs::symlink(t.path().join("missing"), root.join("Design"))?;
        #[cfg(windows)]
        fs::create_dir(root.join("Design"))?;
        let d = create(&root, "Design", Printer::A1, false, &data)?;
        assert_eq!(d.project.name(), "Design 2");
        assert!(!t.path().join("missing").exists());
        let name = "茶".repeat(160);
        assert_eq!(
            create(&root, &name, Printer::A1, false, &data)?
                .project
                .name(),
            name
        );
        Ok(())
    }
    #[test]
    fn collision_suffixes_fit_the_title_limit_after_create_copy_and_rename() -> Result<()> {
        let t = crate::desktop::temporary_root()?;
        let root = t.path().join("Projects");
        let data = t.path().join("data");
        let title = "茶".repeat(240);
        let first = create(&root, &title, Printer::A1, false, &data)?;
        let second = create(&root, &title, Printer::A1, false, &data)?;
        let third = duplicate(&first.project, &root, &title, "HEAD", &data)?;
        let mut fourth = create(&root, "Rename me", Printer::A1, false, &data)?;
        rename(&mut fourth, &root, &title)?;
        assert_eq!(first.project.name(), title);
        for (b, n) in [(&second, 2), (&third, 3), (&fourth, 4)] {
            let name = b.project.name();
            assert_eq!(name, format!("{} {n}", "茶".repeat(238)));
            assert!(target(&root, name, None).is_ok());
        }
        Ok(())
    }

    #[test]
    fn changing_the_location_only_affects_future_projects() -> Result<()> {
        let t = crate::desktop::temporary_root()?;
        let data = t.path().join("data");
        let old = t.path().join("old");
        let new = t.path().join("new");
        let mut b = create(&old, "Was", Printer::A1, false, &data)?;
        let c = create(&new, "Now", Printer::A1, false, &data)?;
        rename(&mut b, &new, "Then")?;
        assert_eq!(b.project.root(), old.join("Then"));
        assert_eq!(c.project.root(), new.join("Now"));
        assert_eq!(c.lib.projects_in(&new)?.len(), 2);
        Ok(())
    }
}
