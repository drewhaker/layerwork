use crate::{
    checkpoint, decode_photo,
    photo::{PHOTO_BYTES, PHOTO_PIXELS},
    process::{run, still_output, worker, SCALE},
    Photo,
};
use anyhow::{ensure, Context, Result};
use std::{
    fs,
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

fn is_video_node(path: &Path) -> bool {
    let Some(n) = path.to_str().and_then(|p| p.strip_prefix("/dev/video")) else {
        return false;
    };
    !n.is_empty()
        && n.bytes().all(|b| b.is_ascii_digit())
        && path.symlink_metadata().is_ok_and(|meta| {
            meta.file_type().is_char_device() && rustix::fs::major(meta.rdev()) == 81
        })
}

/// Enumerate potential Linux video devices without opening any camera. Some
/// drivers also publish metadata-only nodes. Capture can fail on those.
pub fn camera_devices() -> Result<Vec<PathBuf>> {
    let mut devices = Vec::new();
    for entry in fs::read_dir("/dev").context("Cannot list local camera devices")? {
        let path = entry?.path();
        if is_video_node(&path) {
            devices.push(path);
        }
    }
    devices.sort();
    Ok(devices)
}

/// Open a single local V4L2 device only after explicit user interaction.
/// Capture one silent still, then close the device before returning it.
pub fn capture(path: &Path, cancel: &AtomicBool) -> Result<Photo> {
    let deadline = Instant::now() + Duration::from_secs(15);
    checkpoint(cancel, deadline)?;
    ensure!(is_video_node(path), "Choose an available local camera");
    let mut command = worker(false)?;
    command
        .args([
            "-protocol_whitelist",
            "file",
            "-max_pixels",
            &PHOTO_PIXELS.to_string(),
            "-threads",
            "2",
            "-f",
            "video4linux2",
            "-i",
        ])
        .arg(path)
        .args(["-map", "0:v:0", "-vf", SCALE]);
    still_output(&mut command);
    let (png,_)=run(&mut command,cancel,deadline,PHOTO_BYTES,
        "Cannot capture a still. Close other camera apps, check device permissions or select another camera.")?;
    ensure!(
        !png.is_empty(),
        "The camera did not return an image. Select another camera."
    );
    decode_photo(&png, cancel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_rejects_non_video_paths_before_launch() {
        for path in [
            "/dev/null",
            "/dev/video",
            "/dev/video0/../null",
            "/tmp/video0",
            "video0",
        ] {
            let result = capture(Path::new(path), &AtomicBool::new(false));
            assert!(result
                .unwrap_err()
                .to_string()
                .contains("Choose an available local camera"));
        }
    }
}
