use super::*;
use preferences::Defaults;
#[cfg(unix)]
use std::os::unix::fs::symlink;

#[test]
fn recovered_titles_keep_the_date_without_repeating_the_folder_spelling() {
    let date = "2026-12-25";
    let source = "Tray - base · 2026-12-25 2 recovered 3";
    assert_eq!(
        recovery_title("Tray / base", source),
        "Tray / base · 2026-12-25 2 recovered 3"
    );
    assert_eq!(
        recovery_title("Kitchen", source),
        "Kitchen · 2026-12-25 2 recovered 3"
    );
    let title = "茶🫖".repeat(95);
    let archive = backup_title(&title, date);
    let folder = format!("{archive} 100000 recovered");
    assert!(folder.len() <= 220);
    assert_eq!(
        recovery_title(&title, &folder),
        format!("{title} · {date} 100000 recovered")
    );
    assert_eq!(recovery_title("Tray", "Tray recovered"), "Tray recovered");
}

fn relocate(old: &Defaults, root: &Path, config: &Path) -> Result<Defaults> {
    let mut next = old.clone();
    next.directory = root.display().to_string();
    next.save_to(old, config)?;
    Ok(serde_json::from_slice(&fs::read(config)?)?)
}

#[test]
fn discovery_retains_old_projects_and_each_isolated_recovery() -> Result<()> {
    let temp = crate::desktop::temporary_root()?;
    let data = temp.path().join("data");
    let config = temp.path().join("config/settings.json");
    let old = temp.path().join("old");
    let new = temp.path().join("new");
    let defaults = Defaults {
        directory: old.display().to_string(),
        ..Default::default()
    };
    let original = managed::create(&old, "Tray", Printer::A1Mini, false, &data)?;
    let original_id = original.project.id().to_owned();
    let original_path = original.project.root().to_owned();
    let backup = managed::target(&data.join("backups"), "Tray backup", None)?;
    original.lib.backup(&original.project, &backup.path)?;
    let external = old.join("Discovered");
    drop(layerwork_storage::Project::create(
        &external,
        "Discovered",
        &original.design.bytes()?,
    )?);
    let recovered = managed::target(&old, "Tray recovered", None)?.path;
    layerwork_storage::restore(&backup.path, &recovered)?;
    assert!(managed::check_location(&recovered).is_err());
    assert!(managed::check_location(&backup.path.join("other")).is_err());
    assert!(!backup.path.join("other").exists());
    let mut copy = open_recovery(&recovered, &data)?;
    assert!(!managed::is_recovery(&original));
    assert!(managed::is_recovery(&copy));
    let title = Projects::default().header_name(&View::read(&copy)?);
    assert_eq!(title, "Recovered · Tray");
    assert_eq!(copy.project.id(), original_id);
    assert_eq!(copy.data, recovered.join("data-home/layerwork"));
    let f = Filament {
        id: "recovered-only".into(),
        ..Filament::default()
    };
    copy.lib.save_profile(&f.id, &serde_json::to_vec(&f)?)?;
    assert!(original.lib.profile(&f.id).is_err());
    // A legacy archive may contain its own profiles. Opening it must not
    // switch shelves, silently import stock, or revert the active inventory.
    assert!(View::read(&copy)?.stock.profile(&f.id).is_none());
    let shared = copy.save_profile(Filament {
        name: "Live spool".into(),
        ..Filament::default()
    })?;
    assert!(copy.lib.profile(&shared).is_err());
    assert!(View::read(&original)?.stock.profile(&shared).is_some());
    let settings = relocate(&defaults, &new, &config)?;
    assert_eq!(settings.previous_locations, vec![old.clone()]);
    // A legacy setting might point at the bundle itself. Renaming the
    // display name must never split the project from its adjacent library.
    managed::rename(&mut copy, &recovered, "Repaired tray")?;
    assert_eq!(copy.project.root(), recovered.join("project"));
    let independent = managed::duplicate(&copy.project, &new, "Working copy", "HEAD", &data)?;
    assert_ne!(independent.project.id(), original_id);
    assert_eq!(independent.data, data);
    assert_eq!(independent.project.root(), new.join("Working copy"));
    let second = managed::target(&new, "Tray recovered", None)?.path;
    layerwork_storage::restore(&backup.path, &second)?;
    drop((copy, original, independent));
    let list = recent_in("", &data, Ok(settings.clone()))?.recent.unwrap();
    assert_eq!(list.restored.len(), 2);
    assert_eq!(list.restored[0].folder, second);
    assert_eq!(list.restored[1].folder, recovered);
    assert!(list.restored[1].name.starts_with("Repaired tray"));
    assert_eq!(list.backups, [backup.path]);
    assert_eq!(list.rows.len(), 3);
    assert!(list.rows.iter().any(|r| r.root == external));
    assert!(list.rows.iter().any(|r| r.root == original_path));
    let reopened = open_recovery(&recovered, &data)?;
    assert_eq!(reopened.project.name(), "Repaired tray");
    assert!(reopened.lib.profile(&f.id).is_ok());
    assert!(View::read(&reopened)?.stock.profile(&shared).is_some());
    assert!(open_recovery(&second, &data)?.lib.profile(&f.id).is_err());
    let main = Bench::open(&original_path, &data)?;
    assert_eq!(main.project.name(), "Tray");
    assert!(main.lib.profile(&f.id).is_err());
    assert_eq!(main.lib.recent_projects()?.len(), 2);
    assert!(main
        .lib
        .recent_projects()?
        .iter()
        .all(|r| r.id != original_id || r.root == original_path));
    let reverted = relocate(&settings, &old, &config)?;
    assert_eq!(reverted.previous_locations, std::slice::from_ref(&new));
    let again = relocate(&reverted, &new, &config)?;
    assert_eq!(again.previous_locations, [old]);
    assert_eq!(
        recent_in("", &data, Ok(again))?
            .recent
            .unwrap()
            .restored
            .len(),
        2
    );
    Ok(())
}

#[test]
fn saving_from_an_older_window_preserves_new_locations_and_recovered_copies() -> Result<()> {
    let temp = crate::desktop::temporary_root()?;
    let data = temp.path().join("data");
    let config = temp.path().join("config/settings.json");
    let old = temp.path().join("Old");
    let new = temp.path().join("New");
    let last = temp.path().join("Last");
    let original = managed::create(&old, "Tray", Printer::A1, false, &data)?;
    let backup = temp.path().join("Backup");
    original.lib.backup(&original.project, &backup)?;
    drop(original);

    let initial = Defaults {
        directory: old.display().to_string(),
        ..Default::default()
    };
    relocate(&initial, &new, &config)?;
    let recovered = new.join("Recovered");
    layerwork_storage::restore(&backup, &recovered)?;

    // A second window still shows the old location while changing its printer.
    let mut edit = initial.clone();
    edit.printer = Printer::A1Mini;
    edit.save_to(&initial, &config)?;
    assert_eq!(edit.directory()?, new);
    assert_eq!(edit.previous_locations, std::slice::from_ref(&old));

    // A third window explicitly picks a different location.
    let saved = relocate(&initial, &last, &config)?;
    assert_eq!(saved.printer, Printer::A1Mini);
    assert_eq!(saved.directory()?, last);
    assert_eq!(saved.previous_locations, [old, new]);
    let listing = recent_in("", &data, Ok(saved))?.recent.unwrap();
    assert_eq!(listing.restored.len(), 1);
    assert_eq!(listing.restored[0].folder, recovered);
    Ok(())
}

#[cfg(unix)]
#[test]
fn incomplete_and_symlinked_recoveries_cannot_take_over_the_main_library() -> Result<()> {
    let temp = crate::desktop::temporary_root()?;
    let data = temp.path().join("data");
    let root = temp.path().join("Projects");
    let original = managed::create(&root, "Tray", Printer::A1, false, &data)?;
    let backup = temp.path().join("Backup");
    original.lib.backup(&original.project, &backup)?;
    let recovered = root.join("Recovered");
    layerwork_storage::restore(&backup, &recovered)?;
    let alias = temp.path().join("Alias");
    symlink(&root, &alias)?;
    symlink(&recovered, root.join("Link"))?;
    let mut defaults = Defaults {
        directory: alias.display().to_string(),
        previous_locations: vec![root.clone()],
        ..Default::default()
    };
    let listing = recent_in("", &data, Ok(defaults.clone()))?.recent.unwrap();
    assert_eq!(listing.restored.len(), 1);
    assert_eq!(listing.restored[0].folder, recovered);
    // A bad new default should not make the previous location disappear.
    let blocked = temp.path().join("unavailable");
    fs::write(&blocked, "occupied")?;
    defaults.directory = blocked.display().to_string();
    let listing = recent_in("", &data, Ok(defaults.clone()))?;
    assert!(listing.text.contains("Settings"));
    assert_eq!(listing.recent.unwrap().restored[0].folder, recovered);
    let local = recovered.join("data-home");
    fs::rename(&local, temp.path().join("missing"))?;
    assert!(open_recovery(&recovered, &data).is_err());
    assert!(!local.exists());
    symlink(temp.path().join("missing"), &local)?;
    assert!(open_recovery(&recovered, &data).is_err());
    assert!(recent_in("", &data, Ok(defaults))?
        .recent
        .unwrap()
        .restored
        .is_empty());
    // Even a real database must belong to this recovery.
    fs::remove_file(&local)?;
    let other_data = local.join("layerwork");
    let other = Bench::create(&temp.path().join("Other"), false, &other_data)?;
    assert!(open_recovery(&recovered, &data).is_err());
    assert_eq!(other.lib.recent_projects()?.len(), 1);
    let indexed = original.lib.recent_projects()?;
    assert_eq!(indexed.len(), 1);
    assert_eq!(indexed[0].root, original.project.root());
    Ok(())
}

#[test]
fn duplicate_titles_are_distinct_and_stable_across_recent_project_order() {
    let paths = [
        "/a/Projects/Tray",
        "/c/Library/Tray",
        "/b/Projects/Tray",
        "/b/Projects/Tray · Projects",
    ];
    let mut entries = paths.map(|p| (Path::new(p), label(Path::new(p))));
    distinguish(entries.iter_mut().map(|(path, title)| (*path, title)));
    let names = entries.clone().map(|(_, title)| title);
    assert_eq!(
        names,
        [
            "Tray · Projects 2",
            "Tray · Library",
            "Tray · Projects 3",
            "Tray · Projects"
        ]
    );
    let mut reversed = paths.map(|p| (Path::new(p), label(Path::new(p))));
    reversed.reverse();
    distinguish(reversed.iter_mut().map(|(path, title)| (*path, title)));
    reversed.reverse();
    assert_eq!(entries, reversed);
}

#[test]
fn a_moved_project_keeps_its_identity_and_archive_across_locations() -> Result<()> {
    let t = crate::desktop::temporary_root()?;
    let data = t.path().join("data");
    let old = t.path().join("Archive");
    let new = t.path().join("Current");
    fs::create_dir(&old)?;
    let original = managed::create(&new, "Tray", Printer::A1, false, &data)?;
    let row = original.lib.recent_projects()?.remove(0);
    original.lib.set_listed_archived(&row, true)?;
    drop(original);
    let moved = old.join("Original");
    fs::rename(&row.root, &moved)?;
    let replacement = managed::create(&new, "Tray", Printer::A1Mini, false, &data)?;
    assert!(!row.matches_location());
    let defaults = Defaults {
        directory: new.display().to_string(),
        previous_locations: vec![old.clone()],
        ..Default::default()
    };
    let list = recent_in("", &data, Ok(defaults.clone()))?.recent.unwrap();
    assert_eq!(list.rows.len(), 2);
    assert_eq!(list.rows[0].id, replacement.project.id());
    assert!(!list.rows[0].archived);
    assert_eq!(list.rows[1].id, row.id);
    assert_eq!(list.rows[1].root, moved);
    assert!(list.rows[1].archived);
    assert!(list.rows.iter().all(ProjectRecord::matches_location));
    // Reconnection must restore the same original local index entry.
    let offline = t.path().join("Disconnected");
    fs::rename(&old, &offline)?;
    let list = recent_in("", &data, Ok(defaults.clone()))?.recent.unwrap();
    assert_eq!(list.rows.len(), 1);
    assert_eq!(list.rows[0].id, replacement.project.id());
    fs::rename(&offline, &old)?;
    let list = recent_in("", &data, Ok(defaults))?.recent.unwrap();
    assert_eq!(list.rows[1].id, row.id);
    assert!(list.rows[1].archived);
    Ok(())
}
