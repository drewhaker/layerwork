use anyhow::Result;
use layerwork_storage::{digest, restore, Library, Project};

#[test]
fn display_name_follows_branches_backups_and_drafts() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let project_path = root.join("original");
    let mut p = Project::create(&project_path, "Rack", b"{}")?;
    let head = p.head()?;
    p.fork("clips", "main")?;
    p.save_draft(b"[]")?;
    p.rename("  Utensil tray  ")?;
    assert_eq!(p.name(), "Utensil tray");
    assert!(p.rename("  ").is_err());
    assert!(p.rename("multi\nline").is_err());
    assert_eq!(p.head()?, head);
    p.switch("main")?;
    p.rename("Spice tray")?;
    drop(p);
    let p = Project::open(&project_path)?;
    assert_eq!(p.name(), "Spice tray");
    p.switch("clips")?;
    assert_eq!(p.draft()?.unwrap(), b"[]");
    let db = Library::open(&root.join("library.sqlite3"))?;
    db.backup(&p, &root.join("backup"))?;
    restore(&root.join("backup"), &root.join("restored"))?;
    let restored = Project::open(&root.join("restored/project"))?;
    assert_eq!(restored.id(), p.id());
    assert_eq!(restored.name(), p.name());
    assert_eq!(restored.draft()?, p.draft()?);
    Ok(())
}

#[test]
fn duplicate_uses_exact_checkpoint_and_starts_independent_history() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let p = Project::create(&root.join("original"), "Rack", br#"{"sources":{}}"#)?;
    let payload = b"model.stl";
    let hash = digest(payload);
    let bytes = serde_json::to_vec(&serde_json::json!({"sources":{"rack":hash}}))?;
    p.put_draft_with_assets(&bytes, &[payload.to_vec()])?;
    let base = p.commit(&bytes, "Import part")?;
    p.tag("baseline", &base)?;
    p.fork("test", "HEAD")?;
    p.save_draft(br#"{"sources":{}}"#)?;
    let copy_path = root.join("new copy");
    let mut copy = p.duplicate(&copy_path, "Independent", "baseline")?;
    assert_ne!(copy.id(), p.id());
    assert_eq!(copy.name(), "Independent");
    assert_eq!(copy.scene("HEAD")?, p.scene(&base)?);
    assert_eq!(copy.history("HEAD")?.len(), 1);
    assert_eq!(copy.branches()?, vec!["main"]);
    assert!(copy.tags()?.is_empty());
    assert!(copy.draft()?.is_none());
    assert_eq!(copy.asset("main", &hash)?, payload);
    copy.rename("Independent copy")?;
    assert_eq!(p.name(), "Rack");
    assert!(p.draft()?.is_some());
    assert!(p.duplicate(&copy_path, "collision", "HEAD").is_err());
    assert!(p
        .duplicate(&p.root().join("inside"), "nested", "HEAD")
        .is_err());
    assert!(!p.root().join("inside").exists());
    Ok(())
}

#[test]
fn archive_is_reversible_and_does_not_move_or_edit_the_repository() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let mut a = Project::create(&root.join("a"), "A", b"{}")?;
    let head = a.head()?;
    let b = Project::create(&root.join("b"), "B", b"[]")?;
    let db = Library::open(&root.join("library.sqlite3"))?;
    assert!(db.set_archived(a.id(), true).is_err());
    db.index_project(&a)?;
    db.index_project(&b)?;
    assert_eq!(db.recent_projects()?[0].id, b.id());
    db.set_archived(a.id(), true)?;
    a.rename("Updated name")?;
    db.index_project(&a)?;
    let recent = db.recent_projects()?;
    assert_eq!(recent.len(), 2);
    assert_eq!(recent[0].id, a.id());
    assert_eq!(recent[0].root, a.root());
    assert_eq!(recent[0].name, a.name());
    assert!(recent[0].archived);
    assert!(a.root().is_dir());
    assert_eq!(a.head()?, head);
    db.backup(&a, &root.join("backup"))?;
    restore(&root.join("backup"), &root.join("restored"))?;
    let restored = Library::open(&root.join("restored/data-home/layerwork/library.sqlite3"))?;
    let original = restored.recent_projects()?;
    assert!(original[0].archived);
    assert_eq!(original[0].name, a.name());
    assert_eq!(
        original[0].root,
        root.join("restored/project").canonicalize()?
    );
    db.set_archived(a.id(), false)?;
    assert!(!db.recent_projects()?[0].archived);
    Ok(())
}
