use anyhow::Result;
use layerwork_storage::{digest, restore, Library, Project};

#[test]
fn a_deleted_branch_cannot_lose_its_draft_or_pass_it_to_a_new_fork() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let p = Project::create(&root.join("original"), "Sample", b"{}")?;
    let library = Library::open(&root.join("library.db"))?;
    p.fork("trial", "main")?;
    let base = p.commit(b"[1]", "Trial baseline")?;
    let hash = p.put_asset(b"new STL")?;
    p.save_draft(b"[1,2]")?;
    let draft = p.draft()?.unwrap();
    p.switch("main")?;
    p.save_draft(b"[3]")?;
    let main_draft = p.draft()?;
    assert!(std::process::Command::new("git")
        .current_dir(p.root())
        .args(["branch", "-D", "trial"])
        .output()?
        .status
        .success());

    let backup = root.join("backup");
    for failure in [p.fork("trial", "main"), library.backup(&p, &backup)] {
        let error = format!("{:#}", failure.unwrap_err());
        assert!(error.contains(&base), "{error}");
        assert!(error.contains(&digest(b"trial")), "{error}");
        assert!(
            error.contains("restore its original branch name"),
            "{error}"
        );
    }
    assert!(!backup.exists());
    assert_eq!(p.branch()?, "main");
    assert_eq!(p.draft()?, main_draft);
    assert_eq!(p.branches()?, ["main"]);
    p.fork("other", "main")?;
    assert!(p.draft()?.is_none());
    p.switch("main")?;

    // Follow the diagnostic and prove the restored draft still has its STL.
    assert!(std::process::Command::new("git")
        .current_dir(p.root())
        .args(["branch", "trial", &base])
        .status()?
        .success());
    library.backup(&p, &backup)?;
    let destination = root.join("restored");
    restore(&backup, &destination)?;
    let restored = Project::open(&destination.join("project"))?;
    assert_eq!(restored.draft()?, main_draft);
    restored.switch("trial")?;
    assert_eq!(restored.head()?, base);
    assert_eq!(restored.draft()?, Some(draft.clone()));
    let committed = restored.commit(&draft, "Recover trial")?;
    assert_eq!(restored.asset(&committed, &hash)?, b"new STL");
    Ok(())
}

#[test]
fn renamed_branch_keeps_queued_imports_even_before_a_draft_is_written() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let p = Project::create(&root.join("original"), "Sample", b"{}")?;
    let library = Library::open(&root.join("library.db"))?;
    p.fork("sample", "main")?;
    let hash = p.put_asset(b"new STL")?;
    p.switch("main")?;
    assert!(std::process::Command::new("git")
        .current_dir(p.root())
        .args(["branch", "-m", "sample", "renamed"])
        .status()?
        .success());
    let backup = root.join("backup");
    assert!(p.fork("sample", "HEAD").is_err());
    assert!(library.backup(&p, &backup).is_err());
    assert!(!backup.exists());
    let queue = p
        .root()
        .join(".git/layerwork/imports")
        .join(digest(b"sample"));
    assert_eq!(std::fs::read(queue.join(&hash))?, b"new STL");
    // Moving that file to safety leaves an empty queue, which is harmless.
    std::fs::rename(queue.join(hash), root.join("recovered.stl"))?;
    library.backup(&p, &backup)?;
    p.fork("sample", "HEAD")?;
    assert!(p.draft()?.is_none());
    Ok(())
}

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
