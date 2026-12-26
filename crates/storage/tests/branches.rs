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
    recovered.tag("restored/alternate", "HEAD")?;
    assert!(recovered
        .restore_branch(&archive, "restored/alternate")
        .is_err());
    assert_eq!(
        recovered.deleted_branches()?,
        std::slice::from_ref(&archive)
    );
    recovered.restore_branch(&archive, "restored")?;
    assert_eq!(recovered.tags()?, ["restored/alternate"]);
    assert!(recovered.deleted_branches()?.is_empty());
    assert_eq!(recovered.resolve("restored")?, tip);
    assert_eq!(recovered.asset("restored", &hash)?, bytes);
    assert_eq!(digest(bytes), hash);
    assert!(recovered.restore_branch(&archive, "again").is_err());
    Ok(())
}

#[test]
fn merge_is_a_real_two_parent_checkpoint_and_reuses_lineage() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let p = Project::create(&tmp.path().join("project"), "Test", br#"{"sources":{}}"#)?;
    let root = p.head()?;
    p.fork("layout/left", "main")?;
    let bytes = b"incoming mesh";
    let hash = p.put_asset(bytes)?;
    let incoming = serde_json::to_vec(&serde_json::json!({"sources":{"part":hash}}))?;
    let source = p.commit(&incoming, "Add part")?;
    let preview = p.preview_merge_into_main("layout/left")?;
    assert_eq!(preview.base, root);
    let new = p.merge_into_main(&preview, &incoming)?;
    assert_eq!(p.branch()?, "main");
    assert_eq!(p.head()?, new);
    assert_eq!(p.resolve("main^1")?, root);
    assert_eq!(p.resolve("main^2")?, source);
    assert_eq!(p.resolve("layout/left")?, source);
    assert_eq!(p.asset("main", &hash)?, bytes);
    assert!(p.draft()?.is_none());
    assert!(git(&p, &["status", "--porcelain"])?.is_empty());
    assert!(p.preview_merge_into_main("layout/left").is_err());
    assert_eq!(p.preview_delete_branch("layout/left")?.unmerged, 0);
    let main = p.commit(b"[1]", "Main change")?;
    p.switch("layout/left")?;
    let second = p.commit(b"[2]", "More work")?;
    p.switch("main")?;
    let preview = p.preview_merge_into_main("layout/left")?;
    assert_eq!(preview.base, source);
    let merged = p.merge_into_main(&preview, b"[1,2]")?;
    assert_eq!(p.resolve("main^1")?, main);
    assert_eq!(p.resolve("main^2")?, second);
    assert_eq!(p.asset(&merged, &hash)?, bytes);
    assert!(git(&p, &["status", "--porcelain"])?.is_empty());
    Ok(())
}

#[test]
fn stale_merge_unknown_refs_pending_work_and_missing_assets_preserve_both_heads() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let p = Project::create(&tmp.path().join("project"), "Test", b"{}")?;
    let main = p.head()?;
    p.fork("trial", "main")?;
    p.commit(b"[1]", "One")?;
    let stale = p.preview_merge_into_main("trial")?;
    let incoming = p.commit(b"[2]", "Two")?;
    assert!(p.merge_into_main(&stale, b"[]").is_err());
    for name in ["main", "HEAD", "refs/heads/trial", "trial~1", &incoming] {
        assert!(p.preview_merge_into_main(name).is_err(), "{name}");
    }
    let review = p.preview_merge_into_main("trial")?;
    let missing = serde_json::to_vec(&serde_json::json!({"sources":{"file":digest(b"missing")}}))?;
    assert!(p.merge_into_main(&review, &missing).is_err());
    assert_eq!(p.branch()?, "trial");
    assert!(p.draft()?.is_none());
    p.save_draft(b"[3]")?;
    assert!(p.merge_into_main(&review, b"[]").is_err());
    p.switch("main")?;
    assert!(p.preview_merge_into_main("trial").is_err());
    p.switch("trial")?;
    assert!(p.draft()?.is_some());
    p.discard_draft()?;
    p.switch("main")?;
    p.put_asset(b"queued")?;
    assert!(p.preview_merge_into_main("trial").is_err());
    p.discard_draft()?;
    let preview = p.preview_merge_into_main("trial")?;
    std::fs::write(p.root().join("models/scene.json"), b"external change")?;
    assert!(p.merge_into_main(&preview, b"[]").is_err());
    assert_eq!(
        std::fs::read(p.root().join("models/scene.json"))?,
        b"external change"
    );
    assert_eq!(p.resolve("main")?, main);
    assert_eq!(p.resolve("trial")?, incoming);
    Ok(())
}
