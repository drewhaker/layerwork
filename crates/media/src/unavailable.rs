//! Preserve a helpful failure path without opening a device or starting an
//! unrestricted decoder on platforms lacking the Linux media worker.
use super::{check_canceled, Photo, Video};
use anyhow::{bail, Result};
use std::{
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

const CAMERA: &str = "Direct camera capture is available on Linux. Use your phone or attach a JPEG, PNG or WebP photo.";
const VIDEO: &str = "Video frame extraction is available on Linux. Save a still from your video and attach it as a JPEG, PNG or WebP photo.";

pub fn camera_devices() -> Result<Vec<PathBuf>> {
    bail!(CAMERA)
}

pub fn capture(_path: &Path, cancel: &AtomicBool) -> Result<Photo> {
    check_canceled(cancel)?;
    bail!(CAMERA)
}

pub fn inspect_video(_path: &Path, cancel: &AtomicBool) -> Result<Video> {
    check_canceled(cancel)?;
    bail!(VIDEO)
}

#[cfg(not(target_os = "linux"))]
impl Video {
    pub fn frames(
        &self,
        _start_ms: u64,
        _end_ms: u64,
        _timestamps_ms: &[u64],
        cancel: &AtomicBool,
    ) -> Result<Vec<super::Frame>> {
        check_canceled(cancel)?;
        bail!(VIDEO)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_workers_offer_alternatives_and_respect_cancellation() {
        let path = Path::new("never-opened");
        let run = AtomicBool::new(false);
        let cancel = AtomicBool::new(true);
        assert_eq!(camera_devices().unwrap_err().to_string(), CAMERA);
        assert_eq!(capture(path, &run).unwrap_err().to_string(), CAMERA);
        assert_eq!(inspect_video(path, &run).unwrap_err().to_string(), VIDEO);
        for error in [
            capture(path, &cancel).unwrap_err(),
            inspect_video(path, &cancel).unwrap_err(),
        ] {
            assert!(error.to_string().contains("canceled"));
        }
    }
}
