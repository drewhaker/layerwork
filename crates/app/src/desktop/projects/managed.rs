//! Name-to-folder policy for desktop projects. The CLI remains path based.
use super::super::*;
use anyhow::ensure;
use std::fs;

#[derive(Debug)]
pub(super) struct Target {
    pub name: String,
    pub path: PathBuf,
}

/// Project titles are labels. A slash or leading dot in one never becomes a
/// directory component, and a second copy has a distinct name in the picker.
pub(super) fn target(base: &Path, title: &str, current: Option<&Path>) -> Result<Target> {
    let title = title.trim();
    ensure!(
        !title.is_empty() && title.chars().count() <= 240 && !title.chars().any(char::is_control),
        "Choose a project name of 1–240 printable characters"
    );
    fs::create_dir_all(base).context("Check the default project location in Settings")?;
    let root = base.canonicalize()?;
    ensure!(
        !root.join("project.json").is_file() || !root.join(".git").is_dir(),
        "Choose a location outside existing projects in Settings"
    );
    let mut leaf = title.replace(['/', '\\'], "-");
    leaf = leaf.trim_start_matches(['.', ' ']).trim_end().to_string();
    if leaf.is_empty() {
        leaf = "Project".to_string();
    }
    if leaf.len() > 220 {
        leaf.truncate(leaf.floor_char_boundary(220));
    }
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
        return Ok(Target {
            name: format!("{title}{suffix}"),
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

pub(in crate::desktop) fn create(
    base: &Path,
    name: &str,
    printer: Printer,
    demo: bool,
    data: &Path,
) -> Result<Bench> {
    let to = target(base, name, None)?;
    // Reserve this directory ourselves. If another process won a race, it
    // must not be initialized, even if that folder still appears empty.
    fs::create_dir(&to.path)?;
    let mut b = Bench::create_on(&to.path, demo, printer, data)?;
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

pub(super) fn rename(b: &mut Bench, base: &Path, title: &str) -> Result<()> {
    b.writable()?;
    let src = b.project.root();
    let parent = src.parent().context("Missing project location")?;
    let managed = base.canonicalize().is_ok_and(|p| p == parent)
        || fs::read_to_string(src.join(".git/layerwork/desktop-project"))
            .is_ok_and(|id| id == b.project.id());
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
    fn project_titles_cannot_escape_the_location_and_copies_are_distinct() -> Result<()> {
        let t = tempfile::tempdir()?;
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
        std::os::unix::fs::symlink(t.path().join("missing"), root.join("Design"))?;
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
    fn changing_the_location_only_affects_future_projects() -> Result<()> {
        let t = tempfile::tempdir()?;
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
