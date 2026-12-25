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

/// Launch a known catalog search or an existing local export directory
/// without interpolating a user path into a shell command.
pub(crate) fn open(target: &std::ffi::OsStr) -> Result<()> {
    #[cfg(unix)]
    {
        let status = opener(target)
            .status()
            .context("Cannot launch the default desktop application")?;
        anyhow::ensure!(status.success(), "Set a default application and try again");
    }
    #[cfg(windows)]
    {
        use std::{os::windows::ffi::OsStrExt, ptr};
        use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
        let mut value: Vec<u16> = target.encode_wide().collect();
        anyhow::ensure!(!value.contains(&0), "Invalid launch path");
        value.push(0);
        // SAFETY: value is NUL-terminated and alive for the duration of the
        // synchronous call. The other arguments use ShellExecute defaults.
        let result = unsafe {
            ShellExecuteW(
                ptr::null_mut(),
                ptr::null(),
                value.as_ptr(),
                ptr::null(),
                ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        anyhow::ensure!(result as isize > 32, "Cannot open this address or folder");
    }
    Ok(())
}

#[cfg(unix)]
fn opener(target: &std::ffi::OsStr) -> std::process::Command {
    use std::process::{Command, Stdio};
    #[cfg(target_os = "macos")]
    let mut command = Command::new("/usr/bin/open");
    #[cfg(not(target_os = "macos"))]
    let mut command = {
        let mut cmd = Command::new("/usr/bin/gio");
        cmd.arg("open");
        cmd
    };
    command
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

#[cfg(all(test, unix))]
#[test]
fn a_folder_is_one_native_argument() {
    let folder = std::ffi::OsStr::new("/tmp/Projects/Sample & copy ($1)");
    let cmd = opener(folder);
    let args: Vec<_> = cmd.get_args().collect();
    #[cfg(target_os = "macos")]
    {
        assert_eq!(cmd.get_program(), "/usr/bin/open");
        assert_eq!(args, [folder]);
    }
    #[cfg(not(target_os = "macos"))]
    {
        assert_eq!(cmd.get_program(), "/usr/bin/gio");
        assert_eq!(args, [std::ffi::OsStr::new("open"), folder]);
    }
}
