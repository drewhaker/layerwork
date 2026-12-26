use anyhow::Result;
use layerwork_storage::{digest, restore, Library, Project};

fn git(p: &Project, args: &[&str]) -> Result<String> {
    let result = std::process::Command::new("git")
        .current_dir(p.root())
        .args(args)
        .output()?;
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    Ok(String::from_utf8(result.stdout)?.trim().to_owned())
}

#[test]
fn deletion_protects_main_current_pending_and_non_local_names() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let p = Project::create(&tmp.path().join("project"), "Test", b"{}")?;
    p.tag("label", "HEAD")?;
    p.fork("trial", "main")?;
    for name in [
        "main",
        "trial",
        "HEAD",
        "label",
        "main^",
        "main..trial",
        "refs/heads/trial",
        "-f",
        "unknown",
        "",
        &p.head()?,
    ] {
        assert!(p.preview_delete_branch(name).is_err(), "{name}");
    }
    p.save_draft(b"[1]")?;
    p.switch("main")?;
    assert!(p.preview_delete_branch("trial").is_err());
    p.switch("trial")?;
    assert_eq!(p.draft()?.unwrap(), b"[\n  1\n]");
    p.discard_draft()?;
    p.put_asset(b"Pending import")?;
    p.switch("main")?;
    assert!(p.preview_delete_branch("trial").is_err());
    p.switch("trial")?;
    p.discard_draft()?;
    p.switch("main")?;
    git(&p, &["symbolic-ref", "refs/heads/alias", "refs/heads/main"])?;
    assert!(p.preview_delete_branch("alias").is_err());
    git(&p, &["symbolic-ref", "--delete", "refs/heads/alias"])?;
    let linked = tmp.path().join("linked");
    git(&p, &["worktree", "add", linked.to_str().unwrap(), "trial"])?;
    assert!(p.preview_delete_branch("trial").is_err());
    git(&p, &["worktree", "remove", linked.to_str().unwrap()])?;
    let reviewed = p.preview_delete_branch("trial")?;
    assert_eq!(reviewed.unmerged, 0);
    p.delete_branch(&reviewed, "")?;
    assert_eq!(p.branches()?, ["main"]);
    assert_eq!(p.tags()?, ["label"]);
    Ok(())
}

#[test]
fn unmerged_branch_and_assets_recover_after_backup_with_reused_name() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let p = Project::create(&root.join("project"), "Test", b"{}")?;
    p.fork("layout/left", "main")?;
    let bytes = b"unmerged geometry";
    let hash = p.put_asset(bytes)?;
    let tip = p.commit(b"[1]", "Unmerged work")?;
    p.switch("main")?;
    let stale = p.preview_delete_branch("layout/left")?;
    p.commit(b"[2]", "Changed main")?;
    assert!(p.delete_branch(&stale, "layout/left").is_err());
    let preview = p.preview_delete_branch("layout/left")?;
    assert_eq!(preview.unmerged, 1);
    assert!(p.delete_branch(&preview, "").is_err());
    assert!(p.delete_branch(&preview, "layout/right").is_err());
    assert_eq!(p.resolve("layout/left")?, tip);
    p.delete_branch(&preview, "layout/left")?;
    assert_eq!(p.branches()?, ["main"]);
    assert_eq!(p.deleted_branches()?.len(), 1);
    p.fork("layout/left", "main")?;
    let library = Library::open(&root.join("library.db"))?;
    library.backup(&p, &root.join("backup"))?;
    restore(&root.join("backup"), &root.join("restored"))?;
    let recovered = Project::open(&root.join("restored/project"))?;
    let archive = recovered.deleted_branches()?.remove(0);
    assert_eq!(archive.name, "layout/left");
    assert_eq!(archive.tip, tip);
    assert!(recovered.restore_branch(&archive, &archive.name).is_err());
    recovered.restore_branch(&archive, "restored")?;
    assert!(recovered.deleted_branches()?.is_empty());
    assert_eq!(recovered.resolve("restored")?, tip);
    assert_eq!(recovered.asset("restored", &hash)?, bytes);
    assert_eq!(digest(bytes), hash);
    assert!(recovered.restore_branch(&archive, "again").is_err());
    Ok(())
}
