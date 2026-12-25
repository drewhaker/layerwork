use anyhow::Result;
use layerwork_storage::{digest, Project};
use tempfile::tempdir;

#[test]
fn branch_and_tag_names_cannot_collide_or_replace_a_saved_draft() -> Result<()> {
    let tmp = tempdir()?;
    let p = Project::create(tmp.path(), "Branches", b"{}")?;
    p.tag("original", "HEAD")?;
    p.tag("test/base", "HEAD")?;
    p.fork("test", "test/base")?;
    let checkpoint = p.commit(b"[1,2,3]", "Three plates")?;
    p.save_draft(b"[4]")?;
    let draft = p.draft()?;
    assert!(p.tag("test", "main").is_err());
    assert!(p.fork("original", "HEAD").is_err());
    assert_eq!(p.branch()?, "test");
    assert_eq!(p.head()?, checkpoint);
    assert_eq!(p.resolve("test")?, checkpoint);
    assert_eq!(p.resolve("test/base")?, p.resolve("main")?);
    assert_eq!(p.draft()?, draft);
    Ok(())
}

#[test]
fn immutable_checkpoints_and_recoverable_branch_drafts() -> Result<()> {
    let tmp = tempdir()?;
    let root = tmp.path().join("rack");
    let project = Project::create(&root, "rack", br#"{"pins":1}"#)?;
    assert!(Project::open(&root).is_err());
    let base = project.head()?;
    project.tag("v2-baseline", &base)?;
    assert!(project.tag("v2-baseline", &base).is_err());
    for branch in ["end-clips", "wide-base", "pivot-pin"] {
        project.fork(branch, &base)?;
    }
    let source = b"opaque source file";
    let hash = project.put_asset(source)?;
    assert_eq!(hash, digest(source));
    let five = br#"{"pins":5}"#;
    project.save_draft(five)?;
    project.switch("main")?;
    assert!(project.draft()?.is_none());
    project.switch("pivot-pin")?;
    let snapshot = project.snapshot(five)?;
    assert_eq!(project.head()?, base);
    assert!(project.draft()?.is_some());
    let revision = project.commit(five, "Five-pin plate")?;
    let id = project.id().to_owned();
    drop(project);
    let project = Project::open(&root)?;
    assert_eq!(project.id(), id);
    assert_eq!(project.history("pivot-pin")?[0].0, revision);
    assert_eq!(project.scene(&revision)?, project.scene(&snapshot)?);
    assert_eq!(project.scene("v2-baseline")?, project.scene("main")?);
    assert!(project.draft()?.is_none());
    assert!(project.fork("-D", &base).is_err());
    assert_eq!(project.branches()?.len(), 4);
    Ok(())
}

#[test]
fn discarded_assets_stay_out_of_future_commits_and_exports_stay_reachable() -> Result<()> {
    use std::process::Command;
    let tmp = tempdir()?;
    let root = tmp.path().join("rack");
    let p = Project::create(&root, "rack", b"{}")?;
    let hash = p.put_asset(b"unused")?;
    p.save_draft(b"{}")?;
    p.discard_draft()?;
    p.fork("trial", "main")?;
    p.switch("main")?;
    p.commit(b"{}", "Main checkpoint")?;
    assert!(!Command::new("git")
        .current_dir(&root)
        .args(["cat-file", "-e", &format!("HEAD:assets/{hash}")])
        .output()?
        .status
        .success());
    p.switch("trial")?;
    let revision = p.commit(b"[]", "Try pins")?;
    p.pin_export("e1", &revision)?;
    p.switch("main")?;
    assert!(Command::new("git")
        .current_dir(&root)
        .args(["branch", "-D", "trial"])
        .output()?
        .status
        .success());
    assert_eq!(
        p.resolve(&format!("refs/layerwork/exports/{}", digest(b"e1")))?,
        revision
    );
    assert!(p.pin_export("e1", "main").is_err());
    Ok(())
}

#[test]
fn interrupted_checkpoint_recovers_on_both_sides_of_the_ref_update() -> Result<()> {
    let tmp = tempdir()?;
    let root = tmp.path().join("rack");
    let p = Project::create(&root, "Test", b"{}")?;
    let old = p.head()?;
    let scene = br#"{"count":5}"#;
    p.save_draft(scene)?;
    let new = p.snapshot(scene)?;
    let journal = root.join(".git/layerwork/pending.json");
    let intent = serde_json::to_vec(&serde_json::json!({
        "old":old,"new":new,"branch":"main","paths":["models/scene.json"]
    }))?;
    drop(p);
    std::fs::write(&journal, &intent)?;
    let p = Project::open(&root)?;
    assert_eq!(p.head()?, old);
    assert!(p.draft()?.is_some());
    assert!(!journal.exists());
    drop(p);
    std::fs::write(&journal, intent)?;
    let changed = std::process::Command::new("git")
        .current_dir(&root)
        .args(["update-ref", "refs/heads/main", &new, &old])
        .status()?;
    assert!(changed.success());
    let p = Project::open(&root)?;
    assert_eq!(p.head()?, new);
    assert!(p.draft()?.is_none());
    assert_eq!(
        std::fs::read(root.join("models/scene.json"))?,
        p.scene("HEAD")?
    );
    assert!(!journal.exists());
    Ok(())
}

#[test]
fn imported_draft_survives_checkout_of_another_branch_with_the_same_asset() -> Result<()> {
    let tmp = tempdir()?;
    let p = Project::create(tmp.path(), "Test", b"{}")?;
    p.fork("shared", "HEAD")?;
    let hash = p.put_asset(b"part")?;
    p.commit(b"{}", "Add part")?;
    p.switch("main")?;
    p.put_asset(b"part")?;
    p.save_draft(b"[3]")?;
    p.switch("shared")?;
    p.switch("main")?;
    p.commit(&p.draft()?.unwrap(), "Commit recovered part")?;
    assert_eq!(
        std::fs::read(tmp.path().join("assets").join(hash))?,
        b"part"
    );
    Ok(())
}

#[test]
fn undo_and_cross_branch_transfer_only_publish_referenced_sources() -> Result<()> {
    let tmp = tempdir()?;
    let p = Project::create(tmp.path(), "Transfers", br#"{"sources":{}}"#)?;
    let bytes = b"original sources".to_vec();
    let hash = digest(&bytes);
    let scene = serde_json::to_vec(&serde_json::json!({"sources":{"left":hash,"right":hash}}))?;
    p.fork("new-part", "HEAD")?;
    p.put_draft_with_assets(&scene, std::slice::from_ref(&bytes))?;
    let old = p.draft()?.unwrap();
    let missing = serde_json::to_vec(&serde_json::json!({"sources":{"bad":digest(b"missing")}}))?;
    assert!(p.put_draft_with_assets(&missing, &[]).is_err());
    assert!(p.commit(&missing, "Missing asset").is_err());
    assert_eq!(p.draft()?.unwrap(), old);
    p.save_draft(br#"{"sources":{}}"#)?;
    let snap = p.snapshot(&p.draft()?.unwrap())?;
    assert!(p.asset(&snap, &hash).is_err());
    p.save_draft(&scene)?;
    let rev = p.commit(&scene, "Redo")?;
    p.switch("main")?;
    assert!(p.asset("main", &hash).is_err());
    assert_eq!(p.asset(&rev, &hash)?, bytes);
    assert!(p.asset(&rev, "../../project.json").is_err());
    p.put_draft_with_assets(&scene, &[p.asset(&rev, &hash)?])?;
    let snap = p.snapshot(&scene)?;
    assert_eq!(p.asset(&snap, &hash)?, bytes);
    p.commit(br#"{"sources":{}}"#, "Omit withdrawn transfer")?;
    assert!(p.asset("main", &hash).is_err());
    assert_eq!(p.asset("new-part", &hash)?, bytes);
    Ok(())
}

#[test]
fn future_metadata_allows_inspection_without_writing_private_state() -> Result<()> {
    let tmp = tempdir()?;
    let root = tmp.path();
    let project = Project::create(root, "future", b"{}")?;
    let old = project.head()?;
    drop(project);
    let metadata = root.join("project.json");
    let mut value: serde_json::Value = serde_json::from_slice(&std::fs::read(&metadata)?)?;
    value["schema_version"] = 17.into();
    std::fs::write(&metadata, serde_json::to_vec(&value)?)?;
    let state = root.join(".git/layerwork");
    std::fs::remove_dir_all(&state)?;
    let p = Project::open(root)?;
    assert!(p.is_read_only());
    assert_eq!(p.scene("HEAD")?, b"{}");
    assert_eq!(p.history("main")?[0].0, old);
    assert!(p.discard_draft().is_err());
    assert!(p.save_draft(b"[]").is_err());
    assert!(p.put_asset(b"example").is_err());
    assert!(p.commit(b"[]", "Forbidden").is_err());
    assert!(p.snapshot(b"[]").is_err());
    assert!(p.pin_export("sample", "HEAD").is_err());
    assert!(p.fork("new", "HEAD").is_err());
    assert!(p.switch("main").is_err());
    assert!(p.tag("new", "HEAD").is_err());
    assert!(p
        .record_test("HEAD", "id", "failure", "note", None)
        .is_err());
    assert_eq!(p.head()?, old);
    assert!(!state.exists());
    Ok(())
}

#[test]
fn external_switch_to_an_equal_commit_cannot_move_a_draft() -> Result<()> {
    let tmp = tempdir()?;
    let p = Project::create(tmp.path(), "Switch", b"{}")?;
    p.fork("same-point", "HEAD")?;
    p.save_draft(b"[]")?;
    let status = std::process::Command::new("git")
        .current_dir(p.root())
        .args(["switch", "-q", "main"])
        .status()?;
    assert!(status.success());
    assert!(p.commit(b"[]", "Wrong branch").is_err());
    assert!(p.save_draft(b"{}").is_err());
    assert!(p.discard_draft().is_err());
    drop(p);
    let p = Project::open(tmp.path())?;
    assert!(p.draft()?.is_none());
    p.switch("same-point")?;
    assert_eq!(p.draft()?.unwrap(), b"[]");
    Ok(())
}

#[test]
fn checkpoint_refs_publish_together_without_switching_or_inheriting_a_draft() -> Result<()> {
    let tmp = tempdir()?;
    let p = Project::create(tmp.path(), "Review", b"{}")?;
    let original = p.head()?;
    let current = p.commit(b"[]", "Current")?;
    p.save_draft(b"[1,2,3]")?;
    let draft = p.draft()?;
    let lock = p.root().join(".git/refs/tags/checked.lock");
    std::fs::write(&lock, b"busy")?;
    assert!(p
        .create_refs(&original, Some("trial"), Some("checked"))
        .is_err());
    assert!(!p.branches()?.contains(&"trial".into()));
    assert!(p.tags()?.is_empty());
    std::fs::remove_file(lock)?;
    p.create_refs(&original, Some("trial"), Some("checked"))?;
    assert_eq!(p.resolve("trial")?, original);
    assert_eq!(p.resolve("checked")?, original);
    assert_eq!(p.head()?, current);
    assert_eq!(p.branch()?, "main");
    assert_eq!(p.draft()?, draft);

    p.fork("orphan", &current)?;
    p.save_draft(b"[4]")?;
    p.switch("main")?;
    assert!(std::process::Command::new("git")
        .current_dir(p.root())
        .args(["branch", "-D", "orphan"])
        .output()?
        .status
        .success());
    for (branch, tag) in [
        ("orphan", "fresh"),
        ("checked", "fresh"),
        ("fresh", "trial"),
        ("fresh", "fresh"),
        ("fresh", "HEAD"),
        ("fresh", "bad..name"),
        ("bad\nname", "fresh"),
    ] {
        assert!(p.create_refs(&original, Some(branch), Some(tag)).is_err());
    }
    assert_eq!(p.branches()?, ["main", "trial"]);
    assert_eq!(p.tags()?, ["checked"]);
    assert_eq!(p.draft()?, draft);
    Ok(())
}

#[test]
fn a_prefix_in_another_namespace_remains_a_legal_name() -> Result<()> {
    let tmp = tempdir()?;
    let p = Project::create(tmp.path(), "Review", b"{}")?;
    p.tag("fit/base", "HEAD")?;
    p.create_refs("HEAD", Some("fit"), Some("fit/baseline"))?;
    p.create_refs("HEAD", Some("variant/small"), Some("variant"))?;
    assert_eq!(p.branches()?, ["fit", "main", "variant/small"]);
    assert_eq!(p.tags()?, ["fit/base", "fit/baseline", "variant"]);
    Ok(())
}
