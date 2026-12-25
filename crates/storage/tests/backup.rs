use anyhow::Result;
use layerwork_storage::{digest, restore, Library, Project};

#[test]
fn existing_branch_and_tag_with_the_same_name_require_qualified_refs_after_restore() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let p = Project::create(&root.join("original"), "Sample", b"[1]")?;
    let base = p.head()?;
    p.fork("variants/pins", &base)?;
    let plates = p.commit(b"[1,2,3]", "Three plates")?;
    // Git and earlier releases allowed this collision, even when diagnostics
    // about ambiguous refnames were disabled in the user's Git configuration.
    for args in [
        ["tag", "variants/pins", &base],
        ["config", "core.warnAmbiguousRefs", "false"],
    ] {
        assert!(std::process::Command::new("git")
            .current_dir(p.root())
            .args(args)
            .status()?
            .success());
    }
    p.save_draft(b"[]")?;
    let backup = root.join("backup");
    Library::open(&root.join("library.db"))?.backup(&p, &backup)?;
    let dest = root.join("restored");
    restore(&backup, &dest)?;
    let copy = Project::open(&dest.join("project"))?;
    for project in [&p, &copy] {
        for rev in ["variants/pins", "variants/pins~0", "variants/pins^{commit}"] {
            let error = project.resolve(rev).unwrap_err().to_string();
            assert!(error.contains("refs/heads/variants/pins"), "{error}");
            assert!(error.contains("refs/tags/variants/pins"), "{error}");
        }
        assert!(project.fork("copy", "variants/pins").is_err());
        assert_eq!(project.resolve("refs/heads/variants/pins")?, plates);
        assert_eq!(project.resolve("refs/tags/variants/pins")?, base);
        assert_eq!(project.resolve("refs/heads/variants/pins^")?, base);
        project.switch("main")?;
        project.switch("variants/pins")?;
        assert_eq!(project.head()?, plates);
        assert_eq!(project.draft()?.unwrap(), b"[]");
        project.fork("copy", "refs/tags/variants/pins")?;
        assert_eq!(project.head()?, base);
    }
    Ok(())
}

#[test]
fn restore_relocates_history_exports_and_uncommitted_imports() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let t = tmp.path();
    let p = Project::create(&t.join("original"), "Sample", b"{}")?;
    let lib = Library::open(&t.join("library.db"))?;
    lib.save_profile("red", br#"{"color":"red"}"#)?;
    p.tag("base", "HEAD")?;
    p.fork("pin", "HEAD")?;
    let hash = p.put_asset(b"STL bytes")?;
    p.save_draft(br#"{"pin":2}"#)?;
    p.switch("main")?;
    let file = t.join("example.3mf");
    std::fs::write(&file, b"test export")?;
    lib.record_export(
        "test",
        p.id(),
        &p.head()?,
        &file,
        &digest(b"test export"),
        b"{}",
    )?;
    lib.export_event("test", "launch_failed", "Studio absent")?;
    let backup = t.join("backup");
    lib.backup(&p, &backup)?;
    std::fs::remove_file(file)?;
    let dest = t.join("restored");
    restore(&backup, &dest)?;
    let copy = Project::open(&dest.join("project"))?;
    let library = Library::open(&dest.join("data-home/layerwork/library.sqlite3"))?;
    assert_eq!(copy.id(), p.id());
    assert_eq!(copy.branch()?, "main");
    assert_eq!(copy.resolve("base")?, p.head()?);
    copy.switch("pin")?;
    let draft = copy.draft()?.unwrap();
    copy.commit(&draft, "restore import")?;
    assert_eq!(
        std::fs::read(copy.root().join("assets").join(hash))?,
        b"STL bytes"
    );
    let record = &library.exports(copy.id())?[0];
    record.verify()?;
    assert_eq!(record.state, "launch_failed");
    assert_eq!(library.profile("red")?, lib.profile("red")?);
    assert!(restore(&backup, &dest).is_err());
    std::fs::write(
        backup.join("objects").join(digest(b"test export")),
        b"changed",
    )?;
    let bad = t.join("bad");
    assert!(restore(&backup, &bad).is_err());
    assert!(!bad.exists());
    Ok(())
}
