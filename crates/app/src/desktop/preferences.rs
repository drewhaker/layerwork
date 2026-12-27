//! Local defaults. No account data, prompts, or authorization is persisted here.
use super::*;
use crate::document::PrinterSetups;
pub(super) use crate::platform::config_dir;
use crate::platform::home;
use anyhow::ensure;
use serde::{Deserialize, Serialize};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::{fs, io::Write};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub(super) enum Units {
    #[default]
    Millimeters,
    Inches,
}

impl Units {
    fn metric(&self) -> bool {
        *self == Self::Millimeters
    }

    pub(super) fn scale(self) -> f64 {
        match self {
            Self::Millimeters => 1.,
            Self::Inches => 25.4,
        }
    }

    pub(super) fn input(self, mm: &mut f64) -> egui::DragValue<'_> {
        egui::DragValue::from_get_set(move |edit| {
            if let Some(value) = edit {
                *mm = value * self.scale();
            }
            *mm / self.scale()
        })
        .speed(0.1 / self.scale())
        .suffix(format!(" {}", self.symbol()))
    }

    pub(super) fn symbol(self) -> &'static str {
        match self {
            Self::Millimeters => "mm",
            Self::Inches => "in",
        }
    }
}

fn enabled(value: &bool) -> bool {
    *value
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Defaults {
    pub directory: String,
    #[serde(skip_serializing_if = "research::Rules::is_default")]
    pub web: research::Rules,
    #[serde(skip_serializing_if = "enabled")]
    pub autosave: bool,
    #[serde(skip_serializing_if = "enabled")]
    pub brainstorm: bool,
    /// Fraction of this computer's physical RAM, in hundredths of a percent.
    /// None uses the per-device automatic allowance.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub geometry_memory_bps: Option<u16>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub restore_last_project: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub sidebar_collapsed: bool,
    #[serde(skip_serializing_if = "Units::metric")]
    pub units: Units,
    // Recovered copies have independent export histories. Keep former
    // roots for discovery when the default project directory changes.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub previous_locations: Vec<PathBuf>,
    pub printer: Printer,
    #[serde(skip_serializing_if = "crate::document::printers::Library::is_empty")]
    pub machines: crate::document::printers::Library,
    #[serde(skip_serializing_if = "PrinterSetups::is_default")]
    pub hardware: PrinterSetups,
    // An older window saving one setting must not erase newer preferences.
    #[serde(flatten, deserialize_with = "extra_settings")]
    pub extra: BTreeMap<String, serde_json::Value>,
}

// Preserve fields from newer builds but retire the old pre-send switch.
fn extra_settings<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<BTreeMap<String, serde_json::Value>, D::Error> {
    let mut extra = BTreeMap::deserialize(deserializer)?;
    extra.remove("profiles");
    Ok(extra)
}

impl Default for Defaults {
    fn default() -> Self {
        Self {
            directory: "~/Documents/Layerwork".into(),
            web: Default::default(),
            previous_locations: Vec::new(),
            autosave: true,
            brainstorm: true,
            geometry_memory_bps: None,
            restore_last_project: false,
            sidebar_collapsed: false,
            units: Units::default(),
            printer: Printer::A1,
            machines: Default::default(),
            hardware: PrinterSetups::default(),
            extra: BTreeMap::new(),
        }
    }
}

// The settings file itself is replaced by rename. Retain the Linux
// directory lock for compatibility with older running windows.
fn settings_lock(parent: &Path) -> std::io::Result<fs::File> {
    #[cfg(unix)]
    {
        fs::File::open(parent)
    }
    #[cfg(windows)]
    {
        layerwork_fs::open_lock(&parent.join("settings.lock"))
    }
}

pub(super) fn write_config(file: &Path, bytes: &[u8]) -> Result<()> {
    let parent = file.parent().context("No settings folder")?;
    fs::create_dir_all(parent)?;
    let staging = parent.join(format!(".settings-{}.tmp", uuid::Uuid::new_v4()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut output = options.open(&staging)?;
    let result = (|| -> Result<()> {
        output.write_all(bytes)?;
        output.sync_all()?;
        fs::rename(&staging, file)?;
        layerwork_fs::sync_directory(parent)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(staging);
    }
    result
}

impl Defaults {
    pub(super) fn directory(&self) -> Result<PathBuf> {
        let text = self.directory.trim();
        ensure!(
            !text.chars().any(char::is_control),
            "Use a printable project location"
        );
        let path = Path::new(text);
        let path = if let Ok(rest) = path.strip_prefix("~") {
            home()?.join(rest)
        } else {
            path.to_owned()
        };
        ensure!(
            path.is_absolute(),
            "Use an absolute location or begin with ~/"
        );
        Ok(path)
    }

    pub(super) fn load() -> Result<Self> {
        Self::read(&config_dir()?.join("settings.json"))
    }
    fn read(file: &Path) -> Result<Self> {
        match fs::read(file) {
            Ok(data) => {
                let settings: Self = serde_json::from_slice(&data)?;
                settings
                    .hardware
                    .validate()
                    .map_err(<serde_json::Error as serde::de::Error>::custom)?;
                settings.machines.validate()?;
                Ok(settings)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }
    pub(super) fn save(&mut self, previous: &Self) -> Result<()> {
        self.save_to(previous, &config_dir()?.join("settings.json"))
    }
    pub(super) fn save_to(&mut self, previous: &Self, file: &Path) -> Result<()> {
        // Avoid waiting on another desktop window on the UI thread.
        let parent = file.parent().context("No settings folder")?;
        fs::create_dir_all(parent)?;
        let lock = settings_lock(parent)?;
        lock.try_lock()
            .context("Could not lock settings. Try again")?;

        // Start with the latest saved defaults and apply only this window's
        // edits. Keep a damaged file repairable via an explicit Settings save.
        let mut next = if file.try_exists()? {
            match Self::read(file) {
                Ok(saved) => saved,
                Err(e) if e.is::<serde_json::Error>() => {
                    let backup = parent.join(format!("settings-{}.json.bak", uuid::Uuid::new_v4()));
                    write_config(&backup, &fs::read(file)?)
                        .context("Could not preserve the unreadable settings file")?;
                    previous.clone()
                }
                Err(e) => return Err(e),
            }
        } else {
            previous.clone()
        };
        let old = next.directory();
        if self.directory != previous.directory {
            next.directory.clone_from(&self.directory);
        }
        if self.brainstorm != previous.brainstorm {
            next.brainstorm = self.brainstorm;
        }
        if self.geometry_memory_bps != previous.geometry_memory_bps {
            next.geometry_memory_bps = self.geometry_memory_bps;
        }
        if self.autosave != previous.autosave {
            next.autosave = self.autosave;
        }
        if self.restore_last_project != previous.restore_last_project {
            next.restore_last_project = self.restore_last_project;
        }
        if self.sidebar_collapsed != previous.sidebar_collapsed {
            next.sidebar_collapsed = self.sidebar_collapsed;
        }
        if self.web != previous.web {
            next.web.clone_from(&self.web);
        }
        if self.units != previous.units {
            next.units = self.units;
        }
        if self.printer != previous.printer {
            next.printer = self.printer;
        }
        for printer in Printer::ALL {
            let old = previous.hardware.get(printer);
            let edited = self.hardware.get(printer);
            let saved = next.hardware.get_mut(printer);
            if edited.nozzle != old.nozzle {
                saved.nozzle = edited.nozzle;
            }
            if edited.surface != old.surface {
                saved.surface = edited.surface;
            }
        }
        if self.machines != previous.machines {
            ensure!(
                next.machines == previous.machines,
                "The printer library changed in another window. Reload before saving."
            );
            next.machines.clone_from(&self.machines);
        }
        next.machines.validate()?;
        if let Some(machine) = next
            .machines
            .preferred
            .as_ref()
            .and_then(|id| next.machines.active(id))
        {
            if self.machines.preferred != previous.machines.preferred
                || self.machines != previous.machines
                    && previous.machines.active(&machine.id) != Some(machine)
            {
                next.printer = machine.model;
                *next.hardware.get_mut(machine.model) = machine.hardware;
            } else if next.printer != machine.model
                || next.hardware.get(machine.model) != machine.hardware
            {
                // Explicitly choosing a model preset replaces the instance default.
                next.machines.preferred = None;
            }
        }
        let current = next.directory()?;
        let active = current.canonicalize().unwrap_or(current);
        for path in [previous.directory(), old].into_iter().flatten() {
            let root = path.canonicalize().unwrap_or(path);
            if root != active && !next.previous_locations.contains(&root) {
                next.previous_locations.push(root);
            }
        }
        next.previous_locations.retain(|p| p != &active);
        next.write(file)?;
        // Release explicitly: a concurrent Git child may briefly retain a
        // duplicate descriptor across fork, until it runs exec.
        let _ = lock.unlock();
        *self = next;
        Ok(())
    }
    fn write(&self, file: &Path) -> Result<()> {
        self.web.validate()?;
        self.hardware.validate()?;
        projects::managed::check_location(&self.directory()?)?;
        write_config(file, &serde_json::to_vec_pretty(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_hardware_defaults_merge_across_windows_and_reject_unsupported_combinations(
    ) -> Result<()> {
        use layerwork_domain::{BuildSurface, Nozzle};
        let tmp = crate::desktop::temporary_root()?;
        let file = tmp.path().join("settings.json");
        let previous = Defaults {
            directory: tmp.path().join("Projects").display().to_string(),
            ..Defaults::default()
        };
        let mut first = previous.clone();
        first.hardware.a1.nozzle = Nozzle::Mm08;
        first.hardware.a1_mini.surface = BuildSurface::Smooth;
        first.save_to(&previous, &file)?;
        let mut second = previous.clone();
        second.hardware.a1.surface = BuildSurface::Engineering;
        second.hardware.a1_mini.nozzle = Nozzle::Mm02;
        second.save_to(&previous, &file)?;
        let saved = Defaults::read(&file)?;
        assert_eq!(saved.hardware.a1.nozzle, Nozzle::Mm08);
        assert_eq!(saved.hardware.a1.surface, BuildSurface::Engineering);
        assert_eq!(saved.hardware.a1_mini.nozzle, Nozzle::Mm02);
        assert_eq!(saved.hardware.a1_mini.surface, BuildSurface::Smooth);
        second.hardware.a1_mini.surface = BuildSurface::Engineering;
        assert!(second.save_to(&saved, &file).is_err());
        assert_eq!(Defaults::read(&file)?, saved);
        Ok(())
    }

    #[test]
    fn a_second_window_cannot_replace_an_updated_machine_library() -> Result<()> {
        use crate::document::printers::Instance;
        let home = crate::desktop::temporary_root()?;
        let config = home.path().join("config/settings.json");
        let old = Defaults {
            directory: home.path().join("Projects").display().to_string(),
            ..Defaults::default()
        };
        let mut a = old.clone();
        let m = Instance::new(Printer::PrusaMk4S, Default::default());
        a.machines.put(m.clone())?;
        a.machines.preferred = Some(m.id.clone());
        a.save_to(&old, &config)?;
        assert_eq!(a.printer, m.model);
        let mut stale = old.clone();
        stale.machines.put(m.duplicate())?;
        assert!(stale.save_to(&old, &config).is_err());
        assert_eq!(Defaults::read(&config)?, a);
        let bench = Bench::create_with_machine(
            &a.directory()?.join("Fixture"),
            false,
            a.printer,
            a.hardware,
            a.machines.default_for(a.printer).cloned(),
            home.path(),
        )?;
        assert_eq!(bench.design.instances[&m.model], m);
        assert!(bench.project.draft()?.is_none());
        Ok(())
    }

    #[test]
    fn legacy_sharing_choice_is_ignored_without_losing_project_location() -> Result<()> {
        let old = r#"{"directory":"~/Projects","profiles":false}"#;
        let settings: Defaults = serde_json::from_str(old)?;
        assert_eq!(settings.directory, "~/Projects");
        assert!(serde_json::to_value(settings)?.get("profiles").is_none());
        Ok(())
    }

    #[test]
    fn updating_an_older_settings_file_keeps_unknown_fields_and_defaults_missing_ones() -> Result<()>
    {
        let tmp = crate::desktop::temporary_root()?;
        let file = tmp.path().join("settings.json");
        let projects = tmp.path().join("My projects");
        let mut json = serde_json::json!({"directory": projects, "printer": "A1Mini"});
        fs::write(&file, serde_json::to_vec(&json)?)?;
        let previous = Defaults::read(&file)?;
        assert_eq!(previous.printer, Printer::A1Mini);
        assert!(previous.extra.is_empty());
        assert!(previous.previous_locations.is_empty());

        // A newer window adds a field while this one is still open.
        json["view"] = serde_json::json!({"zoom": 2, "panels": ["left", "right"]});
        fs::write(&file, serde_json::to_vec(&json)?)?;
        let mut edited = previous.clone();
        edited.printer = Printer::A1;
        edited.save_to(&previous, &file)?;
        json["printer"] = "A1".into();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&fs::read(&file)?)?,
            json
        );
        assert_eq!(Defaults::read(&file)?, edited);
        Ok(())
    }

    #[test]
    fn repairing_unreadable_settings_preserves_the_original_bytes() -> Result<()> {
        let tmp = crate::desktop::temporary_root()?;
        let file = tmp.path().join("settings.json");
        let original = br#"{"printer":"future printer","profiles":true}"#;
        fs::write(&file, original)?;
        assert!(Defaults::read(&file).is_err());
        assert_eq!(fs::read(&file)?, original);
        let previous = Defaults {
            directory: tmp.path().join("Projects").display().to_string(),
            ..Default::default()
        };
        let mut edited = previous.clone();
        edited.printer = Printer::A1Mini;
        edited.save_to(&previous, &file)?;
        assert_eq!(Defaults::read(&file)?, edited);
        let backups: Vec<_> = fs::read_dir(tmp.path())?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|ext| ext == "bak"))
            .collect();
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read(&backups[0])?, original);
        Ok(())
    }

    #[test]
    fn local_defaults_roundtrip_and_apply_to_the_initial_checkpoint() -> Result<()> {
        let home = crate::desktop::temporary_root()?;
        let config = home.path().join("config/settings.json");
        let mut defaults = Defaults::read(&config)?;
        defaults.directory = home.path().join("Projects").display().to_string();
        defaults.printer = Printer::A1Mini;
        defaults.write(&config)?;
        assert_eq!(defaults, Defaults::read(&config)?);
        assert_eq!(fs::read_dir(defaults.directory()?)?.count(), 0);
        let path = defaults.directory()?.join("Drawer organizer");
        let bench = Bench::create_on(&path, false, defaults.printer, home.path())?;
        assert_eq!(bench.design.scene.printer, Printer::A1Mini);
        assert_eq!(bench.project.name(), "Drawer organizer");
        assert!(bench.project.draft()?.is_none());
        drop(bench);
        assert_eq!(
            Bench::open(&path, home.path())?.design.scene.printer,
            Printer::A1Mini
        );
        let invalid = Defaults {
            directory: "relative".into(),
            ..defaults.clone()
        };
        assert!(invalid.write(&config).is_err());
        assert_eq!(defaults, Defaults::read(&config)?);
        Ok(())
    }

    #[test]
    fn memory_preference_merges_across_windows_and_returns_to_automatic() -> Result<()> {
        let dir = crate::desktop::temporary_root()?;
        let file = dir.path().join("settings.json");
        let old = Defaults {
            directory: dir.path().join("Projects").display().to_string(),
            ..Default::default()
        };
        old.write(&file)?;
        assert!(!fs::read_to_string(&file)?.contains("geometry_memory"));
        assert!(Defaults::read(&file)?.geometry_memory_bps.is_none());
        let mut custom = old.clone();
        custom.geometry_memory_bps = Some(10_000);
        custom.save_to(&old, &file)?;
        let mut other = old.clone();
        other.autosave = false;
        other.save_to(&old, &file)?;
        assert_eq!(Defaults::read(&file)?.geometry_memory_bps, Some(10_000));
        let mut reset = custom.clone();
        reset.geometry_memory_bps = None;
        reset.save_to(&custom, &file)?;
        let saved = Defaults::read(&file)?;
        assert_eq!(saved.geometry_memory_bps, None);
        assert!(!saved.autosave);
        Ok(())
    }

    #[test]
    fn concurrent_settings_save_fails_cleanly_and_can_be_retried() -> Result<()> {
        let tmp = crate::desktop::temporary_root()?;
        let config = tmp.path().join("settings.json");
        let defaults = Defaults {
            directory: tmp.path().join("Projects").display().to_string(),
            ..Default::default()
        };
        defaults.write(&config)?;
        let mut edit = defaults.clone();
        edit.printer = Printer::A1Mini;
        let lock = settings_lock(tmp.path())?;
        lock.try_lock()?;
        assert!(edit.save_to(&defaults, &config).is_err());
        assert_eq!(Defaults::read(&config)?, defaults);
        lock.unlock()?;
        edit.save_to(&defaults, &config)?;
        assert_eq!(Defaults::read(&config)?.printer, Printer::A1Mini);
        Ok(())
    }

    #[test]
    fn save_rejects_unusable_locations_without_touching_other_projects() -> Result<()> {
        #[cfg(unix)]
        use std::os::unix::fs::symlink;
        let t = crate::desktop::temporary_root()?;
        let config = t.path().join("config/settings.json");
        let good = t.path().join("Projects");
        let defaults = Defaults {
            directory: good.display().to_string(),
            ..Default::default()
        };
        defaults.write(&config)?;
        let b =
            projects::managed::create(&good, "Tray", Printer::A1, false, &t.path().join("data"))?;
        let head = b.project.head()?;
        let project = b.project.root();
        #[cfg(unix)]
        let alias = t.path().join("alias");
        #[cfg(unix)]
        symlink(project.join("models"), &alias)?;
        #[cfg(unix)]
        let missing = t.path().join("dangling");
        #[cfg(unix)]
        symlink(t.path().join("missing"), &missing)?;
        let occupied = good.join("occupied");
        fs::write(&occupied, b"preserve")?;
        for location in [
            project.to_owned(),
            project.join(".git"),
            project.join("models/subfolder"),
            #[cfg(unix)]
            alias.join("via-link"),
            #[cfg(unix)]
            missing,
            occupied.join("child"),
            occupied.clone(),
            good.join("absent/../Tray/inner"),
        ] {
            let bad = Defaults {
                directory: location.display().to_string(),
                ..defaults.clone()
            };
            assert!(bad.write(&config).is_err(), "{}", location.display());
            assert_eq!(defaults, Defaults::read(&config)?);
            assert!(
                projects::managed::create(&location, "Nested", Printer::A1, false, &b.data)
                    .is_err()
            );
        }
        assert_eq!(fs::read(occupied)?, b"preserve");
        assert!(!t.path().join("missing").exists());
        assert!(!good.join("absent").exists());
        assert!(!project.join("models/subfolder").exists());
        assert!(!project.join("models/via-link").exists());
        assert!(!project.join("inner").exists());
        assert_eq!(b.project.head()?, head);
        assert_eq!(b.lib.recent_projects()?.len(), 1);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn settings_checks_directory_writability_and_leaves_no_probe() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let t = crate::desktop::temporary_root()?;
        let config = t.path().join("config/settings.json");
        let folder = t.path().join("Projects");
        fs::create_dir(&folder)?;
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o500))?;
        let defaults = Defaults {
            directory: folder.display().to_string(),
            ..Default::default()
        };
        let saved = defaults.write(&config);
        // A privileged test runner may be able to create a folder here.
        if fs::create_dir(folder.join("check")).is_err() {
            assert!(saved.is_err());
            assert!(!config.exists());
        } else {
            fs::remove_dir(folder.join("check"))?;
        }
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o700))?;
        defaults.write(&config)?;
        assert_eq!(fs::read_dir(folder)?.count(), 0);
        Ok(())
    }
}
