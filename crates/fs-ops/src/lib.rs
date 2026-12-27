//! Atomic publication and regular-file checks for managed local data.
//! A failed rename never falls back to a check followed by a replacing move.
use std::{
    borrow::Cow,
    ffi::OsStr,
    fs::{File, Metadata, OpenOptions},
    io,
    path::Path,
    process::Command,
};

mod lock;
pub use lock::EditorLock;
mod memory;
pub use memory::physical_memory_bytes;
mod paths;
pub use paths::{decode_path, encode_path};
#[cfg(windows)]
mod windows;

/// A background CLI tool such as Git must not open a new console window
/// for each editor operation when started from a Windows GUI application.
pub fn console_command(program: impl AsRef<OsStr>) -> Command {
    let command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        let mut command = command;
        command.creation_flags(CREATE_NO_WINDOW);
        command
    }
    #[cfg(unix)]
    {
        command
    }
}

/// Publish within one filesystem. Even an empty destination directory or
/// dangling link must survive a collision between two processes.
pub fn rename_noreplace(source: &Path, destination: &Path) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        use rustix::fs::{renameat_with, RenameFlags, CWD};
        renameat_with(CWD, source, CWD, destination, RenameFlags::NOREPLACE)?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        let from = CString::new(source.as_os_str().as_bytes())?;
        let to = CString::new(destination.as_os_str().as_bytes())?;
        // SAFETY: Both C strings remain valid until renamex_np returns.
        if unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) } == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
    #[cfg(windows)]
    {
        windows::rename_noreplace(source, destination)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = (source, destination);
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// The file contents must already have been synced. On Windows there is no
/// POSIX directory fsync, so publication requests a write-through move.
pub fn sync_directory(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        File::open(dir)?.sync_all()
    }
    #[cfg(windows)]
    {
        if dir.metadata()?.is_dir() {
            Ok(())
        } else {
            Err(io::ErrorKind::NotADirectory.into())
        }
    }
}

fn plain(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        // This also excludes junctions and mount points.
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
    }
    #[cfg(unix)]
    {
        !meta.is_symlink()
    }
}

pub fn is_plain_dir(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|m| m.is_dir() && plain(&m))
}

pub fn is_plain_file(path: &Path) -> bool {
    #[cfg(windows)]
    if windows::validate_local_name(path).is_err() {
        return false;
    }
    path.symlink_metadata()
        .is_ok_and(|m| m.is_file() && plain(&m))
}

fn checked_open(path: &Path, create_lock: bool) -> io::Result<File> {
    #[cfg(windows)]
    windows::validate_local_name(path)?;
    let invalid = || io::Error::new(io::ErrorKind::InvalidInput, "Expected a regular local file");
    match path.symlink_metadata() {
        Ok(m) if m.is_file() && plain(&m) => {}
        Ok(_) => return Err(invalid()),
        Err(err) if create_lock && err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(err),
    }
    let mut options = OpenOptions::new();
    options.read(true);
    if create_lock {
        options.create(true).truncate(false).write(true);
    }
    #[cfg(unix)]
    {
        use rustix::fs::OFlags;
        use std::os::unix::fs::OpenOptionsExt;
        // A FIFO swapped into place after the initial inspection cannot block.
        options.custom_flags((OFlags::NONBLOCK | OFlags::NOFOLLOW).bits() as i32);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || !plain(&meta) {
        return Err(invalid());
    }
    Ok(file)
}

pub fn open_regular(path: &Path) -> io::Result<File> {
    checked_open(path, false)
}

/// Open or create a lock file without truncating an existing file.
pub fn open_lock(path: &Path) -> io::Result<File> {
    checked_open(path, true)
}

/// Compare file identity, not path spelling or timestamps. The caller keeps
/// its lock descriptor alive through the subsequent move.
pub fn same_file(held: &File, path: &Path) -> io::Result<bool> {
    let current = open_regular(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let identity = |m: Metadata| (m.dev(), m.ino());
        Ok(identity(held.metadata()?) == identity(current.metadata()?))
    }
    #[cfg(windows)]
    {
        Ok(windows::identity(held)? == windows::identity(&current)?)
    }
}

/// Convert conventional Windows drive and UNC paths from canonicalize() for
/// external programs that do not understand the Win32 verbatim prefix.
pub fn command_path(path: &Path) -> Cow<'_, Path> {
    #[cfg(windows)]
    {
        windows::command_path(path)
    }
    #[cfg(unix)]
    {
        Cow::Borrowed(path)
    }
}

/// Check one managed filename, including Windows device names with arbitrary
/// extensions. Titles shown in the UI do not need these restrictions.
pub fn valid_windows_filename(name: &str) -> bool {
    if name.is_empty()
        || name.ends_with([' ', '.'])
        || name.encode_utf16().count() > 255
        || name
            .chars()
            .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
    {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return false;
    }
    !["COM", "LPT"].iter().any(|prefix| {
        stem.strip_prefix(prefix).is_some_and(|tail| {
            matches!(
                tail,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}
