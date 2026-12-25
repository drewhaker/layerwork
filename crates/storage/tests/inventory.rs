use anyhow::Result;
use layerwork_storage::{FilamentStock, Library};
use rusqlite::Connection;
use std::fs;

const EXAMPLE: &str = "example-pla-v1";

#[test]
fn stock_is_shared_by_identity_and_never_changes_a_revision() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("library.sqlite3");
    let db = Library::open(&path)?;
    db.save_profile_revision("red-v1", "red", None, br#"{"temp":220}"#)?;
    let mut stock = db.stock("red")?;
    assert!(stock.is_available());
    stock.spool_label = "Shelf 2 · red #3".into();
    db.save_stock(&stock)?;
    db.save_profile_revision("red-v2", "red", Some("red-v1"), br#"{"temp":225}"#)?;
    assert!(db.stock("red-v2").is_err());
    assert_eq!(db.inventory()?, vec![stock.clone()]);
    db.set_profile_archived("red-v1", true)?;
    assert_eq!(db.stock("red")?, stock);
    let revisions = db.profile_records()?;
    stock.archived = true;
    db.save_stock(&stock)?;
    assert!(!db.stock("red")?.is_available());
    assert_eq!(db.profile_records()?, revisions);
    drop(db);
    let db = Library::open(&path)?;
    assert_eq!(db.stock("red")?, stock);
    stock.archived = false;
    db.save_stock(&stock)?;
    assert!(db.stock("red")?.is_available());
    assert_eq!(db.profile_records()?, revisions);
    Ok(())
}

#[test]
fn demo_requires_confirmation_and_a_label_change_preserves_the_choice() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Library::open(&dir.path().join("library.sqlite3"))?;
    db.save_profile(EXAMPLE, b"{}")?;
    let mut stock = db.stock(EXAMPLE)?;
    assert!(!stock.is_available());
    stock.available = true;
    db.save_stock(&stock)?;
    db.save_profile(EXAMPLE, b"{}")?;
    assert!(db.stock(EXAMPLE)?.is_available());
    stock.available = false;
    db.save_stock(&stock)?;
    let mut revised = db.stock(EXAMPLE)?;
    assert!(!revised.available);
    revised.spool_label = "Blue shelf".into();
    db.save_stock(&revised)?;
    assert!(!db.stock(EXAMPLE)?.is_available());
    assert_eq!(db.stock(EXAMPLE)?.spool_label, "Blue shelf");
    Ok(())
}

#[test]
fn rejects_bad_labels_and_unknown_identities_without_partial_changes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Library::open(&dir.path().join("library.sqlite3"))?;
    db.save_profile("matte", b"{}")?;
    let original = db.stock("matte")?;
    for label in ["too\nlong".into(), "hidden\0tail".into(), "ø".repeat(121)] {
        assert!(db
            .save_stock(&FilamentStock {
                spool_label: label,
                ..original.clone()
            })
            .is_err());
    }
    assert!(db
        .save_stock(&FilamentStock {
            filament_id: "unknown".into(),
            ..original.clone()
        })
        .is_err());
    assert_eq!(db.inventory()?, vec![original.clone()]);
    db.save_stock(&FilamentStock {
        spool_label: "ø".repeat(120),
        ..original
    })?;
    Ok(())
}

#[test]
fn upgrading_v4_saves_the_old_database_and_initializes_inventory_once() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("library.sqlite3");
    let old = Connection::open(&path)?;
    for migration in [
        include_str!("../migrations/001-library.sql"),
        include_str!("../migrations/002-projects.sql"),
        include_str!("../migrations/003-materials.sql"),
        include_str!("../migrations/004-export-publication.sql"),
    ] {
        old.execute_batch(migration)?;
    }
    for id in [EXAMPLE, "plain"] {
        old.execute("INSERT INTO filament(filament_id) VALUES(?)", [id])?;
        old.execute(
            "INSERT INTO profile_revision(revision_id,filament_id,profile) VALUES(?1,?1,x'7b7d')",
            [id],
        )?;
    }
    drop(old);
    let db = Library::open(&path)?;
    assert!(db.stock("plain")?.is_available());
    assert!(!db.stock(EXAMPLE)?.is_available());
    assert_eq!(db.profile_records()?.len(), 2);
    let mut stock = db.stock(EXAMPLE)?;
    stock.available = true;
    db.save_stock(&stock)?;
    drop(db);
    assert!(Library::open(&path)?.stock(EXAMPLE)?.is_available());
    let backups = fs::read_dir(dir.path())?
        .collect::<std::io::Result<Vec<_>>>()?
        .into_iter()
        .filter(|item| {
            item.file_name()
                .to_string_lossy()
                .starts_with("library-v4-")
        })
        .collect::<Vec<_>>();
    assert_eq!(backups.len(), 1);
    let backup = Connection::open(backups[0].path())?;
    assert!(backup.prepare("SELECT available FROM filament").is_err());
    assert_eq!(
        backup.query_row("PRAGMA user_version", [], |row| row.get::<_, i32>(0))?,
        4
    );
    assert_eq!(
        Connection::open(path)?.query_row("PRAGMA user_version", [], |row| row.get::<_, i32>(0))?,
        5
    );
    Ok(())
}
