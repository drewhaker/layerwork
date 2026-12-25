#![cfg(target_os = "linux")]

use anyhow::{ensure, Result};
use layerwork_media::inspect_video;
use std::{fs, path::Path, process::Command, sync::atomic::AtomicBool};

static RUN: AtomicBool = AtomicBool::new(false);

/// Silent synthetic pixels only. No camera, downloaded asset or real footage.
fn fixture(path: &Path, source: &str, filter: &str) -> Result<()> {
    let status = Command::new("/usr/bin/ffmpeg")
        .env_clear()
        .env("LC_ALL", "C")
        .env("OPENBLAS_NUM_THREADS", "1")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            source,
            "-vf",
            filter,
            "-fps_mode",
            "vfr",
            "-c:v",
            "mpeg4",
            "-threads",
            "1",
        ])
        .arg(path)
        .status()?;
    ensure!(status.success(), "Generating the synthetic clip failed");
    Ok(())
}

#[test]
fn timestamp_follows_actual_variable_rate_frame_and_snapshot_survives_a_changed_path() -> Result<()>
{
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("--choose $video [0:1];.mp4");
    // Drop the frame at 400 ms. The one after a 225 ms seek is at 600 ms.
    fixture(
        &path,
        "testsrc2=size=320x240:rate=5:duration=2",
        "select=not(eq(n\\,2))",
    )?;
    let video = inspect_video(&path, &RUN)?;
    assert_eq!(
        (video.width, video.height, video.duration_ms),
        (320, 240, 2000)
    );
    fs::write(&path, b"changed after inspection")?;
    let frames = video.frames(0, 1500, &[0, 225, 1050], &RUN)?;
    assert_eq!(
        frames
            .iter()
            .map(|frame| frame.timestamp_ms)
            .collect::<Vec<_>>(),
        [0, 600, 1200]
    );
    assert_eq!(frames[1].photo.dimensions(), [320, 240]);
    assert_ne!(frames[0].photo.jpeg()?, frames[1].photo.jpeg()?);
    // Empty after decoding, at the exclusive end, and duplicates are errors.
    assert!(video.frames(0, 600, &[225], &RUN).is_err());
    assert!(video.frames(0, 2000, &[1999], &RUN).is_err());
    assert!(video.frames(0, 2000, &[210, 225], &RUN).is_err());
    assert!(video.frames(0, 2000, &[2000], &RUN).is_err());
    assert!(video.frames(100, 500, &[0], &RUN).is_err());
    assert!(video.frames(0, 2001, &[0], &RUN).is_err());
    assert!(video.frames(0, 0, &[], &RUN).is_err());
    assert!(video.frames(0, 2000, &[0; 7], &RUN).is_err());
    assert!(video.frames(0, 2000, &[0], &AtomicBool::new(true)).is_err());
    Ok(())
}

#[test]
fn submillisecond_timestamps_are_preserved_and_stills_bounded() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("wide.mp4");
    fixture(
        &path,
        "testsrc2=size=2560x720:rate=30000/1001:duration=0.25",
        "null",
    )?;
    let video = inspect_video(&path, &RUN)?;
    assert_eq!((video.width, video.height), (2560, 720));
    let frames = video.frames(0, 100, &[1], &RUN)?;
    assert_eq!(
        (frames[0].timestamp_us, frames[0].timestamp_ms),
        (33367, 33)
    );
    assert_eq!(frames[0].photo.dimensions(), [1920, 540]);
    Ok(())
}

#[test]
fn rejects_oversized_invalid_playlist_and_canceled_inputs() -> Result<()> {
    let file = tempfile::NamedTempFile::new()?;
    file.as_file().set_len(512 * 1024 * 1024 + 1)?;
    let err = inspect_video(file.path(), &RUN).unwrap_err();
    assert!(err.to_string().contains("512 MiB"));
    for contents in [
        "not a video",
        "ffconcat version 1.0\nfile 'missing.mkv'\n",
        "#EXTM3U\n#EXT-X-VERSION:3\n#EXTINF:10,\nmissing.ts\n",
    ] {
        fs::write(file.path(), contents)?;
        let err = inspect_video(file.path(), &RUN).unwrap_err().to_string();
        assert!(
            !err.contains("missing") && !err.contains(&file.path().to_string_lossy().to_string())
        );
    }
    assert!(inspect_video(file.path(), &AtomicBool::new(true)).is_err());
    Ok(())
}
