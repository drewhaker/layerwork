use anyhow::Result;
use layerwork_storage::{digest, restore, Library, Project};
use std::{ffi::OsStr, fs, process::Command};

fn round_trip(folder: &OsStr) -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let home = tmp.path().join(folder);
    let project_dir = home.join("design");
    let mut project = Project::create(&project_dir, "Tray", b"{}")?;
    let database = home.join("library.sqlite3");
    let db = Library::open(&database)?;
    // A user may have selected the standard Git for Windows CRLF preference.
    assert!(Command::new("git")
        .current_dir(project.root())
        .args(["config", "core.autocrlf", "true"])
        .status()?
        .success());
    let source = b"solid test\nendsolid test\n";
    let hash = project.put_asset(source)?;
    let revision = project.commit(b"[1]", "Add plate")?;
    assert_eq!(fs::read(project.root().join("assets").join(&hash))?, source);
    project.rename("Rack & clips")?;
    project.save_draft(b"[2]")?;
    db.index_project(&project)?;
    let export = home.join("plate.3mf");
    db.begin_export(
        &project,
        "receipt",
        &revision,
        &export,
        &digest(b"proof"),
        b"{}",
    )?;
    fs::write(&export, b"proof")?;
    drop(project);
    drop(db);

    let db = Library::open(&database)?;
    let row = db.recent_projects()?.remove(0);
    assert_eq!(row.root, project_dir.canonicalize()?);
    let project = Project::open_listed(&row)?;
    assert_eq!(project.name(), "Rack & clips");
    assert!(db.recover_exports(&project)?[0].contains("Recovered"));
    let record = db.exports(project.id())?.remove(0);
    assert_eq!(record.path, export.canonicalize()?);
    record.verify()?;

    let backup = home.join("backup");
    db.backup(&project, &backup)?;
    let recovered = home.join("recovered");
    restore(&backup, &recovered)?;
    let recovered_db = Library::open(&recovered.join("data-home/layerwork/library.sqlite3"))?;
    let row = recovered_db.recent_projects()?.remove(0);
    assert_eq!(row.root, recovered.join("project").canonicalize()?);
    let copy = Project::open_listed(&row)?;
    assert_eq!(copy.head()?, revision);
    assert_eq!(copy.asset(&revision, &hash)?, source);
    assert_eq!(copy.draft()?, project.draft()?);
    recovered_db.exports(copy.id())?[0].verify()?;
    Ok(())
}

#[test]
fn unicode_project_journal_and_backup_paths() -> Result<()> {
    round_trip(OsStr::new("Räck & clips (模型)"))
}

#[cfg(unix)]
#[test]
fn non_utf8_project_journal_and_backup_paths() -> Result<()> {
    use std::os::unix::ffi::OsStrExt;
    round_trip(OsStr::from_bytes(b"Rack \xff"))
}
