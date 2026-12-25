use crate::{
    checkpoint, decode_photo, open_local,
    photo::{PHOTO_BYTES, PHOTO_PIXELS},
    process::{run, still_output, worker, SCALE},
    Photo,
};
use anyhow::{ensure, Context, Result};
use serde_json::Value;
use std::{
    fs::File,
    io::{Read, Seek, Write},
    path::Path,
    process::{Command, Stdio},
    sync::{atomic::AtomicBool, Arc},
    time::{Duration, Instant},
};

const VIDEO_BYTES: u64 = 512 * 1024 * 1024;
const VIDEO_SECONDS: u64 = 30 * 60;
const VIDEO_SIDE: u32 = 4096;
const INSPECT_LIMIT: Duration = Duration::from_secs(30);
const FRAME_LIMIT: Duration = Duration::from_secs(45);
const INPUT: &str = "/proc/self/fd/0";

/// An immutable private snapshot. The selected file can be moved, edited or
/// removed without changing which frames the user inspects.
#[derive(Clone, Debug)]
pub struct Video {
    pub duration_ms: u64,
    pub width: u32,
    pub height: u32,
    stream: u32,
    snapshot: Arc<File>,
}

#[derive(Clone, Debug)]
pub struct Frame {
    /// Presentation timestamp, relative to the start of the clip. Milliseconds
    /// are rounded down for display, microseconds preserve fractional rates.
    pub timestamp_ms: u64,
    pub timestamp_us: u64,
    pub photo: Photo,
}

fn snapshot(path: &Path, cancel: &AtomicBool, deadline: Instant) -> Result<File> {
    let mut source = open_local(path, VIDEO_BYTES)?;
    let mut copy = tempfile::tempfile().context("Cannot create a private video preview")?;
    let mut buffer = vec![0; 64 * 1024];
    let mut copied = 0;
    loop {
        checkpoint(cancel, deadline)?;
        let n = source.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        copied += n as u64;
        ensure!(copied <= VIDEO_BYTES, "Choose a video up to 512 MiB");
        copy.write_all(&buffer[..n])
            .context("Check free space for the video preview")?;
    }
    ensure!(copied > 0, "This video is empty");
    copy.rewind()?;
    Ok(copy)
}

fn local_input(command: &mut Command, file: &File) -> Result<()> {
    // Each worker independently reopens its inherited anonymous descriptor,
    // preserving seekability. No user string reaches ffmpeg or its URL parser.
    // Block playlist, concat and image-sequence demuxers, and every protocol
    // other than file. MOV external data references stay disabled by default.
    command.stdin(Stdio::from(file.try_clone()?)).args([
        "-protocol_whitelist",
        "file",
        "-format_whitelist",
        "mov,mp4,m4a,3gp,3g2,mj2,matroska,webm,avi",
        "-max_pixels",
        &PHOTO_PIXELS.to_string(),
        "-threads",
        "2",
    ]);
    Ok(())
}

pub fn inspect_video(path: &Path, cancel: &AtomicBool) -> Result<Video> {
    let deadline = Instant::now() + INSPECT_LIMIT;
    checkpoint(cancel, deadline)?;
    let file = snapshot(path, cancel, deadline)?;
    let mut probe = worker(true)?;
    local_input(&mut probe, &file)?;
    probe.args([
        "-select_streams",
        "V:0",
        "-show_entries",
        "stream=index,width,height,duration:stream_side_data=rotation:format=duration",
        "-of",
        "json",
        INPUT,
    ]);
    let (info, _) = run(
        &mut probe,
        cancel,
        deadline,
        128 * 1024,
        "Cannot read this clip. Choose a local MP4, MOV, MKV, WebM or AVI video.",
    )?;
    let data: Value = serde_json::from_slice(&info).context("Cannot read video metadata")?;
    let stream = data["streams"]
        .get(0)
        .context("This file has no playable video stream")?;
    let number = |field: &str| -> Result<u32> {
        stream[field]
            .as_u64()
            .and_then(|n| n.try_into().ok())
            .context("Invalid video dimensions or stream")
    };
    let (mut width, mut height) = (number("width")?, number("height")?);
    ensure!(
        (1..=VIDEO_SIDE).contains(&width)
            && (1..=VIDEO_SIDE).contains(&height)
            && width as u64 * height as u64 <= PHOTO_PIXELS,
        "Choose a video up to 4096 pixels per side and 16 megapixels"
    );
    // ffmpeg autorotates smartphone footage when rendering stills.
    if stream["side_data_list"].as_array().is_some_and(|items| {
        items
            .iter()
            .filter_map(|item| item["rotation"].as_i64())
            .any(|angle| angle.rem_euclid(180) == 90)
    }) {
        std::mem::swap(&mut width, &mut height);
    }
    let seconds = [&stream["duration"], &data["format"]["duration"]]
        .into_iter()
        .find_map(|s| s.as_str()?.parse::<f64>().ok())
        .context("Cannot determine video duration")?;
    ensure!(
        seconds > 0.0 && seconds <= VIDEO_SECONDS as f64,
        "Choose a video up to 30 minutes long"
    );
    checkpoint(cancel, deadline)?;
    Ok(Video {
        duration_ms: (seconds * 1000.0).ceil() as u64,
        width,
        height,
        stream: number("index")?,
        snapshot: Arc::new(file),
    })
}

impl Video {
    /// Return the first frame at or after each chosen time, strictly before
    /// the end of the trim. Reject the group if even one choice is missing.
    pub fn frames(
        &self,
        start_ms: u64,
        end_ms: u64,
        timestamps_ms: &[u64],
        cancel: &AtomicBool,
    ) -> Result<Vec<Frame>> {
        let deadline = Instant::now() + FRAME_LIMIT;
        checkpoint(cancel, deadline)?;
        ensure!(
            start_ms < end_ms && end_ms <= self.duration_ms && end_ms <= VIDEO_SECONDS * 1000,
            "Choose a nonempty trim within the video"
        );
        ensure!(
            (1..=6).contains(&timestamps_ms.len()),
            "Select between one and six stills"
        );
        ensure!(
            timestamps_ms.iter().all(|t| (start_ms..end_ms).contains(t)),
            "Choose each time inside the trim, before its end"
        );
        let mut frames: Vec<Frame> = Vec::with_capacity(timestamps_ms.len());
        for &time in timestamps_ms {
            let frame = self.still(time, end_ms, cancel, deadline)?;
            ensure!(
                !frames
                    .iter()
                    .any(|other| other.timestamp_us == frame.timestamp_us),
                "Two selections refer to the same frame. Space the times farther apart."
            );
            frames.push(frame);
        }
        checkpoint(cancel, deadline)?;
        Ok(frames)
    }

    fn still(
        &self,
        time_ms: u64,
        end_ms: u64,
        cancel: &AtomicBool,
        deadline: Instant,
    ) -> Result<Frame> {
        let mut command = worker(false)?;
        command.args(["-copyts", "-start_at_zero"]);
        local_input(&mut command, &self.snapshot)?;
        let (start, end) = (time_ms * 1000, end_ms * 1000);
        // Split *after* trimming so both outputs refer to exactly the same
        // decoded frame, even for variable frame rate and reordered pictures.
        let filter=format!(
            "[0:{}]settb=1/1000000,trim=start_pts={start}:end_pts={end},{SCALE},split=2[photo][out];[out]scale=2:2[clock]",self.stream);
        let seek = format!("{}.{:03}", time_ms / 1000, time_ms % 1000);
        command.args([
            "-ss",
            &seek,
            "-i",
            INPUT,
            "-filter_complex",
            &filter,
            "-map",
            "[photo]",
        ]);
        still_output(&mut command);
        command.args([
            "-map",
            "[clock]",
            "-frames:v",
            "1",
            "-c:v",
            "rawvideo",
            "-threads",
            "1",
            "-fps_mode",
            "passthrough",
            "-enc_time_base",
            "1:1000000",
            "-f",
            "framecrc",
            "pipe:2",
        ]);
        let (png, clock) = run(
            &mut command,
            cancel,
            deadline,
            PHOTO_BYTES,
            "Cannot decode this frame. Choose another video or time.",
        )?;
        ensure!(
            !png.is_empty(),
            "No frame at this time within the trim. Choose an earlier time."
        );
        let timestamp_us = parse_timestamp(&clock).context("Cannot verify the frame time")?;
        ensure!(
            (start..end).contains(&timestamp_us),
            "Decoded frame is outside the selected time range"
        );
        let photo = decode_photo(&png, cancel)?;
        Ok(Frame {
            timestamp_ms: timestamp_us / 1000,
            timestamp_us,
            photo,
        })
    }
}

fn parse_timestamp(output: &[u8]) -> Option<u64> {
    let clock = std::str::from_utf8(output).ok()?;
    if !clock.lines().any(|line| line.trim() == "#tb 0: 1/1000000") {
        return None;
    }
    let mut rows = clock.lines().filter(|line| line.starts_with("0,"));
    // framecrc fields are stream index, DTS, PTS, duration, size and checksum.
    let pts = rows.next()?.split(',').nth(2)?.trim().parse().ok()?;
    rows.next().is_none().then_some(pts)
}
