use anyhow::Result;
use layerwork_storage::{digest, restore, Library, Project};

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
