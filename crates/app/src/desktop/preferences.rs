//! Local defaults. No account data, prompts, or authorization is persisted here.
use super::*;
use anyhow::ensure;
use serde::{Deserialize, Serialize};
use std::{env, fs, io::Write};

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Defaults {
    pub directory: String,
    pub printer: Printer,
    pub profiles: bool,
}

impl Default for Defaults {
    fn default() -> Self {
        Self {
            directory: "~/Documents/Layerwork".into(),
            printer: Printer::A1,
            profiles: false,
        }
    }
}

fn home() -> Result<PathBuf> {
    env::var_os("HOME")
        .map(PathBuf::from)
        .context("Set HOME or choose an absolute directory")
}

fn location() -> Result<PathBuf> {
    let root = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(Ok)
        .unwrap_or_else(|| home().map(|p| p.join(".config")))?;
    Ok(root.join("layerwork/settings.json"))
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
        ensure!(path.is_absolute(), "Use a location beginning with / or ~/");
        Ok(path)
    }

    pub(super) fn project(&self, name: &str) -> Result<PathBuf> {
        let name = name.trim();
        ensure!(
            !name.is_empty()
                && name.len() <= 255
                && !name.chars().any(char::is_control)
                && !name.contains(['/', '\\'])
                && !matches!(name, "." | ".." | ".git"),
            "Choose a project name without folder separators"
        );
        Ok(self.directory()?.join(name))
    }

    pub(super) fn load() -> Result<Self> {
        Self::read(&location()?)
    }
    fn read(file: &Path) -> Result<Self> {
        match fs::read(file) {
            Ok(data) => Ok(serde_json::from_slice(&data)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }
    pub(super) fn save(&self) -> Result<()> {
        self.write(&location()?)
    }
    fn write(&self, file: &Path) -> Result<()> {
        let base = self.directory()?;
        ensure!(
            !base.exists() || base.is_dir(),
            "Project location must be a directory"
        );
        let parent = file.parent().context("No settings folder")?;
        fs::create_dir_all(parent)?;
        let staging = parent.join(format!(".settings-{}.tmp", uuid::Uuid::new_v4()));
        let mut output = fs::File::create_new(&staging)?;
        let result = (|| -> Result<()> {
            output.write_all(&serde_json::to_vec_pretty(self)?)?;
            output.sync_all()?;
            fs::rename(&staging, file)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(staging);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_defaults_roundtrip_and_apply_to_the_initial_checkpoint() -> Result<()> {
        let home = tempfile::tempdir()?;
        let config = home.path().join("config/settings.json");
        let mut defaults = Defaults::read(&config)?;
        assert!(!defaults.profiles);
        defaults.directory = home.path().join("Projects").display().to_string();
        defaults.printer = Printer::A1Mini;
        defaults.profiles = true;
        defaults.write(&config)?;
        assert_eq!(defaults, Defaults::read(&config)?);
        for name in [
            "", "  ", "..", ".", ".git", "/root", "a/b", "a\\b", "one\ntwo",
        ] {
            assert!(defaults.project(name).is_err(), "{name}");
        }
        let path = defaults.project(" Drawer organizer ")?;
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
}
