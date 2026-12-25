use super::*;

/// Exclusive local editor guard. Moving a managed project must neither release
/// the guard nor prevent the move itself. Match by file identity so a reopened
/// copy of the project with the same metadata can be edited independently.
pub struct EditorLock {
    #[cfg(unix)]
    file: File,
    #[cfg(windows)]
    identity: (u64, [u8; 16]),
    #[cfg(windows)]
    _guard: std::os::windows::io::OwnedHandle,
}

impl EditorLock {
    pub fn acquire(path: &Path) -> io::Result<Self> {
        let file = open_lock(path)?;
        #[cfg(unix)]
        {
            file.try_lock()?;
            Ok(Self { file })
        }
        #[cfg(windows)]
        {
            let identity = windows::identity(&file)?;
            let guard = reserve(identity)?;
            Ok(Self {
                identity,
                _guard: guard,
            })
        }
    }

    pub fn matches(&self, path: &Path) -> io::Result<bool> {
        #[cfg(unix)]
        {
            same_file(&self.file, path)
        }
        #[cfg(windows)]
        {
            Ok(self.identity == windows::identity(&open_regular(path)?)?)
        }
    }
}

#[cfg(unix)]
impl Drop for EditorLock {
    fn drop(&mut self) {
        // Do not wait for a concurrent child process to release a forked
        // descriptor when it execs.
        let _ = self.file.unlock();
    }
}

#[cfg(windows)]
fn reserve((volume, id): (u64, [u8; 16])) -> io::Result<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{
        Foundation::{GetLastError, ERROR_ALREADY_EXISTS},
        System::Threading::CreateMutexW,
    };

    // An open descendant can prevent a Windows directory move. Reserve the
    // lock file's identity across local sessions without keeping it open.
    // The existence of this kernel object is the reservation. We don't take
    // thread ownership, so the guard can be dropped from another thread and
    // the final handle also disappears if a process exits unexpectedly.
    let name = format!(
        r"Global\LayerworkEditor-{volume:016x}-{:032x}",
        u128::from_le_bytes(id)
    );
    let name: Vec<_> = name.encode_utf16().chain([0]).collect();
    // SAFETY: The name is NUL-terminated and lives through the call. Default
    // security makes the returned handle non-inheritable.
    let raw = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: Read the current thread's last error immediately after creating
    // the mutex. This valid handle is owned and closed exactly once.
    let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    let guard = unsafe { OwnedHandle::from_raw_handle(raw) };
    if existed {
        return Err(io::ErrorKind::WouldBlock.into());
    }
    Ok(guard)
}
