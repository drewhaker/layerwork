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

#[test]
fn merge_between_other_branches_keeps_main_and_combines_both_asset_sets() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let p = Project::create(&tmp.path().join("project"), "Test", br#"{"sources":{}}"#)?;
    let base = p.head()?;
    p.fork("layout/left", "main")?;
    let left = p.put_asset(b"left mesh")?;
    let incoming = p.commit(
        &serde_json::to_vec(&serde_json::json!({"sources":{"left":left}}))?,
        "Add left part",
    )?;
    p.fork("assembly/v2", "main")?;
    let right = p.put_asset(b"right mesh")?;
    let target = p.commit(
        &serde_json::to_vec(&serde_json::json!({"sources":{"right":right}}))?,
        "Add right part",
    )?;
    p.switch("main")?;
    let main = p.commit(b"[1]", "Unrelated work")?;
    let preview = p.preview_merge_into("layout/left", "assembly/v2")?;
    assert_eq!(preview.base, base);
    assert_eq!(preview.source, "layout/left");
    assert_eq!(preview.incoming, incoming);
    assert_eq!(preview.destination, "assembly/v2");
    assert_eq!(preview.target, target);
    assert_eq!(p.branch()?, "main");
    assert_eq!(p.head()?, main);

    let both = serde_json::to_vec(&serde_json::json!({"sources":{"left":left,"right":right}}))?;
    let merged = p.merge_into(&preview, &both)?;
    assert_eq!(p.branch()?, "assembly/v2");
    assert_eq!(p.head()?, merged);
    assert_eq!(p.resolve("HEAD^1")?, target);
    assert_eq!(p.resolve("HEAD^2")?, incoming);
    assert_eq!(p.resolve("layout/left")?, incoming);
    assert_eq!(p.resolve("main")?, main);
    assert_eq!(p.asset("HEAD", &left)?, b"left mesh");
    assert_eq!(p.asset("HEAD", &right)?, b"right mesh");
    assert_eq!(
        git(&p, &["log", "-1", "--format=%s"])?,
        "Merge layout/left into assembly/v2"
    );
    assert!(p.preview_merge_into("layout/left", "assembly/v2").is_err());
    assert!(git(&p, &["status", "--porcelain"])?.is_empty());

    // Main can supply changes without being the publication target.
    let from_main = p.preview_merge_into("main", "assembly/v2")?;
    p.merge_into(&from_main, &both)?;
    assert_eq!(p.branch()?, "assembly/v2");
    assert_eq!(p.resolve("HEAD^1")?, merged);
    assert_eq!(p.resolve("HEAD^2")?, main);
    assert_eq!(p.resolve("main")?, main);
    Ok(())
}

#[test]
fn reviewed_merge_cannot_be_redirected_to_another_branch_or_a_new_tip() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let p = Project::create(&tmp.path().join("project"), "Test", b"{}")?;
    let main = p.head()?;
    p.create_refs("main", Some("assembly"), None)?;
    p.fork("trial", "main")?;
    let incoming = p.commit(b"[1]", "One")?;
    p.create_refs("trial", Some("same-trial"), None)?;
    let preview = p.preview_merge_into("trial", "assembly")?;
    assert!(p.merge_into_main(&preview, b"[]").is_err());
    let mut redirected = preview.clone();
    redirected.destination = "main".into();
    assert!(p.merge_into(&redirected, b"[]").is_err());
    assert!(p.merge_into_main(&redirected, b"[]").is_err());
    let mut swapped = preview.clone();
    swapped.source = "same-trial".into();
    assert!(p.merge_into(&swapped, b"[]").is_err());
    assert_eq!(p.branch()?, "trial");
    assert_eq!(p.resolve("assembly")?, main);
    // Check a changed selection with the same source and destination tips.
    p.switch("main")?;
    assert!(p.merge_into(&preview, b"[]").is_err());
    p.switch("assembly")?;
    let advanced = p.commit(b"[2]", "Two")?;
    p.switch("trial")?;
    assert!(p.merge_into(&preview, b"[]").is_err());
    assert_eq!(p.resolve("main")?, main);
    assert_eq!(p.resolve("assembly")?, advanced);
    assert_eq!(p.resolve("trial")?, incoming);
    assert_eq!(p.branch()?, "trial");
    Ok(())
}

#[test]
fn destinations_must_be_direct_available_branches_with_saved_work() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let p = Project::create(&tmp.path().join("project"), "Test", b"{}")?;
    let main = p.head()?;
    p.create_refs("main", Some("assembly/v2"), Some("label"))?;
    p.fork("trial", "main")?;
    let incoming = p.commit(b"[1]", "One")?;
    git(&p, &["symbolic-ref", "refs/heads/alias", "refs/heads/main"])?;
    for name in [
        "trial",
        "alias",
        "assembly",
        "HEAD",
        "label",
        "main~1",
        "refs/heads/main",
        "refs/layerwork/deleted/trial",
        "-f",
        "unknown",
        "",
        &main,
    ] {
        assert!(p.preview_merge_into("trial", name).is_err(), "{name}");
    }

    let preview = p.preview_merge_into("trial", "assembly/v2")?;
    let linked = tmp.path().join("linked");
    git(
        &p,
        &["worktree", "add", linked.to_str().unwrap(), "assembly/v2"],
    )?;
    assert!(p.merge_into(&preview, b"[]").is_err());
    git(&p, &["worktree", "remove", linked.to_str().unwrap()])?;
    p.switch("assembly/v2")?;
    p.save_draft(b"[2]")?;
    p.switch("trial")?;
    assert!(p.merge_into(&preview, b"[]").is_err());
    p.switch("assembly/v2")?;
    assert!(p.draft()?.is_some());
    p.discard_draft()?;
    p.put_asset(b"pending import")?;
    p.switch("trial")?;
    assert!(p.preview_merge_into("trial", "assembly/v2").is_err());
    p.switch("assembly/v2")?;
    p.discard_draft()?;
    p.switch("main")?;
    let preview = p.preview_merge_into("trial", "assembly/v2")?;
    p.save_draft(b"[3]")?;
    assert!(p.merge_into(&preview, b"[]").is_err());
    assert!(p.draft()?.is_some());
    assert_eq!(p.head()?, main);
    assert_eq!(p.resolve("assembly/v2")?, main);
    assert_eq!(p.resolve("trial")?, incoming);
    Ok(())
}

#[test]
fn assistant_review_only_merges_the_approved_tip_into_the_open_base() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let p = Project::create(&tmp.path().join("project"), "Test", b"{}")?;
    let main = p.head()?;
    p.fork("assembly", "main")?;
    let base = p.commit(b"[1]", "Base")?;
    p.fork("ai-trial", "assembly")?;
    let tip = p.commit(b"[1,2]", "Suggested edit")?;
    p.create_refs("ai-trial", Some("manual"), None)?;
    p.switch("assembly")?;
    assert!(p.merge_assistant_review("manual", &base, &tip).is_err());
    assert!(p.merge_assistant_review("ai-trial", &base, &base).is_err());
    assert!(p.merge_assistant_review("ai-trial", &main, &tip).is_err());
    assert_eq!(p.head()?, base);
    p.merge_assistant_review("ai-trial", &base, &tip)?;
    assert_eq!(p.resolve("HEAD^1")?, base);
    assert_eq!(p.resolve("HEAD^2")?, tip);
    assert_eq!(p.scene("HEAD")?, p.scene("ai-trial")?);
    assert_eq!(p.branch()?, "assembly");
    assert_eq!(p.resolve("main")?, main);
    Ok(())
}
