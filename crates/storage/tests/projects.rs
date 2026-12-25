use anyhow::Result;
use layerwork_storage::{digest, Project};
use tempfile::tempdir;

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
