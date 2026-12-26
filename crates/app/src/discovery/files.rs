//! A browser handoff only inspects filenames and timestamps in Downloads
//! after opening a catalog. The chosen file is read by the import worker.
use super::{plain, today, Catalog};
use crate::document::Source;
use anyhow::{ensure, Result};
use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

pub fn directory() -> Option<PathBuf> {
    let home = crate::platform::home().ok()?;
    #[cfg(target_os = "linux")]
    {
        use std::io::Read;
        let root = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".config"));
        if let Ok(file) = fs::File::open(root.join("user-dirs.dirs")) {
            let mut cfg = String::new();
            if file.take(32 * 1024).read_to_string(&mut cfg).is_ok() {
                if let Some(path) = xdg_downloads(&cfg, &home) {
                    return Some(path);
                }
            }
        }
    }
    Some(home.join("Downloads"))
}

#[cfg(target_os = "linux")]
fn xdg_downloads(cfg: &str, home: &Path) -> Option<PathBuf> {
    // The user-dirs file is a shell fragment. Only accept literal paths,
    // never source the file or expand commands and environment variables.
    let path = cfg.lines().find_map(|line| {
        line.trim()
            .strip_prefix("XDG_DOWNLOAD_DIR=\"")?
            .strip_suffix('"')
    })?;
    let value = if let Some(suffix) = path.strip_prefix("$HOME/") {
        home.join(suffix)
    } else {
        PathBuf::from(path)
    };
    (value.is_absolute()
        && value.parent().is_some()
        && value != home
        && !value
            .components()
            .any(|c| c == std::path::Component::ParentDir))
    .then_some(value)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrival {
    pub path: PathBuf,
    modified: SystemTime,
    size: u64,
}

impl Arrival {
    fn inspect(path: PathBuf) -> Option<Self> {
        let name = path.file_name()?.to_str()?;
        if !plain(name, 512)
            || name.starts_with('.')
            || !matches!(
                path.extension()?.to_str()?.to_ascii_lowercase().as_str(),
                "stl" | "3mf" | "step" | "stp"
            )
        {
            return None;
        }
        let meta = path.symlink_metadata().ok()?;
        if !meta.is_file() || meta.len() == 0 {
            return None;
        }
        Some(Self {
            path,
            modified: meta.modified().ok()?,
            size: meta.len(),
        })
    }

    pub fn checked_path(self) -> Result<PathBuf> {
        ensure!(
            Self::inspect(self.path.clone()).as_ref() == Some(&self),
            "The download changed. Refresh downloads and choose it again."
        );
        Ok(self.path)
    }
}

pub fn recent(dir: &Path, since: SystemTime) -> Vec<Arrival> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut models = entries
        .flatten()
        .filter_map(|entry| Arrival::inspect(entry.path()))
        .filter(|file| file.modified >= since)
        .collect::<Vec<_>>();
    models.sort_by_key(|file| std::cmp::Reverse(file.modified));
    models.truncate(5);
    models
}

/// Linux browsers can attach source information directly to a downloaded
/// file. Never consult browser history, cookies or the user's clipboard.
#[cfg(target_os = "linux")]
fn referrer(path: &Path) -> Option<String> {
    let mut bytes = [0u8; 4096];
    ["user.xdg.referrer.url", "user.xdg.origin.url"]
        .into_iter()
        .find_map(|key| {
            let n = rustix::fs::lgetxattr(path, key, &mut bytes).ok()?;
            let url = std::str::from_utf8(&bytes[..n])
                .ok()?
                .trim_end_matches('\0');
            Catalog::listing(url).map(|(_, page)| page)
        })
}

#[cfg(not(target_os = "linux"))]
fn referrer(_: &Path) -> Option<String> {
    None
}

pub fn source(path: &Path, mut source: Source, searched: Option<Catalog>) -> Source {
    if source.url.is_empty() {
        if let Some(url) = referrer(path).or_else(|| searched.map(|site| site.home().to_owned())) {
            source.url = url;
            source.retrieved = today();
        }
    }
    source
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_new_complete_regular_model_files_can_be_selected() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("new.stl");
        let old = tmp.path().join("earlier.stl");
        fs::write(&old, b"old")?;
        fs::File::options()
            .write(true)
            .open(old)?
            .set_modified(SystemTime::UNIX_EPOCH)?;
        for name in [
            "other.pdf",
            "private.txt",
            "downloading.stl.part",
            "clip.3mf.crdownload",
            ".temp.step",
        ] {
            fs::write(tmp.path().join(name), b"x")?;
        }
        fs::create_dir(tmp.path().join("folder.stp"))?;
        fs::write(tmp.path().join("incomplete.3mf"), b"")?;
        fs::write(&path, b"new")?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(&path, tmp.path().join("link.stl"))?;
        let mut models = recent(
            tmp.path(),
            SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1),
        );
        assert_eq!(models.len(), 1);
        let file = models.remove(0);
        assert_eq!(file.clone().checked_path()?, path);
        fs::write(path, b"changed")?;
        assert!(file.checked_path().is_err());
        Ok(())
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn xdg_download_folder_is_parsed_as_data() {
        let home = Path::new("/example");
        assert_eq!(
            xdg_downloads("XDG_DOWNLOAD_DIR=\"$HOME/Incoming files\"", home),
            Some(home.join("Incoming files"))
        );
        assert_eq!(
            xdg_downloads("XDG_DOWNLOAD_DIR=\"/data/incoming\"", home),
            Some(PathBuf::from("/data/incoming"))
        );
        for dir in [
            "$HOME/",
            "/",
            "$HOME/../../other",
            "$(echo /tmp)",
            "relative",
        ] {
            assert!(xdg_downloads(&format!("XDG_DOWNLOAD_DIR=\"{dir}\""), home).is_none());
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn file_referrer_is_limited_to_known_listing_pages() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("part.stl");
        fs::write(&path, b"selected")?;
        let set = |url: &str| {
            rustix::fs::lsetxattr(
                &path,
                "user.xdg.referrer.url",
                url.as_bytes(),
                rustix::fs::XattrFlags::empty(),
            )
        };
        if let Err(err) = set("https://example.org/unsafe") {
            if err == rustix::io::Errno::NOTSUP {
                return Ok(());
            }
            return Err(err.into());
        }
        assert!(referrer(&path).is_none());
        set("https://www.thingiverse.com/thing:123?temporary=value")?;
        let record = source(&path, Source::default(), Some(Catalog::Thingiverse));
        assert_eq!(record.url, "https://www.thingiverse.com/thing:123");
        assert!(Catalog::Thingiverse.validate(&record).is_ok());
        Ok(())
    }
}
