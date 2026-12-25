//! File-backed credentials. The caller holds the interprocess account lock
//! through these operations on the account worker. Never detach a save that
//! could complete after a cancellation released that lock.
use super::{Vault, KEYRING_ERROR, MAX_RECORD};
use anyhow::{anyhow, ensure, Context, Result};
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use zeroize::Zeroizing;

#[cfg(any(target_os = "macos", test))]
mod envelope;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as native;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as native;

#[cfg(test)]
mod tests;

const RECORD: &str = "accounts.v1";
const MAX_SEALED: usize = MAX_RECORD + 64 * 1024;

trait Protector {
    fn seal(&self, record: &[u8]) -> Result<Vec<u8>>;
    fn open(&self, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>>;
}

#[cfg(any(windows, target_os = "macos"))]
pub(super) fn directory() -> Result<PathBuf> {
    native::root()
        .and_then(|root| prepare(&root))
        .map_err(|_| anyhow!(KEYRING_ERROR))
}

#[cfg(any(windows, target_os = "macos"))]
pub(super) fn load() -> Result<Vault> {
    load_from(&directory()?.join(RECORD), native::protector).map_err(|_| anyhow!(KEYRING_ERROR))
}

#[cfg(any(windows, target_os = "macos"))]
pub(super) fn save(record: &[u8]) -> Result<()> {
    save_to(&directory()?.join(RECORD), record, native::protector)
        .map_err(|_| anyhow!(KEYRING_ERROR))
}

fn prepare(root: &Path) -> Result<PathBuf> {
    ensure!(root.is_absolute(), KEYRING_ERROR);
    let mut path = root.to_owned();
    for name in ["Layerwork", "ChatGPT"] {
        path.push(name);
        #[cfg(unix)]
        let created = {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new().mode(0o700).create(&path)
        };
        #[cfg(windows)]
        let created = fs::create_dir(&path);
        if let Err(error) = created {
            ensure!(error.kind() == ErrorKind::AlreadyExists, KEYRING_ERROR);
        }
        let meta = path.symlink_metadata()?;
        ensure!(meta.is_dir() && !redirected(&meta), KEYRING_ERROR);
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            // Allow an existing general app data directory, but credentials
            // and the lock must live inside an owner-only directory.
            let forbidden = if name == "ChatGPT" { 0o077 } else { 0o022 };
            // SAFETY: geteuid has no parameters or preconditions.
            let owner = unsafe { libc::geteuid() };
            ensure!(
                meta.uid() == owner && meta.mode() & forbidden == 0,
                KEYRING_ERROR
            );
        }
    }
    Ok(path)
}

fn redirected(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(unix)]
    meta.is_symlink()
}

pub(super) fn no_follow(options: &mut OpenOptions) {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
        };
        options
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .security_qos_flags(0);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
}

pub(super) fn check_file(file: &File) -> Result<()> {
    let meta = file.metadata()?;
    ensure!(meta.is_file() && !redirected(&meta), KEYRING_ERROR);
    Ok(())
}

// Only an absent file is a new installation. A locked, truncated, malformed
// or unreadable record must fail closed even if signing in from scratch.
fn read_sealed(path: &Path) -> Result<Option<Vec<u8>>> {
    match path.symlink_metadata() {
        Ok(meta) => ensure!(meta.is_file() && !redirected(&meta), KEYRING_ERROR),
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    let mut options = OpenOptions::new();
    no_follow(&mut options);
    let file = options.read(true).open(path)?;
    check_file(&file)?;
    let mut bytes = Vec::new();
    file.take(MAX_SEALED as u64 + 1).read_to_end(&mut bytes)?;
    ensure!((1..=MAX_SEALED).contains(&bytes.len()), KEYRING_ERROR);
    Ok(Some(bytes))
}

fn decode(protector: &impl Protector, bytes: &[u8]) -> Result<Vault> {
    let record = protector.open(bytes)?;
    ensure!(record.len() <= MAX_RECORD, KEYRING_ERROR);
    serde_json::from_slice(&record).map_err(|_| anyhow!(KEYRING_ERROR))
}

fn load_from<P: Protector>(path: &Path, provider: impl Fn(bool) -> Result<P>) -> Result<Vault> {
    match read_sealed(path)? {
        Some(bytes) => decode(&provider(false)?, &bytes),
        None => Ok(Vault::empty()),
    }
}

fn save_to<P: Protector>(
    path: &Path,
    record: &[u8],
    provider: impl Fn(bool) -> Result<P>,
) -> Result<()> {
    ensure!(record.len() <= MAX_RECORD, KEYRING_ERROR);
    let previous = read_sealed(path)?;
    let protector = provider(previous.is_none())?;
    if let Some(old) = &previous {
        // Never replace old data if its key is missing, changed or unavailable.
        decode(&protector, old)?;
    }
    let sealed = protector.seal(record)?;
    let mut staged = NamedTempFile::new_in(path.parent().context(KEYRING_ERROR)?)?;
    staged.write_all(&sealed)?;
    staged.as_file().sync_all()?;

    // Reacquire the key and verify the on-disk bytes before replacing anything.
    // A failed keychain lookup must leave the previous file untouched.
    let saved = read_sealed(staged.path())?.context(KEYRING_ERROR)?;
    ensure!(
        saved == sealed && *provider(false)?.open(&saved)? == record,
        KEYRING_ERROR
    );
    if previous.is_some() {
        ensure!(read_sealed(path)? == previous, KEYRING_ERROR);
        staged.persist(path)?;
    } else {
        staged.persist_noclobber(path)?;
    }
    ensure!(read_sealed(path)?.as_ref() == Some(&sealed), KEYRING_ERROR);
    Ok(())
}
