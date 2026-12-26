//! Private local JSON Lines. A generation belongs to one opt-in period.
//! Recheck it under the writer lock so a late reply from another window
//! cannot restore cleared chat or cross a disable/re-enable boundary.
use super::super::preferences::write_config;
use anyhow::{ensure, Context, Result};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use uuid::Uuid;

#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};

const ACTIVE: &str = "debug.log";
const PREVIOUS: &str = "debug.1.log";
const ENABLED: &str = "enabled";
const LOCK: &str = "store.lock";
const MAX_BYTES: u64 = 1024 * 1024;
const LOCK_WAIT: Duration = Duration::from_millis(200);

#[derive(Debug)]
pub(super) struct Store {
    root: PathBuf,
    lock_timed_out: AtomicBool,
}

impl Store {
    pub(super) fn new(root: PathBuf) -> Self {
        Self {
            root,
            lock_timed_out: AtomicBool::new(false),
        }
    }

    pub(super) fn folder(&self) -> &Path {
        &self.root
    }

    // An interrupted first write can leave a file with no displayable rows.
    pub(super) fn has_logs(&self) -> bool {
        self.exists().unwrap_or(false)
            && [ACTIVE, PREVIOUS]
                .iter()
                .any(|name| self.root.join(name).symlink_metadata().is_ok())
    }

    fn exists(&self) -> Result<bool> {
        match self.root.symlink_metadata() {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.into()),
            Ok(_) => ensure!(
                layerwork_fs::is_plain_dir(&self.root),
                "Invalid debug folder"
            ),
        }
        Ok(true)
    }

    fn existing(&self, name: &str) -> Result<Option<File>> {
        match layerwork_fs::open_regular(&self.root.join(name)) {
            Ok(f) => {
                check_links(&f)?;
                Ok(Some(f))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    // The shared helper opens a regular file read/write without truncating or
    // following links. Verify the open handle before changing mode or contents.
    fn writable(&self, name: &str) -> Result<File> {
        let f = layerwork_fs::open_lock(&self.root.join(name))?;
        check_links(&f)?;
        #[cfg(unix)]
        if f.metadata()?.mode() & 0o777 != 0o600 {
            f.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        Ok(f)
    }

    fn lock(&self) -> Result<Guard> {
        let file = self.writable(LOCK)?;
        // Leave time for another window to finish a sync or rotation. If
        // the holder stalls, subsequent events still try the lock once but
        // don't make the UI wait again for each step of the same action.
        let deadline = Instant::now() + LOCK_WAIT;
        loop {
            match file.try_lock() {
                Ok(()) => {
                    self.lock_timed_out.store(false, Ordering::Relaxed);
                    return Ok(Guard(file));
                }
                Err(fs::TryLockError::WouldBlock) => {
                    if self.lock_timed_out.load(Ordering::Relaxed) || Instant::now() >= deadline {
                        self.lock_timed_out.store(true, Ordering::Relaxed);
                        anyhow::bail!("Debug logs are busy in another window. Try again.");
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(e) => return Err(e).context("Could not lock debug logs. Try again."),
            }
        }
    }

    pub(super) fn enabled(&self) -> Result<Option<Uuid>> {
        if !self.exists()? {
            return Ok(None);
        }
        let Some(marker) = self.existing(ENABLED)? else {
            return Ok(None);
        };
        Self::ticket(marker)?
            .context("Invalid debug log setting")
            .map(Some)
    }

    // A malformed setting is distinct from an I/O failure or an unsafe path.
    // Clear can safely remove a malformed marker and leave logging off.
    fn ticket(mut marker: File) -> Result<Option<Uuid>> {
        if marker.metadata()?.len() != 36 {
            return Ok(None);
        }
        let mut bytes = [0; 36];
        marker.read_exact(&mut bytes)?;
        Ok(Uuid::try_parse_ascii(&bytes)
            .ok()
            .filter(|id| id.get_version_num() == 4 && id.get_variant() == uuid::Variant::RFC4122))
    }

    fn new_generation(&self) -> Result<()> {
        self.existing(ENABLED)?;
        write_config(
            &self.root.join(ENABLED),
            Uuid::new_v4().to_string().as_bytes(),
        )
    }

    fn remove(&self, name: &str) -> Result<()> {
        if self.existing(name)?.is_some() {
            fs::remove_file(self.root.join(name))?;
        }
        Ok(())
    }

    fn check_logs(&self) -> Result<()> {
        self.existing(ACTIVE)?;
        self.existing(PREVIOUS)?;
        Ok(())
    }

    pub(super) fn set_enabled(&self, enabled: bool) -> Result<()> {
        if enabled {
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            builder.mode(0o700);
            builder.recursive(true).create(&self.root)?;
            ensure!(self.exists()?, "Missing debug folder");
            #[cfg(unix)]
            File::open(&self.root)?.set_permissions(fs::Permissions::from_mode(0o700))?;
        } else if !self.exists()? {
            return Ok(());
        }
        let _guard = self.lock()?;
        if enabled {
            self.check_logs()?;
            self.new_generation()
        } else {
            self.remove(ENABLED)?;
            Ok(layerwork_fs::sync_directory(&self.root)?)
        }
    }

    pub(super) fn clear(&self) -> Result<()> {
        if !self.exists()? {
            return Ok(());
        }
        let _guard = self.lock()?;
        self.check_logs()?;
        if let Some(marker) = self.existing(ENABLED)? {
            if Self::ticket(marker)?.is_some() {
                self.new_generation()?;
            } else {
                self.remove(ENABLED)?;
            }
        }
        self.remove(ACTIVE)?;
        self.remove(PREVIOUS)?;
        Ok(layerwork_fs::sync_directory(&self.root)?)
    }

    pub(super) fn append(&self, generation: Uuid, line: &str) -> Result<()> {
        if self.enabled()? != Some(generation) {
            return Ok(());
        }
        ensure!(
            !line.is_empty()
                && !line.contains(['\r', '\n'])
                && line.len() <= MAX_BYTES as usize / 2,
            "Invalid debug record"
        );
        let _guard = self.lock()?;
        if self.enabled()? != Some(generation) {
            return Ok(());
        }
        let mut log = self.writable(ACTIVE)?;
        let mut len = log.metadata()?.len();
        ensure!(len <= MAX_BYTES, "Oversized debug log");
        if len > 0 {
            // A crash can leave a partial line. Never splice it onto a new event.
            log.seek(SeekFrom::End(-1))?;
            let mut last = [0];
            log.read_exact(&mut last)?;
            if last != [b'\n'] {
                len = complete_lines(&mut log)?.len() as u64;
                log.set_len(len)?;
                log.seek(SeekFrom::End(0))?;
            }
        }
        if len + line.len() as u64 + 1 > MAX_BYTES {
            drop(log);
            self.existing(PREVIOUS)?;
            fs::rename(self.root.join(ACTIVE), self.root.join(PREVIOUS))?;
            log = self.writable(ACTIVE)?;
        }
        writeln!(log, "{line}")?;
        Ok(())
    }

    pub(super) fn read(&self) -> Result<String> {
        if !self.exists()? {
            return Ok(String::new());
        }
        let _guard = self.lock()?;
        let mut result = Vec::new();
        for name in [PREVIOUS, ACTIVE] {
            if let Some(mut f) = self.existing(name)? {
                result.extend(complete_lines(&mut f)?);
            }
        }
        Ok(String::from_utf8(result)?)
    }
}

struct Guard(File);
impl Drop for Guard {
    fn drop(&mut self) {
        // Do not keep the lock alive through a concurrent fork/exec.
        let _ = self.0.unlock();
    }
}

fn complete_lines(file: &mut File) -> Result<Vec<u8>> {
    file.rewind()?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= MAX_BYTES, "Oversized debug log");
    bytes.truncate(bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1));
    Ok(bytes)
}

fn check_links(file: &File) -> Result<()> {
    #[cfg(unix)]
    let links = file.metadata()?.nlink();
    #[cfg(windows)]
    let links = {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        };
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: The borrowed handle stays open for the call and the output
        // points to a correctly sized, writable structure.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error().into());
        }
        info.nNumberOfLinks
    };
    ensure!(links == 1, "Refusing a linked debug log file");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::{tempdir, TempDir};

    fn active() -> Result<(TempDir, Store, Uuid)> {
        let tmp = tempdir()?;
        let store = Store::new(tmp.path().join("logs"));
        store.set_enabled(true)?;
        let generation = store.enabled()?.unwrap();
        Ok((tmp, store, generation))
    }

    #[test]
    fn disabled_by_default_without_creating_files() -> Result<()> {
        let tmp = tempdir()?;
        let store = Store::new(tmp.path().join("logs"));
        assert_eq!(store.enabled()?, None);
        store.append(Uuid::new_v4(), "{}")?;
        store.clear()?;
        store.set_enabled(false)?;
        assert!(store.read()?.is_empty());
        assert!(!store.folder().exists());
        Ok(())
    }

    #[test]
    fn other_windows_observe_clear_and_disable_including_late_replies() -> Result<()> {
        let (_tmp, store, first) = active()?;
        let other = Store::new(store.folder().to_owned());
        assert_eq!(other.enabled()?, Some(first));
        let text = serde_json::json!({"text": "Ask\nユーザー\r\n🔩"}).to_string();
        other.append(first, &text)?;
        store.set_enabled(false)?;
        assert_eq!(other.enabled()?, None);
        other.append(first, "{}")?;
        store.set_enabled(true)?;
        let second = store.enabled()?.unwrap();
        assert_ne!(first, second);
        other.append(first, "{}")?;
        assert_eq!(store.read()?, format!("{text}\n"));

        let unrelated = store.folder().join("elsewhere");
        fs::write(&unrelated, b"unchanged")?;
        store.clear()?;
        let third = other.enabled()?.unwrap();
        assert_ne!(second, third);
        other.append(second, "{}")?;
        assert_eq!(store.read()?, "");
        other.append(third, "{}")?;
        assert_eq!(store.read()?, "{}\n");
        store.set_enabled(false)?;
        other.clear()?;
        assert_eq!(store.enabled()?, None);
        assert_eq!(store.read()?, "");
        assert_eq!(fs::read(unrelated)?, b"unchanged");
        Ok(())
    }

    #[test]
    fn rotates_whole_records_with_one_predecessor() -> Result<()> {
        let (_tmp, store, id) = active()?;
        let half = MAX_BYTES as usize / 2;
        let first = format!("\"{}\"", "x".repeat(half - 3));
        let next = format!("\"{}\"", "y".repeat(half - 2));
        for invalid in ["", "{}\n{}", "{}\r{}", &"x".repeat(half + 1)] {
            assert!(store.append(id, invalid).is_err());
        }
        store.append(id, &first)?;
        store.append(id, &first)?;
        assert_eq!(store.read()?.len(), MAX_BYTES as usize);
        assert!(!store.folder().join(PREVIOUS).exists());
        store.append(id, &next)?;
        assert_eq!(store.read()?, format!("{first}\n{first}\n{next}\n"));
        store.append(id, &next)?;
        assert_eq!(store.read()?, format!("{next}\n{next}\n"));
        store.clear()?;
        for name in [ACTIVE, PREVIOUS] {
            assert!(!store.folder().join(name).exists());
        }
        Ok(())
    }

    #[test]
    fn interrupted_utf8_record_is_not_replayed_or_spliced() -> Result<()> {
        let (_tmp, store, id) = active()?;
        let log = store.folder().join(ACTIVE);
        fs::write(&log, b"{}\n{\"text\":\"\xf0\x9f")?;
        assert_eq!(store.read()?, "{}\n");
        store.append(id, "[]")?;
        assert_eq!(fs::read(log)?, b"{}\n[]\n");
        Ok(())
    }

    #[test]
    fn truncated_files_can_be_cleared_even_with_no_displayable_rows() -> Result<()> {
        let (_tmp, store, _) = active()?;
        store.set_enabled(false)?;
        assert!(!store.has_logs());
        for name in [ACTIVE, PREVIOUS] {
            fs::write(store.folder().join(name), b"{\"text\":\"partial")?;
            assert!(store.read()?.is_empty());
            assert!(store.has_logs());
            store.clear()?;
            assert!(!store.has_logs());
        }
        Ok(())
    }

    #[test]
    fn rejects_oversize_files_and_invalid_consent() -> Result<()> {
        let (_tmp, store, id) = active()?;
        File::create(store.folder().join(ACTIVE))?.set_len(MAX_BYTES + 1)?;
        assert!(store.read().is_err());
        assert!(store.append(id, "{}").is_err());
        store.clear()?;
        fs::write(store.folder().join(ENABLED), b"unrecognized")?;
        assert!(store.enabled().is_err());
        assert!(store.append(id, "{}").is_err());
        store.set_enabled(false)?;
        assert!(store.read()?.is_empty());
        Ok(())
    }

    #[test]
    fn clear_with_damaged_consent_never_requires_opt_in() -> Result<()> {
        let mut nonstandard = Uuid::new_v4().into_bytes();
        nonstandard[8] = 0;
        for damage in [
            String::new(),
            "partial".into(),
            "x".repeat(36),
            Uuid::nil().to_string(),
            Uuid::from_bytes(nonstandard).to_string(),
        ] {
            let (_tmp, store, id) = active()?;
            store.append(id, r#"{"text":"private"}"#)?;
            fs::write(store.folder().join(PREVIOUS), b"{}\n")?;
            fs::write(store.folder().join(ENABLED), damage)?;
            assert!(store.enabled().is_err());
            assert!(store.append(id, "{}").is_err());
            store.clear()?;
            assert_eq!(store.enabled()?, None);
            store.append(id, "{}")?;
            for name in [ACTIVE, PREVIOUS, ENABLED] {
                assert!(!store.folder().join(name).exists());
            }
        }
        Ok(())
    }

    #[test]
    fn clear_never_treats_a_linked_marker_as_repairable() -> Result<()> {
        let (tmp, store, id) = active()?;
        store.append(id, "{}")?;
        let marker = store.folder().join(ENABLED);
        let outside = tmp.path().join("outside");
        fs::write(&outside, b"untouched")?;
        fs::remove_file(&marker)?;
        fs::hard_link(&outside, &marker)?;
        assert!(store.clear().is_err());
        assert!(marker.exists());
        #[cfg(unix)]
        {
            fs::remove_file(&marker)?;
            std::os::unix::fs::symlink(&outside, &marker)?;
            assert!(store.clear().is_err());
            assert!(marker.is_symlink());
        }
        assert_eq!(store.read()?, "{}\n");
        assert_eq!(fs::read(&outside)?, b"untouched");
        Ok(())
    }

    #[test]
    fn a_brief_lock_in_another_window_does_not_drop_a_message() -> Result<()> {
        let (_tmp, store, id) = active()?;
        let other = Store::new(store.folder().to_owned());
        let guard = other.lock()?;
        let writer = std::thread::spawn(move || {
            // A window doing a disk sync can be descheduled for several frames.
            std::thread::sleep(Duration::from_millis(60));
            drop(guard);
        });
        let line = r#"{"chat":{"role":"user","text":"How wide is this?"}}"#;
        let result = store.append(id, line);
        writer.join().unwrap();
        result?;
        assert_eq!(store.read()?, format!("{line}\n"));
        Ok(())
    }

    #[test]
    fn held_lock_fails_without_changing_settings_or_chat() -> Result<()> {
        let (_tmp, store, id) = active()?;
        let guard = store.lock()?;
        assert!(store.append(id, "{}").is_err());
        assert!(store.lock_timed_out.load(Ordering::Relaxed));
        assert!(store.set_enabled(false).is_err());
        assert_eq!(store.enabled()?, Some(id));
        drop(guard);
        assert_eq!(store.read()?, "");
        assert!(!store.lock_timed_out.load(Ordering::Relaxed));
        store.append(id, "{}")?;
        assert_eq!(store.read()?, "{}\n");
        Ok(())
    }

    #[test]
    fn concurrent_writers_leave_each_record_intact() -> Result<()> {
        let (_tmp, store, id) = active()?;
        let start = std::sync::Arc::new(std::sync::Barrier::new(2));
        let writers = [0, 1].map(|window| {
            let start = start.clone();
            let other = Store::new(store.folder().to_owned());
            std::thread::spawn(move || -> Result<()> {
                start.wait();
                for index in 0..8 {
                    other.append(id, &format!("{}", window * 8 + index))?;
                }
                Ok(())
            })
        });
        for writer in writers {
            writer.join().unwrap()?;
        }
        let mut records: Vec<usize> = store
            .read()?
            .lines()
            .map(str::parse)
            .collect::<Result<_, _>>()?;
        records.sort_unstable();
        assert_eq!(records, (0..16).collect::<Vec<_>>());
        Ok(())
    }

    #[test]
    fn refuses_hardlinks_and_non_files_without_touching_outside_data() -> Result<()> {
        let (tmp, store, id) = active()?;
        let other = tmp.path().join("outside");
        fs::write(&other, b"outside\n")?;
        let log = store.folder().join(ACTIVE);
        fs::hard_link(&other, &log)?;
        assert!(store.append(id, "{}").is_err());
        assert!(store.read().is_err());
        assert!(store.clear().is_err());
        assert_eq!(store.enabled()?, Some(id));
        assert_eq!(fs::read(&other)?, b"outside\n");
        fs::remove_file(&log)?;
        fs::create_dir(&log)?;
        assert!(store.read().is_err());
        assert!(store.set_enabled(true).is_err());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn private_permissions_and_link_refusal_on_unix() -> Result<()> {
        use std::os::unix::fs::symlink;
        let (tmp, store, id) = active()?;
        store.append(id, "{}")?;
        assert_eq!(store.folder().metadata()?.mode() & 0o777, 0o700);
        for name in [ACTIVE, ENABLED, LOCK] {
            assert_eq!(store.folder().join(name).metadata()?.mode() & 0o777, 0o600);
        }
        let alias = tmp.path().join("alias");
        symlink(store.folder(), &alias)?;
        let linked = Store::new(alias);
        assert!(linked.enabled().is_err());
        assert!(linked.set_enabled(true).is_err());
        let other = tmp.path().join("outside");
        fs::write(&other, b"outside\n")?;
        let active = store.folder().join(ACTIVE);
        fs::remove_file(&active)?;
        symlink(&other, &active)?;
        assert!(store.append(id, "{}").is_err());
        assert!(store.read().is_err());
        assert_eq!(fs::read(&other)?, b"outside\n");
        Ok(())
    }
}
