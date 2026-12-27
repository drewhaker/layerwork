//! Exercise the same frame and worker used by the native window. Run in a
//! subprocess so the real XDG and HOME paths are never read or written, even
//! when Cargo is testing other modules at the same time.
use super::*;
use egui::{vec2, Event, Key, Modifiers, Pos2, Rect};
use std::{
    env,
    process::Command,
    time::{Duration, Instant},
};

mod branch_chat;
mod branch_destinations;
mod filament_chat;
mod holder;
mod providers;
mod tutorial;

struct Desktop {
    app: App,
    size: egui::Vec2,
    ctx: egui::Context,
    time: f64,
    targets: BTreeMap<String, Pos2>,
}

fn key(key: Key, modifiers: Modifiers) -> [Event; 2] {
    [true, false].map(|pressed| Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    })
}

impl Desktop {
    fn new() -> Self {
        let ctx = egui::Context::default();
        let mut app = App::new(&ctx, None);
        // Changing HOME alone cannot isolate a desktop account, especially
        // macOS Keychain. Real-service tests start their own private bus.
        app.assistant.use_offline_fixture();
        let mut d = Self {
            app,
            size: vec2(1586., 992.),
            ctx,
            time: 0.,
            targets: Default::default(),
        };
        d.draw(vec![]);
        d
    }

    fn draw(&mut self, events: Vec<Event>) {
        self.try_draw(events).unwrap();
    }

    fn try_draw(&mut self, events: Vec<Event>) -> Result<()> {
        let bounds = Rect::from_min_size(Pos2::ZERO, self.size);
        let mut events = events;
        // Repaint after a click or worker reply so hit targets match the
        // resulting page. No wall clock delays for menus or animations.
        for _ in 0..3 {
            self.time += 0.3;
            let input = egui::RawInput {
                screen_rect: Some(bounds),
                time: Some(self.time),
                events: std::mem::take(&mut events),
                ..Default::default()
            };
            let result = self.ctx.run(input, |ctx| self.app.frame(ctx));
            // A checkpoint copy can spawn a series of git processes. Give
            // each job its own budget on shared Windows runners and report
            // which operation stalled without delaying successful jobs.
            let timeout = if cfg!(windows) { 120 } else { 30 };
            let deadline = Instant::now() + Duration::from_secs(timeout);
            while self.app.busy {
                assert!(
                    Instant::now() < deadline,
                    "Worker timed out after {timeout}s during {}",
                    self.app.status
                );
                self.app.collect(&self.ctx);
                if self.app.busy {
                    thread::sleep(Duration::from_millis(5));
                }
            }
            anyhow::ensure!(!self.app.error, "{}", self.app.status);
            self.targets.clear();
            for drawing in result.shapes {
                if let egui::Shape::Text(t) = drawing.shape {
                    let center = t.pos + t.galley.size() * 0.5;
                    if drawing.clip_rect.contains(center) && bounds.contains(center) {
                        // The editable field is painted after the same title
                        // in the app header, and popup entries come last.
                        self.targets.insert(t.galley.text().into(), center);
                    }
                }
            }
        }
        Ok(())
    }

    fn click(&mut self, label: &str) {
        let pos = *self
            .targets
            .get(label)
            .or_else(|| {
                self.targets
                    .iter()
                    .find_map(|(s, p)| s.ends_with(label).then_some(p))
            })
            .unwrap_or_else(|| panic!("No visible {label} among {:?}", self.targets.keys()));
        self.click_at(pos);
    }

    fn click_at(&mut self, pos: Pos2) {
        self.try_click_at(pos).unwrap();
    }

    fn try_click_at(&mut self, pos: Pos2) -> Result<()> {
        let mut events = vec![Event::PointerMoved(pos)];
        events.extend([true, false].map(|pressed| Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Modifiers::NONE,
        }));
        self.try_draw(events)
    }

    fn replace(&mut self, label: &str, value: &str) {
        self.click(label);
        let mut events = key(Key::A, Modifiers::COMMAND | Modifiers::CTRL).to_vec();
        events.push(Event::Text(value.into()));
        self.draw(events);
    }

    // The old desktop sample still exercises multi-plate history, export and
    // material compatibility. Load it like any previously saved project.
    fn open_legacy_project(&mut self) -> Result<()> {
        let mut legacy = projects::managed::create(
            &self.app.defaults.directory()?,
            "Spice rack",
            Printer::A1,
            true,
            &data_dir()?,
        )?;
        legacy.finish_spice_sample()?;
        drop(legacy);
        self.app
            .submit("Refresh project list", Box::new(|_| projects::recent("")));
        self.draw(vec![]);
        self.click("Spice rack");
        Ok(())
    }

    fn add_spool(&mut self, name: &str, color: &str) {
        self.click("Add new");
        self.click("Enter manually");
        self.click("Enter details");
        self.replace("Profile name", name);
        assert!(self.targets.contains_key(name));
        self.replace("#388B85", color);
        self.click("Review filament");
        assert!(!self.targets.contains_key("In stock"));
        self.click("Save filament");
    }

    fn alt(&mut self, which: Key) {
        self.draw(key(which, Modifiers::ALT).to_vec());
    }
    fn view(&self) -> &View {
        self.app.view.as_deref().expect("Open project")
    }
}

fn isolated(name: &str, run: fn(PathBuf) -> Result<()>) -> Result<()> {
    const CHILD: &str = "LAYERWORK_WORKSPACE_TEST_HOME";
    let Some(home) = env::var_os(CHILD) else {
        let temp = crate::desktop::temporary_root()?;
        let root = temp.path();
        let mut command = Command::new(env::current_exe()?);
        command.env_clear();
        #[cfg(windows)]
        for key in ["SystemRoot", "WINDIR", "ComSpec", "PATHEXT"] {
            if let Some(value) = env::var_os(key) {
                command.env(key, value);
            }
        }
        let output = command
            .args([
                "--exact",
                &format!("desktop::workflow::{name}"),
                "--nocapture",
            ])
            .env("PATH", env::var_os("PATH").unwrap_or_default())
            .env("HOME", root)
            .env("USERPROFILE", root)
            .env("APPDATA", root.join("appdata"))
            .env("LOCALAPPDATA", root.join("local"))
            .env("TMP", root)
            .env("TEMP", root)
            .env("XDG_CONFIG_HOME", root.join("config"))
            .env("XDG_DATA_HOME", root.join("data"))
            .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/dev/null")
            .env(CHILD, root)
            .current_dir(root)
            .output()?;
        let log = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && log.contains("1 passed"),
            "{log}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        return Ok(());
    };
    let home = PathBuf::from(home);
    assert_eq!(home, env::current_dir()?.canonicalize()?);
    assert!(home.read_dir()?.next().is_none());
    run(home)
}

#[test]
fn assistant_navigation_keeps_the_full_action_names() -> Result<()> {
    isolated("assistant_navigation_keeps_the_full_action_names", |_| {
        let mut d = Desktop::new();
        d.replace("Drawer organizer", "Sidebar test");
        d.click("Create project");
        d.alt(Key::Num3);
        for size in [vec2(1586., 992.), vec2(1280., 720.)] {
            d.size = size;
            d.draw(vec![]);
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                time: Some(d.time + 0.1),
                ..Default::default()
            };
            let frame = d.ctx.run(input, |ctx| d.app.frame(ctx));
            for label in ["Models", "Filaments", "Create new", "Help", "Settings"] {
                assert!(
                    frame.shapes.iter().any(|s| matches!(&s.shape,
                        egui::Shape::Text(t) if t.pos.x < 150. && t.galley.text() == label && !t.galley.elided)),
                    "{label} at {size:?}"
                );
            }
        }
        Ok(())
    })
}

#[test]
fn local_debug_logs() -> Result<()> {
    isolated("local_debug_logs", |home| {
        let path = home.join("data/layerwork/debug-logs");
        let mut d = Desktop::new();
        d.click("Settings");
        d.click("Diagnostics");
        d.click("Debug logs");
        assert!(d.targets.contains_key("Start logging"));
        assert!(!path.exists());
        d.click("Start logging");
        assert!(d.app.log.is_enabled());
        d.click("Done");
        d.click("Save changes");
        let records = d.app.log.read()?;
        assert!(records.contains("Preferences saved"));
        assert!(!records.contains("Documents"));
        assert!(!records.contains(&home.display().to_string()));
        d.click("Create new");
        d.click("Create project");
        let invalid = d.app.log.read()?;
        assert!(invalid.contains("Enter a project name."));
        assert!(invalid.contains("\"status\":\"failed\""));
        drop(d);

        let mut d = Desktop::new();
        assert!(d.app.log.is_enabled());
        d.click("Settings");
        d.click("Diagnostics");
        d.click("Debug logs");
        d.click("Stop logging");
        let retained = d.app.log.read()?;
        assert!(retained.contains("Preferences saved"));
        d.click("Done");
        d.click("Save changes");
        assert_eq!(d.app.log.read()?, retained);
        d.click("Debug logs");
        d.click("Clear logs");
        d.click("Keep logs");
        assert_eq!(d.app.log.read()?, retained);
        d.click("Clear logs");
        d.click("Delete logs");
        assert_eq!(d.app.log.read()?, "");
        assert!(!path.join("debug.log").exists());
        // A crash can leave text on disk without one complete displayable
        // event. The user can still erase it without first opting in.
        std::fs::write(path.join("enabled"), b"")?;
        std::fs::write(path.join("debug.log"), b"{\"text\":\"interrupted")?;
        d.click("Refresh");
        assert!(d.app.log.read()?.is_empty());
        assert!(d.app.log.has_logs());
        d.click("Clear logs");
        d.click("Delete logs");
        assert!(!d.app.log.has_logs());
        assert!(!path.join("enabled").exists());
        d.click("Done");
        assert!(!Desktop::new().app.log.is_enabled());
        Ok(())
    })
}

#[test]
fn projects_start_empty_and_keep_user_titles() -> Result<()> {
    isolated("projects_start_empty_and_keep_user_titles", |_home| {
        let mut d = Desktop::new();
        assert!(d.targets.contains_key("Create new project"));
        assert!(!d.targets.keys().any(|label| label.contains("Spice rack")));
        d.click("Open project");
        assert!(d.targets.contains_key("Create new project"));
        assert!(!d.targets.keys().any(|label| label.contains("Spice rack")));
        d.click("Open & manage projects");
        assert!(d.app.projects.recent.is_empty());
        assert!(d.targets.contains_key("Your projects will appear here."));
        assert!(!d.targets.contains_key("Search projects…"));
        assert!(!d.targets.contains_key("Show archived"));
        assert!(!d.targets.keys().any(|label| label.contains("Spice rack")));

        // A title used by an older example is still a valid project name.
        d.click("Create new");
        d.replace("Drawer organizer", "Spice rack");
        d.click("Create project");
        assert!(d.view().objects.is_empty());
        let id = d.view().project_id.clone();
        drop(d);
        let mut d = Desktop::new();
        assert_eq!(d.app.projects.recent.len(), 1);
        assert!(!d
            .targets
            .keys()
            .any(|label| label.contains("Spice rack sample")));
        d.click("Spice rack");
        assert_eq!(d.view().project_id, id);
        assert!(d.view().objects.is_empty());
        Ok(())
    })
}

#[test]
fn project_filters_follow_available_projects() -> Result<()> {
    isolated("project_filters_follow_available_projects", |_home| {
        let mut d = Desktop::new();
        d.replace("Drawer organizer", "Phone stand");
        d.click("Create project");
        let id = d.view().project_id.clone();
        drop(d);
        let mut d = Desktop::new();
        assert!(d.targets.contains_key("Search projects…"));
        assert!(!d.targets.contains_key("Show archived"));
        d.click("Archive");
        assert!(!d.targets.contains_key("Phone stand"));
        assert!(d.targets.contains_key("All projects are archived."));
        d.click("Show archived");
        d.click("Unarchive");
        assert!(!d.targets.contains_key("Show archived"));
        d.click("Archive");
        assert!(d.targets.contains_key("All projects are archived."));
        d.click("Show archived");
        d.click("Phone stand");
        assert_eq!(d.view().project_id, id);
        Ok(())
    })
}

#[test]
fn first_run_offers_checkpoint_copies_once_a_project_exists() -> Result<()> {
    isolated(
        "first_run_offers_checkpoint_copies_once_a_project_exists",
        |_home| {
            let mut d = Desktop::new();
            assert!(d.targets.contains_key("Projects"));
            assert!(!d.targets.contains_key("Models"));
            d.click("From a checkpoint");
            assert!(!d.targets.contains_key("Choose a project"));
            d.replace("Drawer organizer", "Stand");
            d.click("Create project");
            assert!(d.targets.contains_key("Models"));
            let original = d.view().project_id.clone();
            drop(d);

            let mut d = Desktop::new();
            d.click("Create new");
            d.click("From a checkpoint");
            d.click("Choose a project");
            d.click("Stand");
            assert!(d.targets.contains_key("Latest checkpoint"));
            d.replace("Drawer organizer", "Stand alternative");
            d.click("Create project");
            assert_ne!(d.view().project_id, original);
            assert_eq!(d.view().name, "Stand alternative");
            assert_eq!(d.app.projects.recent.len(), 2);
            Ok(())
        },
    )
}

#[test]
fn logging_during_preview() -> Result<()> {
    isolated("logging_during_preview", |_home| {
        let mut d = Desktop::new();
        d.alt(Key::Num6);
        d.open_legacy_project()?;
        let open_log = || key(Key::L, Modifiers::COMMAND | Modifiers::SHIFT).to_vec();
        d.click("Inlay · Honey");
        d.click("Shoulder ring");
        assert!(d.app.preview.is_some());
        d.draw(open_log());
        d.click("Start logging");
        d.click("Done");
        d.click("Discard");
        assert!(!d.view().dirty);
        assert!(d.app.log.read()?.contains("No changes applied"));

        d.click("Inlay · Honey");
        d.click("Shoulder ring");
        assert!(d.app.preview.is_some());
        d.draw(open_log());
        d.click("Clear logs");
        d.click("Delete logs");
        d.click("Done");
        assert!(d.app.log.read()?.is_empty());
        d.click("Apply preview");
        assert!(d.view().dirty);
        let log = d.app.log.read()?;
        assert!(log.contains("Apply preview"));
        assert!(log.contains("succeeded"));
        assert!(!log.contains("No changes applied"));
        Ok(())
    })
}

#[test]
fn geometry_memory_is_saved_canceled_and_reset_in_advanced_settings() -> Result<()> {
    isolated(
        "geometry_memory_is_saved_canceled_and_reset_in_advanced_settings",
        |_| {
            let mut d = Desktop::new();
            d.click("Settings");
            d.click("Advanced");
            assert!(d.targets.contains_key("Geometry memory"));
            let Some(total) = layerwork_fs::physical_memory_bytes() else {
                assert!(!d.targets.contains_key("Custom"));
                return Ok(());
            };
            assert!(d.app.defaults.geometry_memory_bps.is_none());
            d.click("Custom");
            assert!(d.app.settings.geometry_memory_bps.is_some());
            d.app.settings.geometry_memory_bps = Some(10_000);
            d.draw(vec![]);
            assert!(d.app.defaults.geometry_memory_bps.is_none());
            d.click("Save changes");
            let mut reopened = Desktop::new();
            reopened.click("Settings");
            reopened.click("Advanced");
            assert_eq!(reopened.app.defaults.geometry_memory_bps, Some(10_000));
            assert_eq!(
                reopened.app.defaults.solid_budget(),
                layerwork_domain::SolidBudget::from_bytes(total)
            );
            reopened.click("Automatic");
            assert!(reopened.app.settings.geometry_memory_bps.is_none());
            reopened.click("Cancel");
            assert_eq!(reopened.app.settings.geometry_memory_bps, Some(10_000));
            reopened.click("Automatic");
            reopened.click("Save changes");
            assert!(preferences::Defaults::load()?.geometry_memory_bps.is_none());
            Ok(())
        },
    )
}

#[test]
fn studio_path_from_settings_is_checked_before_saving_and_resettable() -> Result<()> {
    isolated(
        "studio_path_from_settings_is_checked_before_saving_and_resettable",
        |home| {
            let mut d = Desktop::new();
            let initial = d.app.locations[&Slicer::BambuStudio].session.clone();
            let pref = preferences::config_dir()?.join("studio-path");
            d.click("Settings");
            d.click("Export");
            assert!(d.targets.contains_key("Browse"));
            assert!(d.targets.contains_key("Auto"));
            let missing = home.join("missing").join("studio.exe");
            d.app.locations.get_mut(&Slicer::BambuStudio).unwrap().draft =
                missing.to_string_lossy().into_owned();
            let error = d.try_click_at(d.targets["Save changes"]).unwrap_err();
            assert!(error.to_string().contains("Studio executable"));
            assert!(d.app.error);
            d.app.error = false;
            assert_eq!(d.app.locations[&Slicer::BambuStudio].session, initial);
            assert!(!pref.exists());
            // Simulate a successful file picker reply. The stand-in executable
            // must never run during validation or a save.
            let dir = home.join("My applications");
            std::fs::create_dir_all(&dir)?;
            let exe = dir.join("Bambu Studio.exe");
            std::fs::write(&exe, b"dummy executable")?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert!(layerwork_studio::validate_executable(&exe).is_err());
                std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o700))?;
            }
            assert!(layerwork_studio::validate_executable(&dir).is_err());
            let value = exe.to_string_lossy().into_owned();
            let (tx, rx) = std::sync::mpsc::channel();
            d.app.picker = Some(rx);
            tx.send(Ok((
                Pick::StudioDefault(Slicer::BambuStudio),
                vec![value.clone()],
            )))
            .unwrap();
            d.draw(vec![]);
            assert_eq!(d.app.locations[&Slicer::BambuStudio].draft, value);
            assert_eq!(d.app.locations[&Slicer::BambuStudio].session, initial);
            d.click("Save changes");
            assert!(!d.app.error, "{}", d.app.status);
            assert_eq!(std::fs::read_to_string(&pref)?, value);
            assert_eq!(d.app.locations[&Slicer::BambuStudio].session, value);
            drop(d);

            let mut reloaded = Desktop::new();
            assert_eq!(reloaded.app.locations[&Slicer::BambuStudio].session, value);
            reloaded.click("Settings");
            reloaded.click("Export");
            reloaded.click("Auto");
            assert_eq!(reloaded.app.locations[&Slicer::BambuStudio].session, value);
            reloaded.click("Save changes");
            assert_eq!(
                reloaded.app.locations[&Slicer::BambuStudio].session,
                initial
            );
            assert_eq!(
                Desktop::new().app.locations[&Slicer::BambuStudio].session,
                initial
            );
            Ok(())
        },
    )
}

#[test]
fn general_preferences_across_windows() -> Result<()> {
    isolated("general_preferences_across_windows", |home| {
        let mut a = Desktop::new();
        a.click("Create new");
        a.replace("Drawer organizer", "Saved design");
        a.click("Create project");
        let id = a.view().project_id.clone();
        let mut b = Desktop::new();
        a.click("Settings");
        a.replace("~/Documents/Layerwork", "~/Other");
        a.click("Cancel");
        assert_eq!(a.app.settings, a.app.defaults);
        a.replace("~/Documents/Layerwork", "~/New");
        a.click("Millimeters");
        a.click("Inches");
        a.app.settings.restore_last_project = true;
        a.click("Save changes");
        b.click("Settings");
        b.app.settings.autosave = false;
        b.click("Save changes");
        assert_eq!(b.app.defaults.directory()?, home.join("New"));
        assert_eq!(b.app.defaults.units, preferences::Units::Inches);
        assert!(b.app.defaults.restore_last_project);
        assert!(!b.app.defaults.autosave);
        assert_eq!(b.app.projects.recent[0].id, id);
        drop(b);
        drop(a);
        let restored = Desktop::new();
        assert_eq!(restored.view().project_id, id);
        assert!(restored
            .view()
            .root
            .starts_with(home.join("Documents/Layerwork")));
        Ok(())
    })
}

#[test]
fn upgrade_preferences() -> Result<()> {
    isolated("upgrade_preferences", |home| {
        // The 0.7.0 configuration layout, including a separate Studio path.
        let config = home.join("config/layerwork");
        std::fs::create_dir_all(&config)?;
        let studio = "/My applications/Bambu Studio.AppImage";
        std::fs::write(config.join("studio-path"), studio)?;
        std::fs::write(
            config.join("settings.json"),
            br#"{
            "directory":"~/Projects", "previous_locations":[],
            "printer":"A1Mini", "profiles":true, "future":{"zoom":3}
        }"#,
        )?;
        let mut desktop = Desktop::new();
        assert_eq!(desktop.app.defaults.printer, Printer::A1Mini);
        assert_eq!(desktop.app.defaults.extra["future"]["zoom"], 3);
        assert_eq!(desktop.app.locations[&Slicer::BambuStudio].session, studio);
        desktop.click("Settings");
        desktop.replace("~/Projects", "~/New projects");
        desktop.click("Save changes");
        drop(desktop);

        let reopened = Desktop::new();
        let prefs = &reopened.app.defaults;
        assert_eq!(prefs.directory()?, home.join("New projects"));
        assert_eq!(prefs.previous_locations, [home.join("Projects")]);
        assert_eq!(prefs.printer, Printer::A1Mini);
        assert_eq!(prefs.extra["future"]["zoom"], 3);
        assert!(!prefs.extra.contains_key("profiles"));
        assert_eq!(reopened.app.locations[&Slicer::BambuStudio].session, studio);
        Ok(())
    })
}

#[test]
fn prusa_printer_tree_and_executable_persist_separately() -> Result<()> {
    isolated(
        "prusa_printer_tree_and_executable_persist_separately",
        |_home| {
            let mut d = Desktop::new();
            let original = d.app.locations[&Slicer::BambuStudio].session.clone();
            d.click("Printers");
            d.click("Bambu Lab A1");
            d.click("Prusa");
            d.click("Prusa MK4S");
            d.click("0.4 mm nozzle");
            assert!(!d.targets.contains_key("0.2 mm nozzle"));
            d.click("0.6 mm nozzle");
            d.click("Save changes");
            d.click("Settings");
            d.click("Export");
            d.click("Bambu Studio executable");
            d.click("PrusaSlicer");
            assert_eq!(d.app.settings_slicer, Slicer::PrusaSlicer);
            let executable = std::env::current_exe()?.to_string_lossy().into_owned();
            d.app.locations.get_mut(&Slicer::PrusaSlicer).unwrap().draft = executable.clone();
            d.click("Save changes");
            drop(d);
            let d = Desktop::new();
            assert_eq!(d.app.locations[&Slicer::PrusaSlicer].session, executable);
            assert_eq!(d.app.locations[&Slicer::BambuStudio].session, original);
            assert_eq!(d.app.defaults.printer, Printer::PrusaMk4S);
            assert_eq!(
                d.app.defaults.hardware.get(Printer::PrusaMk4S).nozzle,
                layerwork_domain::Nozzle::Mm06
            );
            Ok(())
        },
    )
}

#[test]
fn printer_defaults_are_per_model_and_only_apply_to_new_projects() -> Result<()> {
    use layerwork_domain::{BuildSurface, Nozzle};
    isolated(
        "printer_defaults_are_per_model_and_only_apply_to_new_projects",
        |_home| {
            let mut d = Desktop::new();
            d.click("Printers");
            d.click("0.4 mm nozzle");
            for size in [
                "0.2 mm nozzle",
                "0.4 mm nozzle",
                "0.6 mm nozzle",
                "0.8 mm nozzle",
            ] {
                assert!(d.targets.contains_key(size), "Missing {size}");
            }
            d.click("0.6 mm nozzle");
            d.click("Textured PEI Plate");
            d.click("Engineering Plate");
            d.click("Bambu Lab A1");
            d.click("Bambu Lab A1 mini");
            d.click("0.4 mm nozzle");
            d.click("0.2 mm nozzle");
            d.click("Textured PEI Plate");
            assert!(!d.targets.contains_key("Engineering Plate"));
            d.click("Cool Plate SuperTack");
            d.click("Save changes");
            drop(d);
            let mut d = Desktop::new();
            d.click("Create new");
            d.replace("Drawer organizer", "Hardware test");
            d.click("Create project");
            let saved = d.view().design.hardware;
            assert_eq!(d.view().design.scene.printer, Printer::A1Mini);
            assert_eq!(saved.a1.nozzle, Nozzle::Mm06);
            assert_eq!(saved.a1.surface, BuildSurface::Engineering);
            assert_eq!(saved.a1_mini.nozzle, Nozzle::Mm02);
            assert_eq!(saved.a1_mini.surface, BuildSurface::SuperTack);
            d.click("Printers");
            d.click("0.2 mm nozzle");
            d.click("0.8 mm nozzle");
            d.click("Save changes");
            assert_eq!(d.app.defaults.hardware.a1_mini.nozzle, Nozzle::Mm08);
            assert_eq!(d.view().design.hardware, saved);
            assert!(!d.view().dirty);
            d.click("Filaments");
            d.add_spool("Calibration PLA", "#884433");
            let profile = d
                .view()
                .stock
                .palette()
                .find(|(f, _)| f.name == "Calibration PLA")
                .unwrap()
                .0;
            assert_eq!(profile.properties().nozzle_mm, 0.2);
            assert_eq!(
                profile.properties().surface,
                BuildSurface::SuperTack.studio_name()
            );
            d.click(crate::skin::glyph("ellipsis"));
            d.click("Processes");
            d.click("Save process");
            let store = crate::materials::open_library(&data_dir()?)?;
            let (_, bytes) = store.processes()?.remove(0);
            let process: crate::materials::Process = serde_json::from_slice(&bytes)?;
            process.validate_for(saved.a1_mini)?;
            assert_eq!(process.settings.layer_height_mm, 0.1);
            assert!(store.material_tests()?.is_empty());
            Ok(())
        },
    )
}

#[test]
fn managed_workspace() -> Result<()> {
    isolated("managed_workspace", managed_steps)
}

fn managed_steps(home: PathBuf) -> Result<()> {
    let projects = home.join("Job files");
    let mut d = Desktop::new();
    assert!(d.targets.contains_key("Create new project"));
    d.click("Settings");
    d.replace("~/Documents/Layerwork", "~/Job files");
    d.click("Save changes");
    assert_eq!(preferences::Defaults::load()?.directory()?, projects);
    d.click("Create new");
    d.replace("Drawer organizer", "Trays / base");
    d.click("Create project");
    let original = projects.join("Trays - base");
    assert_eq!(d.view().root, original);
    let id = d.view().project_id.clone();
    let head = d.view().head.clone();
    d.alt(Key::Num6);
    d.replace("Trays / base", "Kitchen");
    d.draw(key(Key::Enter, Modifiers::NONE).to_vec());
    let renamed = projects.join("Kitchen");
    assert!(!original.exists());
    assert_eq!(d.view().root, renamed);
    assert_eq!(d.view().project_id, id);
    assert_eq!(d.view().head, head);
    d.click("Back up project and library");
    let backup = d
        .targets
        .keys()
        .find(|s| s.contains("Restore Kitchen"))
        .cloned()
        .expect("Backup listed");
    d.click(&backup);
    assert!(d.view().recovered);
    assert_ne!(d.view().root, renamed);
    assert_eq!(d.view().head, head);
    assert!(d.targets.contains_key("Recovered · Kitchen"));
    drop(d);
    let mut d = Desktop::new();
    assert!(d.targets.contains_key("Search projects…"));
    d.click("Kitchen");
    assert_eq!(d.view().root, renamed);
    assert!(!d.view().recovered);
    assert_eq!(d.view().project_id, id);
    d.alt(Key::Num6);
    d.open_legacy_project()?;
    assert_eq!(d.view().objects.len(), 5);
    assert_eq!(d.view().design.nonempty_plates(), [1, 2]);
    assert_eq!(d.view().root, projects.join("Spice rack"));
    d.click("Inlay · Honey");
    d.click("Shoulder ring");
    assert!(d.app.preview.as_ref().unwrap().design().links["pin-3"]
        .number
        .is_none());
    assert_eq!(d.view().design.links["pin-3"].number, Some(3));
    d.click("Discard");
    assert!(!d.view().dirty);
    d.alt(Key::S);
    d.click("Save 3MF only");
    assert_eq!(d.view().exports.len(), 1);
    assert!(d.targets.contains_key("Export history"));
    assert!(!d.targets.keys().any(|text| text.contains("/exports/")));
    assert!(d.targets.keys().any(|s| s.contains("Plates 1, 2")));
    d.draw(key(Key::Escape, Modifiers::NONE).to_vec());
    assert!(d.app.handoff.is_some());
    let original = d.view().project_id.clone();
    d.alt(Key::Num6);
    d.click("Duplicate a checkpoint");
    d.click("Latest checkpoint");
    d.click("v2-baseline");
    d.click("Create independent copy");
    assert_eq!(d.view().project_id, original);
    d.click("Duplicate a checkpoint");
    d.click("Spice rack copy");
    assert_ne!(d.view().project_id, original);
    assert_eq!(d.view().objects.len(), 1);
    assert!(!d.view().dirty);
    d.alt(Key::Num3);
    assert!(d.targets.contains_key("ChatGPT weekly"));
    d.click("Try two looser and two tighter pins");
    assert_eq!(d.app.preview.as_ref().unwrap().objects.len(), 5);
    d.alt(Key::Num6);
    assert!(d.app.panel == Panel::Assistant);
    d.alt(Key::Num1);
    d.click("Create project");
    assert!(d.app.preview.is_some());
    assert!(d.app.status.contains("Apply or discard"));
    d.click("Discard");
    assert!(d.app.preview.is_none());
    assert_eq!(d.view().objects.len(), 1);
    assert!(!d.view().dirty);
    d.alt(Key::Num3);
    d.click("Try two looser and two tighter pins");
    d.click("Apply preview");
    assert!(d.view().dirty);
    assert_eq!(d.view().objects.len(), 5);
    let previous = d.view().head.clone();
    d.alt(Key::Num1);
    d.click("Project history");
    d.click("History tools");
    d.click("Compare with working plate");
    assert!(d.app.comparison.is_some());
    d.click("Preview restore");
    assert_eq!(d.app.preview.as_ref().unwrap().objects.len(), 1);
    d.click("Discard");
    assert_eq!(d.view().objects.len(), 5);
    assert_eq!(d.view().head, previous);
    assert!(d.view().dirty);
    d.click("Save checkpoint");
    d.draw(key(Key::Enter, Modifiers::NONE).to_vec());
    assert!(!d.view().dirty);
    assert_ne!(d.view().head, previous);
    Ok(())
}

#[test]
fn label_scanner_keeps_photos_through_account_setup() -> Result<()> {
    use serde_json::{json, Value};
    isolated(
        "label_scanner_keeps_photos_through_account_setup",
        |_home| {
            let mut d = Desktop::new();
            d.alt(Key::Num2);
            d.click("Scan");
            let photo = layerwork_media::decode_photo(
                include_bytes!("../../../../packaging/layerwork.png"),
                &Default::default(),
            )?;
            let winding = layerwork_media::decode_photo(
                include_bytes!("../../../storage/tests/test-photo.png"),
                &Default::default(),
            )?;
            d.app
                .assistant
                .attachments()
                .received(media::Change::Photos(vec![
                    ("Front".into(), photo),
                    ("Back".into(), winding),
                ]))?;
            d.draw(vec![]);
            d.click("Account settings");
            assert!(d.app.manage_account);
            assert!(d.targets.contains_key("Continue with ChatGPT"));
            d.click("Done");
            assert!(!d.app.manage_account);
            assert_eq!(d.app.assistant.attachments().count(), 2);
            d.app.assistant.fixture(|body, images| {
                assert_eq!(images.len(), 2);
                let request: Value = serde_json::from_str(body)?;
                Ok(json!({
                "request_id": request["request_id"], "source_sha256": request["source_sha256"],
                "rationale": "Both sides read.", "assumptions": [], "affected_ids": [],
                "operations": [{
                    "tool":"label",
                    "fields":{"product":"Cloud blue PLA","material":"PLA","color":"Lagoon"},
                    "color_sample":{"source":"filament","photo":2,"x":500,"y":500,"hex":"#409687"}
                }],
            }).to_string())
            });
            d.draw(vec![]);
            assert!(!d.targets.contains_key("Test model"));
            assert!(!d.targets.contains_key("Saved accounts"));
            assert!(d.targets.contains_key("Review photos"));
            assert!(d.targets.keys().any(|t| t.contains("2 of 8 photos")));
            d.click("Back");
            assert!(d.targets.contains_key("Add photos"));
            assert_eq!(d.app.assistant.attachments().count(), 2);
            d.click("Back to photos");
            d.click("Send to ChatGPT");
            let until = Instant::now() + Duration::from_secs(10);
            while d.app.assistant.sending() {
                assert!(Instant::now() < until);
                d.draw(vec![]);
            }
            d.draw(vec![]);
            d.click("Review fields in editor");
            assert!(d.targets.contains_key("Cloud blue PLA"));
            assert!(d.targets.contains_key("Label photo  1 of 2"));
            assert!(d
                .targets
                .contains_key("Estimated from filament · photo 2 · #379784"));
            d.click("Back");
            d.replace("#379784", "#123A5B");
            d.click("Review filament");
            assert!(!d.targets.keys().any(|s| s.starts_with("Estimated from")));
            d.click(crate::skin::glyph("chevron-right"));
            assert!(d.targets.contains_key("Label photo  2 of 2"));
            d.click(crate::skin::glyph("trash-2"));
            assert!(d.targets.contains_key("Label photo  1 of 1"));
            let library = crate::materials::open_library(&data_dir()?)?;
            assert!(library.profile_records()?.is_empty());
            d.click("Save filament");
            let rows = library.profile_records()?;
            assert_eq!(rows.len(), 1);
            let saved = serde_json::from_slice::<Filament>(&rows[0].profile)?;
            assert_eq!(saved.name, "Cloud blue PLA");
            assert_eq!(saved.color, "#123A5B");
            assert_eq!(saved.properties().claims.color, "Lagoon");
            assert_eq!(saved.properties().labels.len(), 1);
            assert!(d.app.view.is_none());
            Ok(())
        },
    )
}

#[test]
fn add_filament_preserves_the_draft_and_only_saves_on_review() -> Result<()> {
    isolated(
        "add_filament_preserves_the_draft_and_only_saves_on_review",
        |_| {
            let mut d = Desktop::new();
            d.alt(Key::Num2);
            let library = crate::materials::open_library(&data_dir()?)?;
            d.click("Add new");
            d.click("Add photos");
            assert!(d.app.assistant.scanning());
            d.draw(key(Key::Escape, Modifiers::NONE).to_vec());
            assert!(!d.app.assistant.scanning());
            d.click("Enter manually");
            d.click("Enter details");
            d.replace("Profile name", "Dusty plum");
            d.click("Review filament");
            assert!(!d.targets.contains_key("In stock"));
            d.click("Back");
            d.click("Back");
            d.click("Enter details");
            assert!(d.targets.contains_key("Dusty plum"));
            d.click("Review filament");
            d.draw(key(Key::Escape, Modifiers::NONE).to_vec());
            assert!(library.profile_records()?.is_empty());

            d.click("Add new");
            d.click("Enter manually");
            d.click("Enter details");
            d.replace("Profile name", "Cloud grey");
            d.click("Review filament");
            assert!(!d.targets.contains_key("In stock"));
            d.size = vec2(420., 540.);
            d.draw(vec![]);
            d.click("Back");
            d.click("Review filament");
            d.click("Save filament");
            let rows = library.profile_records()?;
            assert_eq!(rows.len(), 1);
            let row = &rows[0];
            assert_eq!(
                serde_json::from_slice::<Filament>(&row.profile)?.name,
                "Cloud grey"
            );
            assert!(library.stock(&row.filament_id)?.is_available());
            assert!(d
                .app
                .standalone_stock
                .as_ref()
                .unwrap()
                .is_available(&row.id));
            Ok(())
        },
    )
}

#[test]
fn inventory_restores_old_spools_without_losing_labels_or_revisions() -> Result<()> {
    isolated(
        "inventory_restores_old_spools_without_losing_labels_or_revisions",
        |_| {
            let mut d = Desktop::new();
            d.alt(Key::Num2);
            d.add_spool("Slate", "#647787");
            let library = crate::materials::open_library(&data_dir()?)?;
            let row = library.profile_records()?.remove(0);
            let mut unavailable = library.stock(&row.filament_id)?;
            unavailable.available = false;
            unavailable.spool_label = "Dry box".into();
            library.save_stock(&unavailable)?;
            drop(d);

            let mut d = Desktop::new();
            d.alt(Key::Num2);
            d.click(crate::skin::glyph("ellipsis"));
            d.click("Profile revisions");
            d.click("View or revise");
            d.click("Review filament");
            assert!(!d.targets.contains_key("In stock"));
            d.click("Save filament");
            let latest = library.profile_records()?.remove(0);
            assert_eq!(latest.parent.as_ref(), Some(&row.id));
            assert_eq!(library.stock(&row.filament_id)?, unavailable);
            d.click("Colors & trays");
            assert!(!d.targets.contains_key("In stock"));
            assert!(d.targets.contains_key("Filament trays"));
            d.replace("Dry box", "Cabinet");
            d.click("Save label");
            assert!(!library.stock(&row.filament_id)?.is_available());
            d.click("Restore color");
            let available = library.stock(&row.filament_id)?;
            assert!(available.is_available());
            assert_eq!(available.spool_label, "Cabinet");
            d.click("Archive color");
            assert!(library.stock(&row.filament_id)?.archived);
            d.click("Show archived colors");
            d.click("Restore color");
            assert_eq!(library.stock(&row.filament_id)?, available);
            let shelf = d.app.standalone_stock.as_ref().unwrap();
            assert!(shelf.is_available(&latest.id));
            assert!(!shelf.is_available(&row.id));
            assert_eq!(shelf.stock_label(&latest.id), Some("Cabinet"));
            assert_eq!(library.profile_records()?.len(), 2);
            Ok(())
        },
    )
}

#[test]
fn filament_ranges_leave_print_settings_and_review_in_view() -> Result<()> {
    isolated(
        "filament_ranges_leave_print_settings_and_review_in_view",
        |_| {
            let mut d = Desktop::new();
            d.alt(Key::Num2);
            d.click("Add new");
            d.click("Enter manually");
            d.click("Enter details");
            for label in ["Nozzle", "Bed"] {
                d.click_at(Pos2::new(d.targets["Range"].x, d.targets[label].y));
                assert!(d.targets["Min / max"].y > d.targets[label].y);
            }
            for size in [vec2(1586., 992.), vec2(1280., 720.)] {
                d.size = size;
                d.draw(vec![]);
                for label in ["Print settings", "Review filament"] {
                    assert!(d.targets.contains_key(label), "Missing {label} at {size:?}");
                }
            }
            Ok(())
        },
    )
}

#[test]
fn spool_editor_saves_one_temperature_and_preserves_distinct_first_layers() -> Result<()> {
    isolated(
        "spool_editor_saves_one_temperature_and_preserves_distinct_first_layers",
        |_home| {
            use crate::materials::Claims;
            use layerwork_domain::Range;
            let mut d = Desktop::new();
            d.alt(Key::Num2);
            d.click("Add new");
            d.click("Enter manually");
            d.click("Enter details");
            for label in ["Nozzle", "Bed", "Outer wall", "Print settings"] {
                assert!(d.targets.contains_key(label), "Missing {label}");
            }
            for label in [
                "Printed label",
                "My settings",
                "First nozzle",
                "Later nozzle",
                "First bed",
                "Later bed",
            ] {
                assert!(!d.targets.contains_key(label), "Unexpected {label}");
            }
            d.replace("Profile name", "Graphite");
            d.replace("210 °C", "218");
            d.draw(key(Key::Enter, Modifiers::NONE).to_vec());
            d.click("Range");
            d.click("Print settings");
            d.draw(vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., -750.),
                modifiers: Modifiers::NONE,
            }]);
            d.draw(vec![]);
            for label in [
                "Maximum printing speed",
                "Max volumetric flow",
                "Flow ratio",
                "Measured K · evidence only",
            ] {
                assert!(
                    d.targets.contains_key(label),
                    "Missing {label} among {:?}",
                    d.targets.keys()
                );
            }
            d.click("Maximum printing speed");
            d.replace("80 mm/s", "120");
            d.draw(key(Key::Enter, Modifiers::NONE).to_vec());
            d.click("Review filament");
            d.click("Save filament");
            let store = crate::materials::open_library(&data_dir()?)?;
            let profile = |name: &str| -> Result<Filament> {
                store
                    .profile_records()?
                    .into_iter()
                    .filter_map(|row| serde_json::from_slice::<Filament>(&row.profile).ok())
                    .find(|f| f.name == name)
                    .context("Missing saved profile")
            };
            let saved = profile("Graphite")?;
            let p = saved.properties();
            assert_eq!((saved.nozzle_c, p.tuning.first_nozzle_c), (218, 218));
            assert_eq!(p.claims.speed, Some(Range { min: 0., max: 120. }));
            assert!(p.claims.bed.is_some());
            assert_eq!(p.claims.bed, p.claims.first_bed);

            let claims = Claims {
                material: "PLA".into(),
                product: "Rose".into(),
                first_bed: Some(Range { min: 60., max: 70. }),
                bed: Some(Range { min: 48., max: 57. }),
                speed: Some(Range {
                    min: 30.,
                    max: 150.,
                }),
                ..Default::default()
            };
            d.app.filaments.load_scan(claims.clone(), vec![]);
            d.draw(vec![]);
            assert!(d.targets.contains_key("First layer · range"));
            assert!(!d.targets.contains_key("55 °C"));
            d.click("Save filament");
            let rose = profile("Rose")?;
            assert_eq!((rose.bed_c, rose.properties().tuning.first_bed_c), (55, 65));
            assert_eq!(rose.properties().claims, claims);
            Ok(())
        },
    )
}

#[test]
fn filament_shelf_keeps_revisions_without_a_print_test_flow() -> Result<()> {
    isolated(
        "filament_shelf_keeps_revisions_without_a_print_test_flow",
        |_| {
            let mut desktop = Desktop::new();
            desktop.alt(Key::Num2);
            desktop.add_spool("Stone grey", "#778899");
            for removed in ["Test history", "Add test", "In stock"] {
                assert!(!desktop.targets.keys().any(|s| s.ends_with(removed)));
            }
            desktop.click(crate::skin::glyph("ellipsis"));
            assert!(!desktop.targets.contains_key("Print tests"));
            desktop.click("Profile revisions");
            assert!(desktop.targets.contains_key("View or revise"));
            assert!(!desktop.targets.contains_key("Tower test"));
            Ok(())
        },
    )
}

#[test]
fn linked_filaments_preview_selected_or_all_pins_without_adding_a_plate() -> Result<()> {
    isolated(
        "linked_filaments_preview_selected_or_all_pins_without_adding_a_plate",
        |_| {
            let mut d = Desktop::new();
            d.alt(Key::Num6);
            d.open_legacy_project()?;
            d.app.act("Save a linked profile", |bench| {
                let [body, inlay] = crate::materials::example_filaments();
                let link = bench.save_link(crate::materials::Link {
                    members: [bench.save_profile(body)?, bench.save_profile(inlay)?],
                    printer: bench.design.scene.printer,
                    confirmed: true,
                    rationale: "Common bed and wall speed".into(),
                    ..Default::default()
                })?;
                Ok(Notice {
                    saved: Some(filaments::Saved::Link(link)),
                    ..Default::default()
                })
            });
            d.size = vec2(1586., 1150.);
            d.draw(vec![]);
            let saved = d.view().stock.links()[0].id.clone();
            let before = d.view().design.clone();
            d.alt(Key::Num2);
            assert!(d.targets.contains_key("Linked profiles (1)"));
            for removed in [
                "Prepare one-pin test",
                "Record result",
                "Untested",
                "Passed",
                "Failed",
            ] {
                assert!(!d.targets.keys().any(|text| text.ends_with(removed)));
            }
            for (button, expected) in [("Apply to selected", 1), ("Apply to all pins", 5)] {
                d.click(button);
                let preview = d
                    .app
                    .preview
                    .as_ref()
                    .context("Expected a link preview")?
                    .design();
                assert_eq!(preview.nonempty_plates(), before.nonempty_plates());
                assert_eq!(
                    preview
                        .links
                        .values()
                        .filter(|inlay| inlay.profile.id == saved)
                        .count(),
                    expected
                );
                d.click("Discard");
                assert_eq!(d.view().design.links, before.links);
                assert!(!d.view().dirty);
                d.alt(Key::Num2);
            }
            Ok(())
        },
    )
}

#[test]
fn shared_filaments() -> Result<()> {
    isolated("shared_filaments", filament_steps)
}

fn filament_steps(home: PathBuf) -> Result<()> {
    let mut d = Desktop::new();
    d.click("Filaments");
    assert!(d.app.panel == Panel::Materials);
    assert!(d.app.view.is_none());
    assert!(!d.targets.contains_key("Try PLA+ and Silk PLA"));
    assert!(!d.targets.contains_key("Assign selection"));
    d.click("Scan");
    assert!(d.targets.contains_key("Add photos"));
    assert!(d.targets.contains_key("Filament label scan"));
    assert!(d.targets.keys().any(|s| s.ends_with("Choose photos")));
    assert!(!d.targets.contains_key("Send to ChatGPT"));
    for account_control in [
        "Saved accounts",
        "Weekly ChatGPT usage",
        "Continue with ChatGPT",
        "Load models",
    ] {
        assert!(!d.targets.contains_key(account_control));
    }
    d.draw(key(Key::Escape, Modifiers::NONE).to_vec());
    assert!(!d.targets.contains_key("Filament label scan"));
    d.add_spool("Ocean blue", "#24528D");
    let store = crate::materials::open_library(&data_dir()?)?;
    let spool = |name: &str| -> Result<_> {
        let id = store
            .profile_records()?
            .into_iter()
            .find(|p| serde_json::from_slice::<Filament>(&p.profile).is_ok_and(|f| f.name == name))
            .context("Expected a saved spool")?;
        Ok((id.id, store.stock(&id.filament_id)?))
    };
    let (id, mut blue) = spool("Ocean blue")?;
    assert!(d.app.standalone_stock.as_ref().unwrap().is_available(&id));
    assert!(store.recent_projects()?.is_empty());
    assert!(!home.join("Documents/Layerwork").exists());
    drop(d);

    let mut d = Desktop::new();
    d.alt(Key::Num2);
    assert_eq!(
        d.app
            .standalone_stock
            .as_ref()
            .unwrap()
            .profile(&id)
            .unwrap()
            .color,
        "#24528D"
    );
    d.click("Settings");
    d.replace("~/Documents/Layerwork", "~/Moved");
    d.click("Save changes");
    d.click("Create new");
    d.replace("Drawer organizer", "First");
    d.click("Create project");
    assert!(d.view().stock.is_available(&id));
    let head = d.view().head.clone();
    d.alt(Key::Num6);
    d.click("Back up project and library");
    let backup = d
        .targets
        .keys()
        .find(|s| s.contains("Restore First"))
        .cloned()
        .unwrap();
    // A change after the backup must win over that backup's stock and labels.
    blue.spool_label = "Dry box 2".into();
    blue.available = false;
    store.save_stock(&blue)?;
    d.click(&backup);
    assert!(d.view().recovered);
    assert!(!d.view().stock.is_available(&id));
    assert_eq!(d.view().stock.stock_label(&id), Some("Dry box 2"));
    d.alt(Key::Num2);
    d.add_spool("Warm white", "#F5F2ED");
    let (white, _) = spool("Warm white")?;
    assert!(d.view().stock.is_available(&white));
    assert_eq!(d.view().head, head);
    assert!(!d.view().dirty);

    d.click("Recovered · First");
    d.click("Close project");
    assert!(d.app.view.is_none());
    d.alt(Key::Num2);
    let shelf = d.app.standalone_stock.as_ref().unwrap();
    assert!(shelf.is_available(&white));
    assert!(!shelf.is_available(&id));
    d.alt(Key::Num6);
    d.click("First");
    assert!(d.view().stock.is_available(&white));
    assert!(!d.view().stock.is_available(&id));
    assert_eq!(d.view().head, head);
    assert!(!d.view().dirty);
    d.alt(Key::Num6);
    d.open_legacy_project()?;
    assert!(d.view().stock.is_available(&white));
    assert_eq!(d.view().stock.stock_label(&id), Some("Dry box 2"));
    Ok(())
}

#[test]
fn branch_prompt_keeps_the_draft_until_confirmed() -> Result<()> {
    isolated("branch_prompt_keeps_the_draft_until_confirmed", |_| {
        let mut d = Desktop::new();
        d.replace("Drawer organizer", "Branch example");
        d.click("Create project");
        d.app.act("Add build plate", |b| {
            let mut next = b.design.clone();
            next.add_plate()?;
            b.draft(next)?;
            Ok(note("Added plate"))
        });
        d.draw(vec![]);
        let original = d.view().head.clone();
        for cancel in [true, false] {
            d.app.open_editor(workspace::Dialog::Branch);
            d.draw(vec![]);
            d.draw(vec![Event::Text("headphone-holder".into())]);
            assert!(d.targets.contains_key("Save a checkpoint on main?"));
            d.draw(key(Key::Enter, Modifiers::NONE).to_vec());
            assert_eq!(d.view().head, original);
            assert!(d.view().dirty);
            if cancel {
                d.click("Cancel");
                assert!(d.view().dirty);
                assert_eq!(d.view().branch, "main");
            } else {
                d.click("Save checkpoint and create branch");
            }
        }
        assert_eq!(d.view().branch, "headphone-holder");
        assert_eq!(d.view().design.count(), 2);
        assert!(!d.view().dirty);
        let new_head = d.view().head.clone();
        assert_ne!(new_head, original);
        d.app.switch_to("main".into(), None);
        d.draw(vec![]);
        assert_eq!(d.view().head, new_head);
        d.app.open_editor(workspace::Dialog::Branch);
        d.draw(vec![]);
        assert!(!d.targets.contains_key("Save a checkpoint on main?"));
        Ok(())
    })
}

#[test]
fn plate_overview_keeps_the_draft_and_checkpoint_separate() -> Result<()> {
    isolated(
        "plate_overview_keeps_the_draft_and_checkpoint_separate",
        |_| {
            let mut d = Desktop::new();
            d.alt(Key::Num6);
            d.open_legacy_project()?;
            let head = d.view().head.clone();
            let parts = d
                .view()
                .design
                .plates()
                .map(|s| s.parts.len())
                .collect::<Vec<_>>();
            assert_eq!(parts.len(), 2);
            d.app.act("Add build plate", |b| {
                let mut design = b.design.clone();
                design.add_plate()?;
                b.draft(design)?;
                Ok(Notice::default())
            });
            d.draw(vec![]);
            let draft = d.view().design.bytes()?;
            let base = d.view().base.clone();
            assert!(d.view().dirty);
            d.click("View all plates");
            for label in [
                "Build plates",
                "Plate 1",
                "Plate 2",
                "Plate 3",
                "Current",
                "Empty",
                "0 parts",
            ] {
                assert!(d.targets.contains_key(label), "Missing {label}");
            }
            d.click("Back to Plate 3");
            assert!(d.view().base == base);
            d.click("View all plates");
            d.click("Plate 1");
            assert_eq!(d.view().design.plate(), 1);
            assert_eq!(d.view().design.scene.parts.len(), parts[0]);
            assert!(d.view().base.same_revision(&base));
            d.click("Plate 1");
            d.click("View all plates");
            assert!(d.targets.contains_key("Build plates"));
            d.click("Plate 3");
            assert_eq!(d.view().design.bytes()?, draft);
            let title = d.view().history[0].title.clone();
            d.click(&title);
            let active = d.app.model_state.past.as_ref().unwrap().design.plate();
            d.click("View all plates");
            assert!(d.targets.keys().any(|text| text.starts_with("Read only")));
            assert!(!d.targets.contains_key("Plate 3"));
            let other = 3 - active;
            d.click(&format!("Plate {other}"));
            let past = d.app.model_state.past.as_ref().unwrap();
            assert_eq!(past.rev, head);
            assert_eq!(past.design.plate(), other);
            d.click("Back to latest");
            assert_eq!(d.view().design.bytes()?, draft);
            assert!(d.view().base == base);
            assert_eq!(d.view().head, head);
            assert!(d.view().dirty);
            Ok(())
        },
    )
}

#[test]
fn chat_follows_navigation_without_retargeting_a_pending_edit() -> Result<()> {
    isolated(
        "chat_follows_navigation_without_retargeting_a_pending_edit",
        |_| {
            use serde_json::{json, Value};
            let mut d = Desktop::new();
            d.replace("Drawer organizer", "Navigation");
            d.click("Create project");
            d.app.act("Add build plate", |b| {
                let mut design = b.design.clone();
                design.add_plate()?;
                design.select(1)?;
                b.draft(design)?;
                b.fork_current("trial", Some("Two empty plates"))?;
                Ok(note("Two plates"))
            });
            d.draw(vec![]);
            d.alt(Key::Num3);
            let (sent, received) = mpsc::channel();
            let (release, ready) = mpsc::channel();
            let ready = std::sync::Mutex::new(ready);
            d.app.assistant.fixture(move |body, _| {
            let data: Value = serde_json::from_str(body)?;
            sent.send(data.clone())?;
            ready.lock().unwrap().recv_timeout(Duration::from_secs(10))?;
            Ok(json!({
                "request_id":data["request_id"], "source_sha256":data["source_sha256"],
                "rationale":"Preview a small block", "assumptions":[], "affected_ids":[],
                "operations":[{"tool":"add_box","name":"Test block","size_mm":[40,20,6],"xyz":[30,30,0]}]
            }).to_string())
        });
            d.draw(vec![]);
            d.replace("Ask about this plate…", "Make my first block");
            d.click(crate::skin::glyph("send"));
            assert!(
                received.recv_timeout(Duration::from_secs(5))?["conversation"]
                    .as_array()
                    .unwrap()
                    .is_empty()
            );
            d.click("View all plates");
            d.click("Plate 2");
            assert_eq!(d.view().design.plate(), 2);
            d.click("View all plates");
            release.send(())?;
            let until = Instant::now() + Duration::from_secs(8);
            // A worker can publish the preview after egui has painted the
            // frame. Wait for the actual button before simulating a click.
            while d.app.preview.is_none() || !d.targets.contains_key("Discard") {
                d.draw(vec![]);
                assert!(Instant::now() < until, "Missing plate preview");
            }
            let preview = d.app.preview.as_ref().unwrap().design();
            assert_eq!(preview.plate(), 1);
            assert_eq!(preview.nonempty_plates(), [1]);
            assert!(!d.targets.contains_key("Build plates"));
            d.click("View all plates");
            assert!(d.targets.keys().any(|s| s.starts_with("Assistant preview")));
            d.click("Plate 2");
            assert_eq!(d.app.preview.as_ref().unwrap().design().plate(), 2);
            d.click("View all plates");
            d.click("Plate 1");
            assert_eq!(d.app.preview.as_ref().unwrap().design().plate(), 1);
            assert_eq!(d.view().design.plate(), 2);
            assert!(d.view().design.nonempty_plates().is_empty());
            d.click("Discard");
            d.replace("Ask about this plate…", "Try that again");
            d.app.switch_to("main".into(), None);
            d.draw(vec![]);
            assert!(d.targets.contains_key("Try that again"));
            d.click(crate::skin::glyph("send"));
            let data = received.recv_timeout(Duration::from_secs(5))?;
            assert_eq!(data["conversation"][0]["user"], "Make my first block");
            assert_eq!(
                data["conversation"][0]["assistant"],
                "Preview a small block"
            );
            d.app.switch_to("trial".into(), None);
            d.draw(vec![]);
            release.send(())?;
            let until = Instant::now() + Duration::from_secs(8);
            while !d.targets.contains_key("Return to main") {
                d.draw(vec![]);
                assert!(Instant::now() < until, "Missing branch notice");
            }
            assert!(d.app.preview.is_none() && !d.view().dirty);
            assert_eq!(d.view().branch, "trial");
            d.click("Return to main");
            d.draw(vec![]);
            assert_eq!(d.view().branch, "main");
            assert_eq!(
                d.app.preview.as_ref().unwrap().design().nonempty_plates(),
                [1]
            );
            assert!(!d.view().dirty);
            assert!(received.try_recv().is_err());
            Ok(())
        },
    )
}

#[test]
fn local_pin_chat() -> Result<()> {
    isolated("local_pin_chat", |_home| {
        let mut d = Desktop::new();
        d.alt(Key::Num6);
        d.open_legacy_project()?;
        d.alt(Key::Num3);
        d.app.log.set_enabled(true)?;
        d.replace("Ask about this plate…", "Unsent private draft");
        d.click("Try two looser and two tighter pins");
        let reply = d
            .app
            .preview
            .as_ref()
            .and_then(Preview::explanation)
            .unwrap()
            .to_owned();
        d.draw(key(Key::L, Modifiers::COMMAND | Modifiers::SHIFT).to_vec());
        d.click("Chats");
        assert!(d.targets.contains_key("Copy this chat"));
        assert!(d.targets.contains_key("Preview five pin sizes locally"));
        d.click("Done");
        d.click("Discard");
        let raw = d.app.log.read()?;
        assert!(!raw.contains("Unsent private draft"));
        assert!(raw.contains("No request sent"));
        let rows = raw
            .lines()
            .map(serde_json::from_str)
            .collect::<serde_json::Result<Vec<diagnostics::Record>>>()?;
        let chat: Vec<_> = rows
            .iter()
            .filter_map(|r| r.chat.as_ref().map(|m| (&r.id, m)))
            .collect();
        assert_eq!(chat.len(), 2);
        assert_eq!(chat[0].1.role, "user");
        assert_eq!(chat[0].1.text, "Try two looser and two tighter pins.");
        assert_eq!(chat[1].1.role, "assistant");
        assert_eq!(chat[1].1.text, reply);
        assert_eq!(chat[0].0, chat[1].0);
        assert!(rows.iter().any(|r| r.id == *chat[0].0
            && r.action == "Discard preview"
            && r.status == "succeeded"));
        Ok(())
    })
}

#[test]
fn local_history_chat() -> Result<()> {
    isolated("local_history_chat", |_home| {
        let mut d = Desktop::new();
        d.alt(Key::Num6);
        d.open_legacy_project()?;
        let rev = d.view().head.clone();
        d.app.model_state.past = Some(workspace::Past::new(rev.clone(), d.view().design.clone())?);
        d.alt(Key::Num3);
        d.app.log.set_enabled(true)?;
        for decision in ["Discard suggestion", "Approve this action"] {
            d.click("Create branch and tag");
            for (label, value) in [
                ("Branch name", "private-branch"),
                ("Tag name", "private-tag"),
            ] {
                d.click_at(d.targets[label] + vec2(0., 32.));
                d.draw(vec![Event::Text(value.into())]);
            }
            d.click("Preview changes");
            d.click("Review changes");
            d.click(decision);
        }
        let raw = d.app.log.read()?;
        for private in ["private-branch", "private-tag", &rev] {
            assert!(!raw.contains(private));
        }
        let rows = raw
            .lines()
            .map(serde_json::from_str)
            .collect::<serde_json::Result<Vec<diagnostics::Record>>>()?;
        let questions: Vec<_> = rows.iter().filter(|r| r.chat.is_some()).collect();
        assert_eq!(questions.len(), 2);
        assert_ne!(questions[0].id, questions[1].id);
        for (question, decision) in questions
            .iter()
            .zip(["Discard local suggestion", "Approve local branch and tag"])
        {
            assert_eq!(
                question.chat.as_ref().unwrap().text,
                "Create a branch and tag from this checkpoint."
            );
            assert!(rows
                .iter()
                .any(|r| r.id == question.id && r.action == decision && r.status == "succeeded"));
        }
        Ok(())
    })
}

#[test]
fn explain_rejected_chat_edit() -> Result<()> {
    use serde_json::{json, Value};
    isolated("explain_rejected_chat_edit", |_home| {
        let mut d = Desktop::new();
        d.replace("Drawer organizer", "Private project");
        d.click("Create project");
        d.alt(Key::Num3);
        d.app.log.set_enabled(true)?;
        // A previous conversation in the profile is separate from this
        // project's active chat, even when debug logging is still enabled.
        d.app
            .log
            .start("Previous chat")
            .user_message("Old private exchange");
        assert!(d.app.log.read()?.contains("Old private exchange"));
        d.app.assistant.fixture(|body, _| {
            assert!(!body.contains("Old private exchange"));
            let data: Value = serde_json::from_str(body)?;
            Ok(json!({
                "request_id": data["request_id"], "source_sha256": data["source_sha256"],
                "rationale": "Unvalidated reply text", "assumptions": [], "affected_ids": ["Private part"],
                "operations": [{"tool": "remove", "id": "Private part"}],
            }).to_string())
        });
        d.draw(vec![]);
        let hint = d
            .targets
            .keys()
            .find(|s| s.starts_with("Ask about this ") && s.ends_with('…'))
            .unwrap()
            .clone();
        d.replace(&hint, "Explain the shape");
        let mut result = d.try_draw(key(Key::Enter, Modifiers::NONE).to_vec());
        let until = Instant::now() + Duration::from_secs(10);
        while result.is_ok() && d.app.assistant.sending() {
            assert!(Instant::now() < until);
            result = d.try_draw(vec![]);
        }
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("not included on the target plate"));
        assert!(!d.view().dirty);
        assert!(d.app.preview.is_none());
        let raw = d.app.log.read()?;
        let rows = raw
            .lines()
            .map(serde_json::from_str)
            .collect::<serde_json::Result<Vec<diagnostics::Record>>>()?;
        let sent = rows
            .iter()
            .find(|r| {
                r.chat
                    .as_ref()
                    .is_some_and(|m| m.text == "Explain the shape")
            })
            .unwrap();
        assert!(rows
            .iter()
            .any(|r| r.id == sent.id && r.action.contains("Prepare ChatGPT message · Assistant")));
        assert!(rows.iter().any(|r| r.id == sent.id
            && r.status == "failed"
            && r.reason.as_deref()
                == Some("The suggested part was not included on the target plate.")));
        for private in [
            "Private project",
            "Private part",
            "Unvalidated reply text",
            "source_sha256",
        ] {
            assert!(!raw.contains(private));
        }
        Ok(())
    })
}

#[test]
fn send_chat_once() -> Result<()> {
    isolated("send_chat_once", chat_steps)
}

fn chat_steps(_home: PathBuf) -> Result<()> {
    use serde_json::{json, Value};
    let mut d = Desktop::new();
    d.click("Settings");
    d.click("Diagnostics");
    d.click("Debug logs");
    d.click("Start logging");
    d.click("Done");
    d.click("Create new");
    d.replace("Drawer organizer", "Design chat");
    d.click("Create project");
    d.alt(Key::Num3);
    let (tx, rx) = mpsc::channel();
    d.app.assistant.fixture(move |body, images| {
        let data: Value = serde_json::from_str(body)?;
        assert!(images.is_empty());
        tx.send(data.clone())?;
        let ops = if data["request"] == "Make one" {
            json!([{"tool":"add_box","name":"Test block","size_mm":[40,20,6],"xyz":[30,30,0]}])
        } else {
            json!([])
        };
        Ok(json!({
            "request_id":data["request_id"],
            "source_sha256":data["source_sha256"],
            "rationale":"A sample reply",
            "assumptions":[],
            "affected_ids":[],
            "operations":ops
        })
        .to_string())
    });
    d.draw(vec![]);
    for prompt in ["Describe this plate", "Which materials?", "Make one"] {
        let hint = d
            .targets
            .keys()
            .find(|text| text.starts_with("Ask about this "))
            .unwrap_or_else(|| panic!("Missing composer among {:?}", d.targets.keys()))
            .clone();
        d.replace(&hint, prompt);
        match prompt {
            "Describe this plate" => d.draw(key(Key::Enter, Modifiers::NONE).to_vec()),
            "Which materials?" => d.click(crate::skin::glyph("send")),
            _ => {
                assert!(!d.targets.contains_key("Expand"));
                assert!(!d.targets.contains_key("Model"));
                d.click(crate::skin::glyph("send"));
            }
        }
        let until = Instant::now() + Duration::from_secs(5);
        while d.app.assistant.sending() {
            assert!(Instant::now() < until);
            d.draw(vec![]);
        }
        d.draw(vec![]);
        let sent = rx
            .try_recv()
            .unwrap_or_else(|e| panic!("Missing request ({e}) among {:?}", d.targets.keys()));
        assert_eq!(sent["request"], prompt);
        assert_eq!(sent["intent"], "auto");
        assert!(!d.targets.contains_key("Review before sharing"));
        assert!(rx.try_recv().is_err());
        if prompt == "Describe this plate" {
            assert!(sent["conversation"].as_array().unwrap().is_empty());
            assert!(d.app.preview.is_none());
        } else {
            assert_eq!(sent["conversation"][0]["user"], "Describe this plate");
            assert_eq!(sent["conversation"][0]["assistant"], "A sample reply");
        }
    }
    assert!(!d.view().dirty);
    assert_eq!(d.app.preview.as_ref().unwrap().objects.len(), 1);
    d.click("Discard");
    assert!(d.app.preview.is_none());
    assert!(!d.view().dirty);
    assert!(rx.try_recv().is_err());
    let raw = d.app.log.read()?;
    assert!(raw.contains("Proposed adding a box"));
    assert!(raw.contains("Explanation only. No changes proposed"));
    for private in [
        "Design chat",
        "test-account",
        "source_sha256",
        "request_id",
        "Test block",
        "add_box",
    ] {
        assert!(!raw.contains(private));
    }
    let rows = raw
        .lines()
        .map(serde_json::from_str)
        .collect::<serde_json::Result<Vec<diagnostics::Record>>>()?;
    let turns: Vec<_> = rows
        .iter()
        .filter_map(|row| row.chat.as_ref().map(|m| (&row.id, m)))
        .collect();
    assert_eq!(turns.len(), 6);
    for (pair, prompt) in
        turns
            .chunks_exact(2)
            .zip(["Describe this plate", "Which materials?", "Make one"])
    {
        assert_eq!(pair[0].0, pair[1].0);
        assert_eq!(pair[0].1.role, "user");
        assert_eq!(pair[0].1.text, prompt);
        assert_eq!(pair[1].1.role, "assistant");
        assert_eq!(pair[1].1.text, "A sample reply");
    }
    assert_ne!(turns[0].0, turns[2].0);
    assert_ne!(turns[2].0, turns[4].0);
    assert!(rows
        .iter()
        .any(|r| r.id == *turns[4].0 && r.action == "Discard preview" && r.status == "succeeded"));
    d.click("Clear conversation");
    assert!(d.app.log.read()?.contains("Describe this plate"));
    d.alt(Key::Num6);
    d.click("Back up project and library");
    let restore = d
        .targets
        .keys()
        .find(|name| name.contains("Restore Design chat"))
        .expect("Expected a backup for the test project")
        .clone();
    d.click(&restore);
    assert!(d.view().recovered);
    check_no_chat_files(&data_dir()?.join("backups"))?;
    check_no_chat_files(d.view().root.parent().unwrap())?;
    assert!(d.app.log.read()?.contains("A sample reply"));
    Ok(())
}

// Check both the portable backup and its restored project and data folder.
fn check_no_chat_files(folder: &Path) -> Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        assert_ne!(entry.file_name(), "debug-logs");
        let kind = entry.file_type()?;
        if kind.is_dir() {
            check_no_chat_files(&entry.path())?;
        } else if kind.is_file() {
            let bytes = std::fs::read(entry.path())?;
            let text = String::from_utf8_lossy(&bytes);
            assert!(
                !text.contains("Describe this plate") && !text.contains("A sample reply"),
                "Chat found in {}",
                entry.path().display()
            );
        }
    }
    Ok(())
}

#[test]
fn dismiss_phone_picker() -> Result<()> {
    isolated("dismiss_phone_picker", |_home| {
        let mut d = Desktop::new();
        d.replace("Drawer organizer", "Phone photos");
        d.click("Create project");
        d.alt(Key::Num3);
        d.click(crate::skin::glyph("paperclip"));
        assert!(d.targets.keys().any(|s| s.ends_with("Phone camera")));
        let photo = layerwork_media::decode_photo(
            include_bytes!("../../../../packaging/layerwork.png"),
            &std::sync::atomic::AtomicBool::new(false),
        )?;
        d.app
            .assistant
            .media
            .received(media::Change::Photos(vec![("Photo".into(), photo)]))?;
        d.app.assistant.media.simulate_network_choice();
        d.draw(vec![]);
        assert!(d
            .targets
            .contains_key("Which network does your phone share?"));
        assert!(!d.targets.keys().any(|s| s.ends_with("Done")));
        assert!(d.app.assistant.media.included().is_err());
        d.draw(key(Key::Escape, Modifiers::NONE).to_vec());
        assert!(!d.app.assistant.media.phone_active());
        assert_eq!(d.app.assistant.media.included()?.len(), 1);
        d.alt(Key::Num2);
        d.click("Scan");
        assert!(d.targets.keys().any(|s| s.ends_with("Phone camera")));
        d.app.assistant.attachments().simulate_network_choice();
        d.draw(vec![]);
        assert!(d
            .targets
            .contains_key("Which network does your phone share?"));
        assert!(!d.targets.keys().any(|s| s.ends_with("Scan label")));
        d.click("Cancel");
        assert!(!d.app.assistant.attachments().phone_active());
        d.draw(key(Key::Escape, Modifiers::NONE).to_vec());
        assert_eq!(d.app.assistant.media.included()?.len(), 1);
        Ok(())
    })
}

#[test]
fn shift_enter_keeps_a_multiline_draft_until_plain_enter() -> Result<()> {
    isolated(
        "shift_enter_keeps_a_multiline_draft_until_plain_enter",
        |_| {
            use serde_json::{json, Value};
            let mut d = Desktop::new();
            d.replace("Drawer organizer", "Multiline");
            d.click("Create project");
            d.alt(Key::Num3);
            let (tx, rx) = mpsc::channel();
            d.app.assistant.fixture(move |body, _| {
                let data: Value = serde_json::from_str(body)?;
                tx.send(data["request"].clone())?;
                Ok(
                    json!({"request_id":data["request_id"],"source_sha256":data["source_sha256"],
               "rationale":"Reply","assumptions":[],"operations":[],"affected_ids":[]})
                    .to_string(),
                )
            });
            d.draw(vec![]);
            d.replace("Ask about this plate…", "Make a hook");
            d.draw(key(Key::Enter, Modifiers::SHIFT).to_vec());
            assert!(
                !d.app.assistant.sending() && rx.try_recv().is_err(),
                "Shift+Enter sent a message"
            );
            d.draw(vec![Event::Text("Keep the back flat".into())]);
            d.draw(key(Key::Enter, Modifiers::NONE).to_vec());
            assert_eq!(
                rx.recv_timeout(Duration::from_secs(5))?,
                "Make a hook\nKeep the back flat"
            );
            let until = Instant::now() + Duration::from_secs(8);
            while d.app.assistant.sending() {
                assert!(Instant::now() < until);
                d.draw(vec![]);
            }
            assert!(rx.try_recv().is_err());
            Ok(())
        },
    )
}

#[test]
fn ask_about_a_comparison_is_visible_removable_and_only_sent_once() -> Result<()> {
    isolated(
        "ask_about_a_comparison_is_visible_removable_and_only_sent_once",
        |_| {
            use serde_json::{json, Value};
            let mut d = Desktop::new();
            d.replace("Drawer organizer", "Compare");
            d.click("Create project");
            let revision = d.view().head.clone();
            let (tx, rx) = mpsc::channel();
            d.app.assistant.fixture(move |body, _| {
                let data: Value = serde_json::from_str(body)?;
                tx.send(data.clone())?;
                Ok(
                    json!({"request_id":data["request_id"],"source_sha256":data["source_sha256"],
               "rationale":"No changes","assumptions":[],"operations":[],"affected_ids":[]})
                    .to_string(),
                )
            });
            for attempt in 0..2 {
                d.app.open_editor(workspace::Dialog::History);
                d.draw(vec![]);
                let label = if d.targets.contains_key("Compare with plate") {
                    "Compare with plate"
                } else {
                    "Compare with working plate"
                };
                d.click(label);
                d.click("Ask about this comparison");
                d.draw(vec![]);
                assert!(d.targets.contains_key("Remove comparison"));
                assert!(rx.try_recv().is_err());
                if attempt == 0 {
                    d.click("Remove comparison");
                    assert!(!d.targets.contains_key("Remove comparison"));
                }
            }
            for message in ["What changed?", "What else?"] {
                d.replace("Ask about this plate…", message);
                d.click(crate::skin::glyph("send"));
                let until = Instant::now() + Duration::from_secs(8);
                while d.app.assistant.sending() {
                    assert!(Instant::now() < until);
                    d.draw(vec![]);
                }
                d.draw(vec![]);
                let data = rx.recv_timeout(Duration::from_secs(5))?;
                if message == "What changed?" {
                    assert_eq!(data["comparison"]["revision"], revision);
                } else {
                    assert!(data.get("comparison").is_none());
                }
            }
            Ok(())
        },
    )
}

fn project_with_box() -> Desktop {
    let mut d = Desktop::new();
    d.click("Create new");
    d.replace("Drawer organizer", "Layout test");
    d.click("Create project");
    d.app.act("Add test box", |b| {
        let part = layerwork_domain::Part {
            id: "block".into(),
            name: "Block".into(),
            shape: Shape::Box {
                size: [24., 16., 12.],
            },
            placement: layerwork_domain::Placement {
                xyz: [45., 50., 0.],
                rotation_deg: 0.,
                ..Default::default()
            },
            material: Filament::default().id,
        };
        b.accept(b.edit_preview(layerwork_domain::Edit::Add(part))?)?;
        Ok(note("Block added"))
    });
    d.draw(vec![]);
    d
}

#[test]
fn folding_dimensions_retains_unapplied_input() -> Result<()> {
    isolated("folding_dimensions_retains_unapplied_input", |_| {
        let mut d = project_with_box();
        d.replace("24 mm", "28");
        d.click("Dimensions");
        assert!(!d.targets.contains_key("Width"));
        d.click("Dimensions");
        assert!(d.targets.contains_key("Width"));
        d.click("Preview edit");
        d.click("Apply preview");
        assert_eq!(
            d.view().design.scene.parts[0].shape,
            Shape::Box {
                size: [28., 16., 12.]
            }
        );
        Ok(())
    })
}

#[test]
fn narrow_workspace_keeps_the_plate_and_chat_draft_together() -> Result<()> {
    isolated(
        "narrow_workspace_keeps_the_plate_and_chat_draft_together",
        |_| {
            let mut d = project_with_box();
            d.alt(Key::Num3);
            d.size = vec2(460., 720.);
            d.draw(vec![]);
            assert!(d.targets.contains_key("Plate 1"));
            assert!(d.targets.contains_key("ChatGPT weekly"));
            assert!(!d.targets.contains_key("Create a part"));
            d.replace("Ask about this part…", "Move it to the left");
            assert!(d.targets.contains_key("Move it to the left"));
            d.size = vec2(1366., 768.);
            d.draw(vec![]);
            assert!(d.targets.contains_key("Move it to the left"));
            Ok(())
        },
    )
}

#[test]
fn placement_controls_preview_and_undo_one_part() -> Result<()> {
    isolated("placement_controls_preview_and_undo_one_part", |_| {
        let mut d = project_with_box();
        let original = d.view().design.scene.clone();
        d.click("Move");
        d.click("Center on plate");
        d.click("Cancel");
        assert_eq!(d.view().design.scene, original);
        d.click("Move");
        let start = egui::pos2(715., 470.);
        let finish = start + vec2(48., -36.);
        let event = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        d.draw(vec![Event::PointerMoved(start), event(start, true)]);
        d.draw(vec![Event::PointerMoved(finish)]);
        d.draw(vec![event(finish, false)]);
        d.click("Apply move");
        let moved = d.view().design.scene.clone();
        assert_eq!(moved.parts.len(), 1);
        assert!(moved.parts[0].placement.xyz[0] > original.parts[0].placement.xyz[0]);
        assert!(moved.parts[0].placement.xyz[1] > original.parts[0].placement.xyz[1]);
        assert_eq!(
            moved.parts[0].placement.xyz[2],
            original.parts[0].placement.xyz[2]
        );
        d.click("Duplicate");
        d.click("Place copy");
        let duplicated = d.view().design.scene.clone();
        assert_eq!(duplicated.parts.len(), 2);
        assert!(duplicated.fit().errors.is_empty());
        assert_eq!(d.app.selected, 1);
        d.click("Delete");
        d.click("Discard");
        assert_eq!(d.view().design.scene, duplicated);
        d.click("Delete");
        d.click("Apply preview");
        assert_eq!(d.view().design.scene, moved);
        d.click(crate::skin::glyph("undo-2"));
        assert_eq!(d.view().design.scene, duplicated);
        d.click(crate::skin::glyph("redo-2"));
        assert_eq!(d.view().design.scene, moved);
        d.click("Delete");
        d.click("Apply preview");
        assert!(d.view().design.scene.parts.is_empty());
        d.click(crate::skin::glyph("undo-2"));
        assert_eq!(d.view().design.scene, moved);
        Ok(())
    })
}

#[test]
fn imported_part_tools_on_second_plate_preserve_history_and_sources() -> Result<()> {
    isolated(
        "imported_part_tools_on_second_plate_preserve_history_and_sources",
        |home| {
            let mut d = project_with_box();
            let first = d.view().design.scene.clone();
            let path = home.join("Rack.stl");
            std::fs::write(&path, include_bytes!("../../../../fixtures/spice-rack.stl"))?;
            d.app.act("Import on second plate", move |b| {
                let mut design = b.design.clone();
                design.add_plate()?;
                b.draft(design)?;
                b.accept(b.import_on(2, &path, 0.25, Default::default(), &Default::default())?)?;
                b.commit("Import on another plate")?;
                Ok(note("Imported"))
            });
            d.draw(vec![]);
            let original = d.view().design.clone();
            let id = original.scene.parts[0].id.clone();
            assert_eq!(original.plate(), 2);
            d.click("Move");
            d.click("Center on plate");
            d.click("Apply move");
            let [lo, hi] = d.view().objects[0].bounds;
            for i in 0..2 {
                assert!((hi[i] + lo[i] - 256.).abs() < 1e-6);
            }
            d.click("Duplicate");
            d.click("Place copy");
            let copy = d.view().design.scene.parts[1].id.clone();
            assert_eq!(d.view().design.sources[&copy], original.sources[&id]);
            assert!(d.view().design.source(&copy) == original.source(&id));
            d.click("Delete");
            d.click("Apply preview");
            assert!(d.view().design.source(&copy).is_none());
            assert!(d.view().design.source(&id) == original.source(&id));
            d.click(crate::skin::glyph("undo-2"));
            d.click(crate::skin::glyph("undo-2"));
            d.click(crate::skin::glyph("undo-2"));
            assert_eq!(d.view().design.bytes()?, original.bytes()?);
            assert_eq!(d.view().design.plates().next().unwrap(), &first);
            d.replace("100 %", "50");
            d.click("Preview edit");
            d.click("Apply preview");
            let scaled = &d.view().design;
            assert_eq!(scaled.plates().next().unwrap(), &first);
            assert_eq!(scaled.scene.parts[0].placement.scale, 0.5);
            assert_eq!(scaled.scene.parts[0].shape, original.scene.parts[0].shape);
            assert_eq!(scaled.sources, original.sources);
            assert!(scaled.source(&id) == original.source(&id));
            assert_eq!(
                scaled.scene.parts[0]
                    .bounds()
                    .map_err(anyhow::Error::msg)?
                    .size(),
                [27.5, 13.75, 4.]
            );
            d.click(crate::skin::glyph("undo-2"));
            assert_eq!(d.view().design.bytes()?, original.bytes()?);
            d.click(crate::skin::glyph("redo-2"));
            assert_eq!(d.view().design.scene.parts[0].placement.scale, 0.5);
            Ok(())
        },
    )
}

#[test]
fn uniform_scale_updates_physical_sizes_and_round_trips_without_changing_the_recipe() -> Result<()>
{
    isolated(
        "uniform_scale_updates_physical_sizes_and_round_trips_without_changing_the_recipe",
        |_| {
            let mut d = project_with_box();
            let original = d.view().design.scene.parts[0].clone();
            d.replace("100 %", "150");
            d.click("Dimensions");
            assert!(!d.targets.contains_key("Width"));
            assert!(d.targets.contains_key("Scale"));
            d.click("Dimensions");
            for label in ["36 mm", "24 mm", "18 mm"] {
                assert!(d.targets.contains_key(label), "{label}");
            }
            d.click("Preview edit");
            assert_eq!(d.view().design.scene.parts[0], original);
            d.click("Apply preview");
            let scaled = d.view().design.scene.parts[0].clone();
            assert_eq!(scaled.shape, original.shape);
            assert_eq!(scaled.placement.scale, 1.5);
            assert_eq!(
                scaled.bounds().map_err(anyhow::Error::msg)?.size(),
                [36., 24., 18.]
            );
            d.click(crate::skin::glyph("undo-2"));
            assert_eq!(d.view().design.scene.parts[0], original);
            d.click(crate::skin::glyph("redo-2"));
            assert_eq!(d.view().design.scene.parts[0], scaled);
            d.replace("36 mm", "39");
            d.click("Preview edit");
            d.click("Apply preview");
            let resized = &d.view().design.scene.parts[0];
            assert_eq!(resized.placement.scale, 1.5);
            assert_eq!(
                resized.bounds().map_err(anyhow::Error::msg)?.size(),
                [39., 24., 18.]
            );
            d.replace("150 %", "100");
            d.click("Preview edit");
            d.click("Apply preview");
            assert_eq!(
                d.view().design.scene.parts[0]
                    .bounds()
                    .map_err(anyhow::Error::msg)?
                    .size(),
                [26., 16., 12.]
            );
            Ok(())
        },
    )
}

fn conflicting_branches() -> Desktop {
    let mut d = project_with_box();
    d.app.act("Create test branches", |b| {
        b.commit("Base block")?;
        b.project.fork("taller", "main")?;
        b.reload()?;
        let mut branch = b.design.clone();
        branch.scale_part("block", 1.5)?;
        b.draft(branch)?;
        b.commit("Larger block")?;
        b.project.switch("main")?;
        b.reload()?;
        let mut main = b.design.clone();
        main.scale_part("block", 0.75)?;
        b.draft(main)?;
        b.commit("Smaller block")?;
        Ok(note("Two branches ready"))
    });
    d.draw(vec![]);
    d
}

fn history_tools(d: &mut Desktop) {
    d.click("Project history");
    d.click("History tools");
}

#[test]
fn right_click_on_an_inactive_branch_opens_actions_without_switching() -> Result<()> {
    isolated(
        "right_click_on_an_inactive_branch_opens_actions_without_switching",
        |_| {
            let mut d = conflicting_branches();
            let pos = d.targets["taller"];
            let mut events = vec![Event::PointerMoved(pos)];
            events.extend([true, false].map(|pressed| Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Secondary,
                modifiers: Modifiers::NONE,
            }));
            d.draw(events);
            assert!(d.targets.contains_key("Delete branch…"));
            d.click("Merge into main");
            assert!(d.targets.contains_key("Keep main"));
            d.click("Cancel");
            assert_eq!(d.view().branch, "main");
            Ok(())
        },
    )
}

#[test]
fn branch_review_resolution_deletion_and_restore() -> Result<()> {
    isolated("branch_review_resolution_deletion_and_restore", |_| {
        let mut d = conflicting_branches();
        let before = d.view().head.clone();
        history_tools(&mut d);
        d.click("Merge into main");
        assert!(d.targets.contains_key("Keep main"));
        d.click("Use taller");
        d.click("Preview merge");
        d.draw(vec![]);
        assert_eq!(d.view().head, before);
        assert!(d.targets.contains_key("Changes to main"));
        d.click("Cancel");
        assert_eq!(d.view().head, before);
        history_tools(&mut d);
        d.click("Merge into main");
        d.click("Use taller");
        d.click("Preview merge");
        d.draw(vec![]);
        d.click("Merge into main");
        assert_ne!(d.view().head, before);
        assert_eq!(d.view().branch, "main");
        assert_eq!(d.view().design.scene.parts[0].placement.scale, 1.5);
        assert_eq!(d.view().branches, ["main", "taller"]);
        history_tools(&mut d);
        d.click("Delete branch…");
        d.click("Delete taller");
        assert_eq!(d.view().branches, ["main"]);
        history_tools(&mut d);
        d.click("Restore deleted branch");
        d.click("Restore branch");
        assert_eq!(d.view().branches, ["main", "taller"]);
        Ok(())
    })
}

#[test]
fn unmerged_branch_removal_requires_typing_the_exact_name() -> Result<()> {
    isolated(
        "unmerged_branch_removal_requires_typing_the_exact_name",
        |_| {
            let mut d = conflicting_branches();
            history_tools(&mut d);
            d.click("Delete branch…");
            assert!(d
                .targets
                .contains_key("Type the exact branch name to confirm deletion."));
            d.click("Delete taller");
            assert_eq!(d.view().branches, ["main", "taller"]);
            d.replace("Branch name", "other");
            d.click("Delete taller");
            assert_eq!(d.view().branches, ["main", "taller"]);
            d.replace("other", "taller");
            d.click("Delete taller");
            assert_eq!(d.view().branches, ["main"]);
            Ok(())
        },
    )
}

#[test]
fn attach_local_photos() -> Result<()> {
    isolated("attach_local_photos", |home| {
        let paths = [home.join("Front.png"), home.join("Back.png")];
        for path in &paths {
            std::fs::write(path, include_bytes!("../../../../packaging/layerwork.png"))?;
        }
        let mut d = Desktop::new();
        d.replace("Drawer organizer", "Local photos");
        d.click("Create project");
        d.alt(Key::Num3);
        d.click(crate::skin::glyph("paperclip"));
        for scan in [false, true] {
            if scan {
                d.alt(Key::Num2);
                d.click("Scan");
            }
            for label in ["Choose photos", "Phone camera"] {
                assert!(d.targets.keys().any(|s| s.ends_with(label)));
            }
            if cfg!(target_os = "linux") {
                assert!(d.targets.keys().any(|s| s.ends_with("Take photo")));
            }
            for old in ["Attach photo", "Photo path", "Browse photo", "List cameras"] {
                assert!(!d.targets.contains_key(old));
            }
            assert_eq!(d.app.assistant.attachments().count(), 0);
            // Simulate a single native picker reply. The real worker decodes
            // both stills and the modal shows them without another click.
            let paths = paths
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect();
            let (tx, rx) = mpsc::channel();
            d.app.picker = Some(rx);
            assert!(tx.send(Ok((Pick::AiPhoto, paths))).is_ok());
            let deadline = Instant::now() + Duration::from_secs(10);
            while d.app.assistant.attachments().count() < 2 {
                assert!(Instant::now() < deadline, "Photo worker timeout");
                d.draw(vec![]);
            }
            d.draw(vec![]);
            assert_eq!(d.app.assistant.attachments().included()?.len(), 2);
            d.click("Crop");
            assert!(
                d.targets.keys().any(|s| s.ends_with("Done cropping")),
                "scan={scan}, {:?}",
                d.targets.keys()
            );
            d.size = vec2(460., 720.);
            d.draw(vec![]);
            d.draw(vec![]);
            assert!(
                d.targets.keys().any(|s| s.ends_with("Back")),
                "Unable to finish cropping"
            );
            d.size = vec2(1586., 992.);
            d.draw(vec![]);
            d.draw(vec![]);
            d.click("Done cropping");
            assert!(!d.targets.contains_key("Left"));
            d.click("Remove");
            assert_eq!(d.app.assistant.attachments().included()?.len(), 1);
            d.draw(key(Key::Escape, Modifiers::NONE).to_vec());
            assert_eq!(d.app.assistant.media.count(), 1);
        }
        Ok(())
    })
}

#[test]
fn review_new_browser_download() -> Result<()> {
    isolated("review_new_browser_download", |home| {
        let mut d = Desktop::new();
        d.replace("Drawer organizer", "Download handoff");
        d.click("Create project");
        d.alt(Key::Num5);
        let folder = home.join("Downloads");
        std::fs::create_dir_all(&folder)?;
        let fixture = include_bytes!("../../../../fixtures/gallery/snap-in-holder.stl");
        d.app.catalog.simulate_browser_return();
        let path = folder.join("New holder.stl");
        std::fs::write(&path, fixture)?;
        std::fs::File::options()
            .write(true)
            .open(path)?
            .set_modified(std::time::SystemTime::now() + Duration::from_secs(1))?;
        d.draw(vec![]);
        d.click("Refresh downloads");
        let deadline = Instant::now() + Duration::from_secs(10);
        while !d.targets.keys().any(|s| s.ends_with("New holder.stl")) {
            assert!(
                Instant::now() < deadline,
                "Missing recent download among {:?}",
                d.targets.keys()
            );
            d.draw(vec![]);
        }
        d.click("New holder.stl");
        assert!(d.app.preview.is_some());
        assert!(d.view().design.scene.parts.is_empty());
        d.click("Apply preview");
        let design = &d.view().design;
        let record = design.source(&design.scene.parts[0].id).unwrap();
        assert_eq!(record.url, "https://www.thingiverse.com/");
        assert_eq!(record.file_name, "New holder.stl");
        Ok(())
    })
}

#[test]
fn import_local_or_paste_model_link() -> Result<()> {
    isolated("import_local_or_paste_model_link", |home| {
        let mut d = Desktop::new();
        d.replace("Drawer organizer", "Catalog import");
        d.click("Create project");
        d.alt(Key::Num5);
        for tab in ["Local file", "MakerWorld", "Thingiverse"] {
            assert!(d.targets.contains_key(tab), "{:?}", d.targets.keys());
        }
        assert!(!d.targets.contains_key("Examples"));
        let url = "https://www.thingiverse.com/thing:123";
        d.draw(vec![Event::Paste(format!("{url}?tracking=private"))]);
        assert!(d.targets.contains_key(url), "{:?}", d.targets.keys());
        for old in [
            "Creator",
            "License name and version",
            "Attribution",
            "Retrieved (UTC, YYYY-MM-DD)",
        ] {
            assert!(!d.targets.contains_key(old));
        }
        let file = home.join("Holder.stl");
        std::fs::write(
            &file,
            include_bytes!("../../../../fixtures/gallery/snap-in-holder.stl"),
        )?;
        d.app.catalog.choose(file.to_string_lossy().into_owned());
        d.draw(vec![]);
        assert!(!d.targets.contains_key("Millimeters per file unit"));
        d.click("Review import");
        assert!(d.app.preview.is_some());
        assert!(d.view().design.scene.parts.is_empty());
        d.click("Apply preview");
        let design = &d.view().design;
        let source = design.source(&design.scene.parts[0].id).unwrap();
        assert_eq!(source.url, url);
        assert_eq!(source.scale_mm, Some(1.));
        assert!(source.author.is_empty() && source.license.is_empty());
        Ok(())
    })
}

#[test]
fn plate_overview_confirms_populated_removal_and_moves_the_selection() -> Result<()> {
    isolated(
        "plate_overview_confirms_populated_removal_and_moves_the_selection",
        |_| {
            let mut d = Desktop::new();
            d.alt(Key::Num6);
            d.open_legacy_project()?;
            d.click("View all plates");
            d.click("Duplicate");
            assert_eq!(d.view().design.plate(), 3);
            let before = d.view().design.bytes()?;
            d.click("View all plates");
            d.click("Remove");
            d.click("Cancel");
            assert_eq!(d.view().design.bytes()?, before);
            d.click("Remove");
            d.click("Remove plate");
            assert_eq!(d.view().design.plate(), 2);
            d.app.undo_edit();
            d.draw(vec![]);
            assert_eq!(d.view().design.bytes()?, before);
            let id = d.view().design.scene.parts[d.app.selected].id.clone();
            d.click("View all plates");
            d.click("Advanced settings");
            d.click("Move selection to plate 1");
            assert_eq!(d.view().design.plate(), 1);
            assert!(d.view().design.scene.parts.iter().any(|p| p.id == id));
            Ok(())
        },
    )
}

#[test]
fn filament_parent_review_is_explicit_and_can_be_cancelled() -> Result<()> {
    isolated(
        "filament_parent_review_is_explicit_and_can_be_cancelled",
        |_| {
            let mut d = Desktop::new();
            d.alt(Key::Num2);
            d.add_spool("Slate", "#647787");
            d.click("Edit parent");
            d.replace("210 °C", "225");
            d.draw(key(Key::Enter, Modifiers::NONE).to_vec());
            d.click("Review changes");
            let library = crate::materials::open_library(&data_dir()?)?;
            assert_eq!(library.profile_records()?.len(), 1);
            d.click("Cancel");
            assert_eq!(library.profile_records()?.len(), 1);
            d.click("Edit parent");
            d.replace("210 °C", "225");
            d.draw(key(Key::Enter, Modifiers::NONE).to_vec());
            d.click("Review changes");
            d.click("Apply to 1 color");
            assert_eq!(library.profile_records()?.len(), 2);
            Ok(())
        },
    )
}

#[test]
fn collapse_keeps_workspace_state() -> Result<()> {
    isolated("collapse_keeps_workspace_state", |_| {
        let mut d = project_with_box();
        d.click("Duplicate");
        d.click("Place copy");
        d.alt(Key::Num3);
        d.click(crate::skin::glyph("panel-left-open"));
        d.replace("Ask about this plate…", "Hold this draft");
        d.app.camera.set_pan_mode(true);
        let before = d.view().design.scene.clone();
        let selected = d.app.selected;
        assert!(d.targets.contains_key("Project history"));
        d.click(crate::skin::glyph("panel-left-close"));
        assert!(!d.targets.contains_key("Project history"));
        assert!(d.targets.contains_key("Hold this draft"));
        d.click(crate::skin::glyph("panel-right-close"));
        assert!(!d.targets.contains_key("Hold this draft"));
        d.click(crate::skin::glyph("menu"));
        assert!(d.app.rail_collapsed);
        assert!(!d.targets.contains_key("Models"));
        assert!(d.targets.contains_key("Plate 1"));
        d.click(crate::skin::glyph("menu"));
        assert!(d.targets.contains_key("Printers"));
        d.click(crate::skin::glyph("panel-left-open"));
        d.click(crate::skin::glyph("panel-right-open"));
        assert!(d.targets.contains_key("Project history"));
        assert!(d.targets.contains_key("Hold this draft"));
        assert_eq!(d.app.selected, selected);
        assert_eq!(d.view().design.scene, before);
        assert!(d.app.camera.pan_mode());
        assert!(d.view().dirty);
        Ok(())
    })
}

#[test]
fn native_target_only_changes_after_a_successful_export() -> Result<()> {
    isolated(
        "native_target_only_changes_after_a_successful_export",
        |_| {
            let mut d = Desktop::new();
            d.alt(Key::Num6);
            d.open_legacy_project()?;
            assert_eq!(ExportTarget::load(), None);
            d.app.open_export(Some(ExportTarget::Native));
            d.draw(vec![]);
            d.click("Close review");
            assert_eq!(ExportTarget::load(), None);
            d.app.open_export(Some(ExportTarget::Native));
            d.draw(vec![]);
            d.click("Save 3MF · 2 plates");
            assert_eq!(ExportTarget::load(), Some(ExportTarget::Native));
            assert!(d.targets.contains_key("Export history"));
            drop(d);
            let d = Desktop::new();
            assert_eq!(d.app.last_export, Some(ExportTarget::Native));
            Ok(())
        },
    )
}

#[test]
fn direct_checkpoint_honors_the_original_permission_and_undo_preserves_manual_work() -> Result<()> {
    isolated(
        "direct_checkpoint_honors_the_original_permission_and_undo_preserves_manual_work",
        |_| {
            use crate::assistant::Intent;
            let mut d = Desktop::new();
            d.replace("Drawer organizer", "Review draft");
            d.click("Create project");
            let config = crate::platform::config_dir()?;
            std::fs::create_dir_all(&config)?;
            let path = config.join("assistant-permissions.json");
            d.app.act("Stage direct proposal", move |b| {
                let mut design = b.design.clone();
                design.wall_speed = 33.;
                b.draft(design.clone())?;
                let before = b.base()?;
                design.wall_speed = 42.;
                let r = Review::new(b, "Adjust speed", design.clone())?;
                let mut policy = serde_json::json!({"tasks":{
                    "Model edits":{"access":"Execute","route":null},
                    "Conversation":{"access":"Read","route":null}
                }});
                std::fs::write(&path, serde_json::to_vec(&policy)?)?;
                assert!(checkpoints::Saved::stage(b, r, true, Intent::Auto).is_err());
                assert!(before == b.base()?);
                policy["tasks"]["Conversation"]["access"] = "Ask".into();
                std::fs::write(&path, serde_json::to_vec(&policy)?)?;
                let r = Review::new(b, "Adjust speed", design)?;
                let saved = checkpoints::Saved::stage(b, r, true, Intent::Auto)?;
                Ok(Notice {
                    saved_edit: Some(saved),
                    ..Default::default()
                })
            });
            d.draw(vec![]);
            assert_eq!(d.view().design.wall_speed, 42.);
            let applied = d.view().head.clone();
            d.click("Undo direct edit");
            assert_eq!(d.view().design.wall_speed, 33.);
            assert_ne!(applied, d.view().head);
            assert_eq!(d.view().branches, ["main"]);
            Ok(())
        },
    )
}

#[test]
fn choosing_a_reusable_rack_needs_separate_confirmation() -> Result<()> {
    isolated(
        "choosing_a_reusable_rack_needs_separate_confirmation",
        |_| {
            let mut d = Desktop::new();
            d.replace("Drawer organizer", "Sample tray");
            d.click("Create project");
            d.alt(Key::Num3);
            d.replace("Ask about this plate…", "Make a six-jar rack");
            let original = d.view().base.clone();
            let send = crate::skin::glyph("send");
            d.click(send);
            d.click("Cancel");
            assert!(d.view().base == original);
            assert!(d.app.preview.is_none());
            d.click(send);
            d.click("Import parts");
            assert!(d.view().base == original);
            assert!(d.app.preview.is_some());
            d.click("Discard");
            assert!(d.view().base == original);
            d.alt(Key::Num3);
            d.click(send);
            d.click("Import parts");
            d.click("Apply preview");
            let part = &d.view().design.scene.parts[0];
            assert_eq!(
                d.view().design.source(&part.id).unwrap().author,
                "Layerwork contributors"
            );
            Ok(())
        },
    )
}

#[test]
fn decline_reuse_continues_with_the_original_request() -> Result<()> {
    isolated("decline_reuse_continues_with_the_original_request", |_| {
        use serde_json::{json, Value};
        let mut d = Desktop::new();
        d.replace("Drawer organizer", "Another tray");
        d.click("Create project");
        d.alt(Key::Num3);
        let (tx, rx) = mpsc::channel();
        d.app.assistant.fixture(move |body, photos| {
            assert!(photos.is_empty());
            let request:Value = serde_json::from_str(body)?;
            tx.send(request["request"].clone())?;
            Ok(json!({"request_id":request["request_id"],"source_sha256":request["source_sha256"],"rationale":"Check dimensions","assumptions":[],"operations":[],"affected_ids":[]}).to_string())
        });
        d.draw(vec![]);
        let original = d.view().base.clone();
        let prompt = "Make me a six-jar rack";
        d.replace("Ask about this plate…", prompt);
        d.click(crate::skin::glyph("send"));
        assert!(rx.try_recv().is_err());
        d.click("Start from scratch");
        assert_eq!(rx.recv_timeout(Duration::from_secs(5))?, prompt);
        assert!(d.view().base == original);
        assert!(d.view().design.scene.parts.is_empty());
        Ok(())
    })
}
