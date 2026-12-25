//! User-selected local media. Only approved, rendered pixels are encoded for
//! a request. The original path, EXIF, text chunks and other frames stay local.
use anyhow::{ensure, Context, Result};
use std::{
    fs::{File, OpenOptions},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

mod camera;
mod photo;
mod process;
mod video;
#[cfg(any(windows, test))]
mod windows;
pub use camera::{camera_devices, capture};
pub use photo::{decode_photo, load_photo, Crop, Photo, Preview};
pub use video::{inspect_video, Frame, Video};

fn checkpoint(cancel: &AtomicBool, deadline: Instant) -> Result<()> {
    ensure!(!cancel.load(Ordering::Relaxed), "Media selection canceled");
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
