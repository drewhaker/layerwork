use anyhow::Result;
use layerwork_storage::{restore, FilamentStock, Library, Project};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{fs, path::Path};

const DEMO: &str = "example-pla-v1";

fn seed(root: &Path) -> Result<Library> {
    let db = Library::open(&root.join("library.sqlite3"))?;
    db.save_profile(DEMO, b"{}")?;
    db.save_profile_revision("green-v1", "green", None, b"{}")?;
    db.save_profile_revision("green-v2", "green", Some("green-v1"), br#"{"bed":60}"#)?;
    db.save_profile("blue", b"{}")?;
    db.set_profile_archived("green-v1", true)?;
    db.save_stock(&FilamentStock {
        available: true,
        spool_label: "Shelf 2 • Lagoon".into(),
        ..db.stock(DEMO)?
    })?;
    db.save_stock(&FilamentStock {
        archived: true,
        spool_label: "Green + glitter 🌱".into(),
        ..db.stock("green")?
    })?;
    db.save_stock(&FilamentStock {
        available: false,
        ..db.stock("blue")?
    })?;
    Ok(db)
}

fn archive(root: &Path, db: &Library) -> Result<Value> {
    let p = Project::create(&root.join("project"), "Inventory test", b"{}")?;
    db.backup(&p, &root.join("backup"))?;
    Ok(serde_json::from_slice(&fs::read(
        root.join("backup/backup.json"),
    )?)?)
}

fn restore_manifest(root: &Path, manifest: &Value, dirname: &str) -> Result<Library> {
    fs::write(
        root.join("backup/backup.json"),
        serde_json::to_vec(manifest)?,
    )?;
    restore(&root.join("backup"), &root.join(dirname))?;
    Library::open(
        &root
            .join(dirname)
            .join("data-home/layerwork/library.sqlite3"),
    )
}

#[test]
fn restores_exact_inventory_and_excludes_unrelated_credential_storage() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let db = seed(root)?;
    // A synthetic sentinel in an unrelated table and a file beside the library.
    // Portable backups must select known fields, never copy arbitrary data.
    let secret = "fake-private-credential-test-marker";
    let external = Connection::open(root.join("library.sqlite3"))?;
    external.execute_batch("CREATE TABLE private_credential(token TEXT)")?;
    external.execute("INSERT INTO private_credential VALUES(?)", [secret])?;
    fs::write(root.join("session.token"), secret)?;
    drop(external);
    let manifest = archive(root, &db)?;
    assert_eq!(manifest["version"], 4);
    assert_eq!(
        manifest["materials"]["inventory"].as_array().unwrap().len(),
        3
    );
    assert!(!manifest.to_string().contains(secret));
    let mut names = fs::read_dir(root.join("backup"))?
        .map(|item| item.map(|i| i.file_name().to_string_lossy().to_string()))
        .collect::<std::io::Result<Vec<_>>>()?;
    names.sort();
    assert_eq!(names, ["backup.json", "objects", "project.bundle"]);
    assert_eq!(fs::read_dir(root.join("backup/objects"))?.count(), 0);
    let copy = restore_manifest(root, &manifest, "restored")?;
    assert_eq!(copy.inventory()?, db.inventory()?);
    assert_eq!(copy.managed_stock()?, db.managed_stock()?);
    assert_eq!(copy.profile_records()?, db.profile_records()?);
    assert!(!copy.stock("green")?.is_available());
    assert!(!copy.stock("blue")?.is_available());
    assert!(copy.stock(DEMO)?.is_available());
    let raw = Connection::open(root.join("restored/data-home/layerwork/library.sqlite3"))?;
    assert!(raw.prepare("SELECT token FROM private_credential").is_err());
    Ok(())
}

#[test]
fn legacy_backups_initialize_stock_without_losing_revision_history() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let db = seed(root)?;
    let mut manifest = archive(root, &db)?;
    manifest["materials"]
        .as_object_mut()
        .unwrap()
        .remove("managed_stock");
    let old = restore_manifest(root, &manifest, "v4-before-stock-history")?;
    assert!(old.managed_stock()?.contains(DEMO));
    manifest.as_object_mut().unwrap().remove("printers");
    manifest["version"] = 3.into();
    let copy = restore_manifest(root, &manifest, "v3")?;
    assert_eq!(copy.inventory()?, db.inventory()?);
    assert_eq!(
        copy.printer_revisions()?.len(),
        layerwork_domain::Printer::ALL.len()
    );
    manifest["version"] = 2.into();
    manifest["materials"]
        .as_object_mut()
        .unwrap()
        .remove("inventory");
    let copy = restore_manifest(root, &manifest, "v2")?;
    assert_eq!(copy.profile_records()?, db.profile_records()?);
    assert_eq!(copy.inventory()?.len(), 3);
    assert!(!copy.stock(DEMO)?.is_available());
    assert!(copy.stock("green")?.is_available());
    assert!(copy.stock("blue")?.is_available());
    assert!(copy.stock("blue")?.spool_label.is_empty());
    manifest["version"] = 1.into();
    manifest.as_object_mut().unwrap().remove("materials");
    manifest["profiles"] = json!([[DEMO, b"{}", "2026-12-24"], ["blue", b"{}", "2026-12-24"]]);
    let legacy = restore_manifest(root, &manifest, "v1")?;
    assert!(!legacy.stock(DEMO)?.is_available());
    assert!(legacy.stock("blue")?.is_available());
    Ok(())
}

#[test]
fn backup_distinguishes_unused_stock_from_stock_marked_unavailable() -> Result<()> {
    for touched in [false, true] {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let db = Library::open(&root.join("library.sqlite3"))?;
        db.save_profile(DEMO, b"{}")?;
        if touched {
            let mut stock = db.stock(DEMO)?;
            stock.available = true;
            db.save_stock(&stock)?;
            stock.available = false;
            db.save_stock(&stock)?;
        }
        let mut manifest = archive(root, &db)?;
        let copy = restore_manifest(root, &manifest, "restored")?;
        assert!(!copy.stock(DEMO)?.is_available());
        assert_eq!(copy.managed_stock()?.contains(DEMO), touched);
        manifest["materials"]["managed_stock"] = json!(["missing-identity"]);
        assert!(restore_manifest(root, &manifest, "invalid").is_err());
        assert!(!root.join("invalid").exists());
    }
    Ok(())
}

#[test]
fn invalid_inventories_fail_without_publishing_partial_restores() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let db = seed(root)?;
    let manifest = archive(root, &db)?;
    let original = &manifest["materials"]["inventory"];
    let mut duplicate = original.clone();
    duplicate[0] = duplicate[1].clone();
    let mut unknown = original.clone();
    unknown[0]["filament_id"] = "absent".into();
    let mut label = original.clone();
    label[0]["spool_label"] = "invalid\0text".into();
    let mut missing = original.clone();
    missing[0].as_object_mut().unwrap().remove("available");
    let mut extra = original.clone();
    extra[0]["unexpected"] = true.into();
    for inventory in [
        Value::Null,
        json!([]),
        duplicate,
        unknown,
        label,
        missing,
        extra,
    ] {
        let mut invalid = manifest.clone();
        invalid["materials"]["inventory"] = inventory;
        assert!(restore_manifest(root, &invalid, "invalid").is_err());
        assert!(!root.join("invalid").exists());
    }
    Ok(())
}
