use anyhow::Result;
use layerwork_storage::{digest, restore, Library, Project};

#[test]
fn observations_and_photos_follow_immutable_inputs_through_backup() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let p = Project::create(&root.join("project"), "Rack", b"{}")?;
    let library = Library::open(&root.join("library.db"))?;
    let rev = p.head()?;
    let photo = root.join("photo.png");
    let bytes = include_bytes!("test-photo.png");
    std::fs::write(&photo, bytes)?;
    let id = p.record_test(
        "HEAD",
        "pin-3",
        "success",
        "Measured fit on the A1",
        Some(&photo),
    )?;
    assert_eq!(p.head()?, rev);
    assert!(p.draft()?.is_none());
    p.commit(b"[]", "New plate")?;
    assert!(p.tests("HEAD")?.is_empty());
    assert!(p.record_test("HEAD", "pin-2", "guess", "", None).is_err());
    std::fs::write(&photo, b"unknown")?;
    assert!(p
        .record_test("HEAD", "pin-2", "failure", "Broke", Some(&photo))
        .is_err());
    library.backup(&p, &root.join("backup"))?;
    restore(&root.join("backup"), &root.join("copy"))?;
    let restored = Project::open(&root.join("copy/project"))?;
    let observations = restored.tests(&rev)?;
    let r = &observations[0];
    assert_eq!(r.id, id);
    assert_eq!(r.photo_sha256, Some(digest(bytes)));
    assert!(!r.recorded_at.is_empty());
    let content = std::process::Command::new("git")
        .current_dir(restored.root())
        .args(["show", &format!("refs/layerwork/tests/{id}:photo")])
        .output()?;
    assert!(content.status.success());
    assert_eq!(content.stdout, bytes);
    Ok(())
}
