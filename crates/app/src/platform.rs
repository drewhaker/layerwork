//! Locations for app-owned data. The project directory is a separate user preference.
//! Explicit XDG paths are supported on every platform for isolated, portable profiles.
use anyhow::{Context, Result};
use std::{env, path::PathBuf};

fn absolute(key: &str) -> Option<PathBuf> {
    env::var_os(key)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

pub(crate) fn home() -> Result<PathBuf> {
    #[cfg(windows)]
    let root = absolute("USERPROFILE").or_else(|| absolute("HOME"));
    #[cfg(unix)]
    let root = absolute("HOME");
    root.context("A user home folder is required. Choose an absolute project location.")
}

fn directory(config: bool) -> Result<PathBuf> {
    let key = if config {
        "XDG_CONFIG_HOME"
    } else {
        "XDG_DATA_HOME"
    };
    if let Some(root) = absolute(key) {
        return Ok(root.join("layerwork"));
    }
    #[cfg(windows)]
    {
        let key = if config { "APPDATA" } else { "LOCALAPPDATA" };
        let root = absolute(key).with_context(|| format!("Set {key} to an absolute folder"))?;
        Ok(root.join("Layerwork"))
    }
    #[cfg(target_os = "macos")]
    {
        Ok(home()?.join("Library/Application Support/Layerwork"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Ok(home()?.join(if config {
            ".config/layerwork"
        } else {
            ".local/share/layerwork"
        }))
    }
}

pub(crate) fn config_dir() -> Result<PathBuf> {
    directory(true)
}

pub(crate) fn data_dir() -> Result<PathBuf> {
    directory(false)
}
