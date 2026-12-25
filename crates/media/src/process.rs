use crate::checkpoint;
use anyhow::{ensure, Context, Result};
use std::{
    fs::File,
    io::{Read, Seek},
    path::Path,
    process::{Command, Stdio},
    sync::atomic::AtomicBool,
    thread,
    time::{Duration, Instant},
};

const MAX_LOG_BYTES: u64 = 64 * 1024;
const WORKER_TIME: Duration = Duration::from_secs(15);
pub(super) const SCALE: &str =
    "scale=w='min(iw,1920)':h='min(ih,1920)':force_original_aspect_ratio=decrease";

/// Construct the worker without using a shell or inheriting FFREPORT, proxy,
/// credential or preload settings. No user-supplied executable names.
pub(super) fn worker(probe: bool) -> Result<Command> {
    let program = if probe {
        "/usr/bin/ffprobe"
    } else {
        "/usr/bin/ffmpeg"
    };
    ensure!(
        Path::new(program).is_file(),
        "Install the Ubuntu ffmpeg package to use video or camera capture"
    );
    let mut command = Command::new("/usr/bin/prlimit");
    command
        .env_clear()
        .env("LC_ALL", "C")
        .env("OPENBLAS_NUM_THREADS", "1")
        .stdin(Stdio::null())
        .args([
            "--as=1610612736",
            "--cpu=12",
            "--nofile=64",
            "--fsize=16777216",
            "--core=0",
            "--",
            program,
            "-v",
            "quiet",
        ]);
    if !probe {
        command.args([
            "-nostdin",
            "-filter_threads",
            "1",
            "-filter_complex_threads",
            "1",
        ]);
    }
    Ok(command)
}

pub(super) fn still_output(command: &mut Command) {
    command.args([
        "-frames:v",
        "1",
        "-fps_mode",
        "passthrough",
        "-c:v",
        "png",
        "-pix_fmt",
        "rgb24",
        "-threads",
        "1",
        "-f",
        "image2pipe",
        "pipe:1",
    ]);
}

fn read_output(mut file: File, limit: u64) -> Result<Vec<u8>> {
    let len = file.metadata()?.len();
    ensure!(len <= limit, "Media output too large");
    file.rewind()?;
    let mut bytes = Vec::with_capacity(len as usize);
    file.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= limit, "Media output too large");
    Ok(bytes)
}

pub(super) fn run(
    command: &mut Command,
    cancel: &AtomicBool,
    deadline: Instant,
    max_bytes: u64,
    failed: &'static str,
) -> Result<(Vec<u8>, Vec<u8>)> {
    // Anonymous files avoid a deadlock if one stream fills while we're
    // waiting on the other. RLIMIT_FSIZE also applies between polls.
    let deadline = deadline.min(Instant::now() + WORKER_TIME);
    checkpoint(cancel, deadline)?;
    let out = tempfile::tempfile()?;
    let clock = tempfile::tempfile()?;
    let mut child = command
        .stdout(Stdio::from(out.try_clone()?))
        .stderr(Stdio::from(clock.try_clone()?))
        .spawn()
        .context(
            "Cannot start a media worker. Install the Ubuntu util-linux and ffmpeg packages.",
        )?;
    let result = (|| -> Result<_> {
        loop {
            checkpoint(cancel, deadline)?;
            if let Some(status) = child.try_wait()? {
                return Ok(status);
            }
            ensure!(
                out.metadata()?.len() <= max_bytes && clock.metadata()?.len() <= MAX_LOG_BYTES,
                "Media output too large"
            );
            thread::sleep(Duration::from_millis(10));
        }
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    ensure!(result?.success(), "{failed}");
    // Never surface raw ffmpeg logs. They can contain private names and tags.
    Ok((
        read_output(out, max_bytes)?,
        read_output(clock, MAX_LOG_BYTES)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[test]
    fn cancellation_and_deadline_terminate_running_child() {
        let cancel = AtomicBool::new(false);
        for timeout in [false, true] {
            cancel.store(false, Ordering::Relaxed);
            // A sleeping child needs neither an input source nor a camera.
            let mut command = Command::new("/usr/bin/sleep");
            command.arg("5");
            let start = Instant::now();
            let deadline = start
                + if timeout {
                    Duration::from_millis(75)
                } else {
                    Duration::from_secs(10)
                };
            let result = thread::scope(|scope| {
                if !timeout {
                    scope.spawn(|| {
                        thread::sleep(Duration::from_millis(75));
                        cancel.store(true, Ordering::Relaxed);
                    });
                }
                run(&mut command, &cancel, deadline, 1000, "failed")
            });
            let expected = if timeout { "timed out" } else { "canceled" };
            assert!(result.unwrap_err().to_string().contains(expected));
            assert!(start.elapsed() < Duration::from_secs(3));
        }
    }
}
