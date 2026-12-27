use anyhow::Result;
use layerwork_storage::{FilamentStock, Library, PrinterRevision};
use rusqlite::{params, Connection};
use std::fs;

const EXAMPLE: &str = "example-pla-v1";

#[test]
fn reviewed_stock_and_revision_are_atomic_and_replays_keep_later_stock() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Library::open(&dir.path().join("library.sqlite3"))?;
    let save = || db.save_profile_revision_with_stock("v1", "spool", None, b"{}", Some(false));
    save()?;
    let mut stock = db.stock("spool")?;
    assert!(!stock.is_available());
    assert!(db.managed_stock()?.contains("spool"));
    stock.spool_label = "Green".into();
    stock.available = true;
    db.save_stock(&stock)?;
    save()?;
    assert_eq!(db.stock("spool")?, stock);
    let revise =
        || db.save_profile_revision_with_stock("v2", "spool", Some("v1"), b"{}", Some(false));
    stock.archived = true;
    db.save_stock(&stock)?;
    assert!(revise().is_err());
    assert_eq!(db.profile_records()?.len(), 1);
    assert_eq!(db.stock("spool")?, stock);
    stock.archived = false;
    db.save_stock(&stock)?;
    revise()?;
    stock.available = false;
    assert_eq!(db.stock("spool")?, stock);
    assert_eq!(db.profile_records()?.len(), 2);
    Ok(())
}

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
    assert!(!db.managed_stock()?.contains(EXAMPLE));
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
    assert!(db.managed_stock()?.contains(EXAMPLE));
    revised.spool_label = "Blue shelf".into();
    db.save_stock(&revised)?;
    assert!(!db.stock(EXAMPLE)?.is_available());
    assert_eq!(db.stock(EXAMPLE)?.spool_label, "Blue shelf");
    Ok(())
}

#[test]
fn stock_history_tracks_legacy_assignments_in_either_write_order() -> Result<()> {
    for plan_first in [false, true] {
        let dir = tempfile::tempdir()?;
        let db = Library::open(&dir.path().join("library.sqlite3"))?;
        if !plan_first {
            db.save_profile(EXAMPLE, b"{}")?;
        }
        db.save_slot_plan("A1", b"{}")?;
        db.save_slot_plan("A1", br#"{"example-pla-v1":null}"#)?;
        if plan_first {
            db.save_profile(EXAMPLE, b"{}")?;
        }
        db.save_slot_plan("A1", b"{}")?;
        assert!(db.managed_stock()?.contains(EXAMPLE));
        assert!(!db.stock(EXAMPLE)?.is_available());
    }
    Ok(())
}

#[test]
fn v6_upgrade_retains_tray_and_external_occupants_after_unloading() -> Result<()> {
    for (mode, seat) in [
        ("untouched", None),
        ("invalid", None),
        ("label", None),
        ("archived", None),
        ("available", None),
        ("legacy", Some(2)),
        ("legacy", None),
        ("confirmed", Some(3)),
        ("confirmed", None),
    ] {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("library.sqlite3");
        let old = Connection::open(&path)?;
        for migration in [
            include_str!("../migrations/001-library.sql"),
            include_str!("../migrations/002-projects.sql"),
            include_str!("../migrations/003-materials.sql"),
            include_str!("../migrations/004-export-publication.sql"),
            include_str!("../migrations/005-inventory.sql"),
            include_str!("../migrations/006-printers.sql"),
        ] {
            old.execute_batch(migration)?;
        }
        old.execute("INSERT INTO filament(filament_id) VALUES(?)", [EXAMPLE])?;
        old.execute(
            "INSERT INTO profile_revision(revision_id,filament_id,profile) VALUES(?1,?1,x'7b7d')",
            [EXAMPLE],
        )?;
        let plan = serde_json::to_vec_pretty(&serde_json::json!({(EXAMPLE): seat}))?;
        match mode {
            "confirmed" => {
                let printer = PrinterRevision::nominal("A1")?;
                let date = "2026-12-23T00:00:00.000Z";
                old.execute(
                    "INSERT INTO printer_revision(printer_id,revision_id,profile,created_at)
                     VALUES('A1',?,?,?)",
                    params![printer.revision_id, serde_json::to_string(&printer)?, date],
                )?;
                old.execute(
                    "INSERT INTO slot_plan(printer_id,plan,confirmed_at,printer_revision_id)
                     VALUES('A1',?,?,?)",
                    params![plan, date, printer.revision_id],
                )?;
                old.execute(
                    "INSERT INTO slot_assignment(printer_id,printer_revision_id,slot,
                     profile_revision_id,color,confirmed_at) VALUES('A1',?,?,?,'#388B85',?)",
                    params![printer.revision_id, seat.unwrap_or(0), EXAMPLE, date],
                )?;
            }
            "legacy" | "invalid" => {
                let data = if mode == "invalid" {
                    b"opaque".to_vec()
                } else {
                    plan
                };
                old.execute(
                    "INSERT INTO slot_plan(printer_id,plan) VALUES('A1',?)",
                    [data],
                )?;
            }
            "label" => old.execute_batch("UPDATE filament SET spool_label='Shelf'")?,
            "archived" => old.execute_batch("UPDATE profile_revision SET archived=1")?,
            "available" => old.execute_batch("UPDATE filament SET available=1")?,
            _ => {}
        }
        drop(old);
        let db = Library::open(&path)?;
        let expected = !matches!(mode, "untouched" | "invalid");
        assert_eq!(
            db.managed_stock()?.contains(EXAMPLE),
            expected,
            "{mode} {seat:?}"
        );
        assert_eq!(db.stock(EXAMPLE)?.is_available(), mode == "available");
        if mode == "confirmed" {
            assert_eq!(db.slot_confirmation("A1")?.unwrap().slots[0].slot, seat);
        }
        if mode == "invalid" {
            assert_eq!(db.slot_plan("A1")?.unwrap(), b"opaque");
        }
        db.save_slot_plan("A1", b"{}")?;
        drop(db);
        assert_eq!(
            Library::open(&path)?.managed_stock()?.contains(EXAMPLE),
            expected
        );
        let snapshot = fs::read_dir(dir.path())?
            .filter_map(Result::ok)
            .find(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("library-v6-")
            })
            .expect("pre-upgrade backup");
        let backup = Connection::open(snapshot.path())?;
        assert!(backup.prepare("SELECT managed FROM filament").is_err());
    }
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
        9
    );
    Ok(())
}

#[test]
fn checkpoint_import_never_claims_stock_or_reparents_existing_materials() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Library::open(&dir.path().join("library.sqlite3"))?;
    db.save_profile_revision("red-v1", "red", None, br#"{"temp":220}"#)?;
    db.save_profile_revision("red-v2", "red", Some("red-v1"), br#"{"temp":225}"#)?;
    db.set_profile_archived("red-v1", true)?;
    let mut active = db.stock("red")?;
    active.spool_label = "Shelf 2".into();
    db.save_stock(&active)?;
    let before = db.profile_records()?;

    // The transferred revision ID collides with an existing *filament* ID.
    let snapshots = [
        ("red", br#"{"temp":200}"#.to_vec()),
        ("red-v2", br#"{ "temp": 225 }"#.to_vec()),
        ("red-v1", br#"{"temp":220}"#.to_vec()),
    ];
    db.import_profile_snapshots(&snapshots)?;
    let after = db.profile_records()?;
    assert_eq!(&after[1..], &before);
    assert_eq!(after[0].id, "red");
    let mut imported = db.stock(&after[0].filament_id)?;
    assert_ne!(imported.filament_id, "red");
    assert!(!imported.available);
    imported.available = true;
    imported.spool_label = "Bought later".into();
    db.save_stock(&imported)?;
    db.import_profile_snapshots(&snapshots)?;
    assert_eq!(db.stock("red")?, active);
    assert_eq!(db.stock(&imported.filament_id)?, imported);
    assert_eq!(db.profile_records()?, after);
    Ok(())
}

#[test]
fn conflicting_checkpoint_settings_roll_back_the_whole_import() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = Library::open(&dir.path().join("library.sqlite3"))?;
    db.save_profile("blue", br#"{"temp":220}"#)?;
    let profiles = db.profile_records()?;
    let stock = db.inventory()?;
    for conflict in [
        ("blue", br#"{"temp":222}"#.to_vec()),
        ("blue", b"invalid".to_vec()),
        ("", b"{}".to_vec()),
    ] {
        assert!(db
            .import_profile_snapshots(&[("new", b"{}".to_vec()), conflict])
            .is_err());
        assert_eq!(db.profile_records()?, profiles);
        assert_eq!(db.inventory()?, stock);
    }
    Ok(())
}
