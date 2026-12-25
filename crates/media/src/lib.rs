//! User-selected local media. Only approved, rendered pixels are encoded for
//! a request. The original path, EXIF, text chunks and other frames stay local.
use anyhow::{ensure, Context, Result};
use std::{
    fs::{File, OpenOptions},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

// The isolated FFmpeg worker needs Linux resource limits and anonymous
// /proc/self/fd input. Other desktops still use the same image decoder.
#[cfg(target_os = "linux")]
mod camera;
mod photo;
#[cfg(target_os = "linux")]
mod process;
#[cfg(any(not(target_os = "linux"), test))]
mod unavailable;
#[cfg(target_os = "linux")]
mod video;
#[cfg(any(windows, test))]
mod windows;

#[cfg(target_os = "linux")]
pub use camera::{camera_devices, capture};
pub use photo::{decode_photo, load_photo, Crop, Photo, Preview};
#[cfg(not(target_os = "linux"))]
pub use unavailable::{camera_devices, capture, inspect_video};
#[cfg(target_os = "linux")]
pub use video::inspect_video;

/// An immutable private snapshot. The selected file can be moved, edited or
/// removed without changing which frames the user inspects.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Video {
    pub duration_ms: u64,
    pub width: u32,
    pub height: u32,
    #[cfg(target_os = "linux")]
    stream: u32,
    #[cfg(target_os = "linux")]
    snapshot: std::sync::Arc<File>,
}

#[derive(Clone, Debug)]
pub struct Frame {
    /// Presentation timestamp, relative to the start of the clip. Milliseconds
    /// are rounded down for display, microseconds preserve fractional rates.
    pub timestamp_ms: u64,
    pub timestamp_us: u64,
    pub photo: Photo,
}

fn check_canceled(cancel: &AtomicBool) -> Result<()> {
    ensure!(!cancel.load(Ordering::Relaxed), "Media selection canceled");
    Ok(())
}

fn checkpoint(cancel: &AtomicBool, deadline: Instant) -> Result<()> {
    check_canceled(cancel)?;
    ensure!(
        Instant::now() < deadline,
        "Media processing timed out. Choose a smaller file."
    );
    Ok(())
}

fn check_regular(meta: &std::fs::Metadata) -> Result<()> {
    ensure!(meta.is_file(), "Choose a regular local file");
    #[cfg(windows)]
    windows::check_attributes(meta)?;
    Ok(())
}

fn open_local(path: &Path, limit: u64) -> Result<File> {
    #[cfg(windows)]
    windows::check_path(path)?;
    check_regular(
        &path
            .symlink_metadata()
            .context("Choose a local file you can read")?,
    )?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use rustix::fs::OFlags;
        use std::os::unix::fs::OpenOptionsExt;
        // Do not follow a substituted symlink or block on a FIFO.
        options.custom_flags((OFlags::NONBLOCK | OFlags::NOFOLLOW).bits() as i32);
    }
    #[cfg(windows)]
    windows::configure(&mut options);
    let input = options
        .open(path)
        .context("Open a local file you can read")?;
    // Recheck the opened handle if the path changed after the first lookup.
    let meta = input.metadata()?;
    check_regular(&meta)?;
    ensure!(
        meta.len() <= limit,
        "This file exceeds the {} MiB limit",
        limit / 1024 / 1024
    );
    Ok(input)
}
