//! User-selected local media. Only approved, rendered pixels are encoded for
//! a request. The original path, EXIF, text chunks and other frames stay local.
use anyhow::{ensure, Context, Result};
use rustix::fs::OFlags;
use std::{
    fs::{File, OpenOptions},
    os::unix::fs::OpenOptionsExt,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

mod camera;
mod photo;
mod process;
mod video;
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

fn open_local(path: &Path, limit: u64) -> Result<File> {
    // Reject devices before open. Nonblocking mode plus a second descriptor
    // check also protects against a FIFO swapped in after the initial stat.
    ensure!(
        path.symlink_metadata()
            .context("Choose a local file you can read")?
            .is_file(),
        "Choose a regular local file"
    );
    let input = OpenOptions::new()
        .read(true)
        .custom_flags((OFlags::NONBLOCK | OFlags::NOFOLLOW).bits() as i32)
        .open(path)
        .context("Open a local file you can read")?;
    let meta = input.metadata()?;
    ensure!(meta.is_file(), "Choose a regular local file");
    ensure!(
        meta.len() <= limit,
        "This file exceeds the {} MiB limit",
        limit / 1024 / 1024
    );
    Ok(input)
}
