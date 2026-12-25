//! The native CAD kernel runs in a separate, resource-limited process.
use crate::{ImportedPart, MAX_PARTS};
use anyhow::{bail, ensure, Context, Result};
use layerwork_domain::{Mesh, MAX_TRIANGLES};
use std::{
    collections::HashMap,
    io::{BufReader, Read, Seek, Write},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

pub fn convert(bytes: &[u8], cancelled: &AtomicBool) -> Result<Vec<ImportedPart>> {
    // Resolve beside the executable, never against a project or the PATH.
    let exe = std::env::current_exe()?;
    let mut directory = exe.parent().context("Cannot locate the STEP adapter")?;
    if cfg!(test) && directory.ends_with("deps") {
        directory = directory.parent().context("Cannot locate the test build")?;
    }
    let mut input = tempfile::tempfile()?;
    input.write_all(bytes)?;
    input.rewind()?;
    let mut output = tempfile::tempfile()?;
    let mut command = Command::new(directory.join("layerwork-step"));
    command.env_clear().current_dir("/");
    if let Some(paths) = std::env::var_os("LD_LIBRARY_PATH") {
        command.env("LD_LIBRARY_PATH", paths);
    }
    let mut child = command
        .stdin(input)
        .stdout(output.try_clone()?)
        .stderr(Stdio::null())
        .spawn()
        .context("STEP adapter unavailable. Install the complete Layerwork package or build layerwork-step")?;
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if cancelled.load(Ordering::Relaxed) || start.elapsed() > Duration::from_secs(35) {
            let _ = child.kill();
            child.wait()?;
            ensure!(!cancelled.load(Ordering::Relaxed), "Import canceled");
            bail!("STEP conversion timed out. Simplify the model and try again.");
        }
        thread::sleep(Duration::from_millis(25));
    };
    match status.code() {
        Some(0) => (),
        Some(2) => bail!("Cannot parse this STEP file"),
        Some(3) => bail!("STEP file lacks a recognized length unit"),
        Some(4) => bail!("Incomplete STEP assembly or no transferable solids"),
        Some(5) => bail!("Cannot write STEP geometry. Check free temporary disk space."),
        Some(6) => bail!("STEP exceeds 512 solids"),
        Some(7) => bail!("Invalid STEP solid or more than 250,000 triangles required"),
        Some(127) => bail!("Install the Open CASCADE runtime for STEP import"),
        _ => bail!(
            "STEP converter failed or exceeded its resource limits. Try a smaller, valid solid."
        ),
    }
    output.rewind()?;
    decode(BufReader::new(output))
}

fn decode(mut input: impl Read) -> Result<Vec<ImportedPart>> {
    let mut header = [0; 4];
    input.read_exact(&mut header)?;
    ensure!(&header == b"LWS1", "Unsupported STEP converter version");
    let mut parts = Vec::new();
    let mut remaining = MAX_TRIANGLES;
    loop {
        input.read_exact(&mut header)?;
        let faces = u32::from_le_bytes(header) as usize;
        if faces == 0 {
            break;
        }
        ensure!(parts.len() < MAX_PARTS, "Too many converted solids");
        remaining = remaining
            .checked_sub(faces)
            .context("STEP triangle budget exceeded")?;
        let mut indices = HashMap::new();
        let mut vertices = Vec::new();
        let mut triangles = Vec::with_capacity(faces);
        for _ in 0..faces {
            let mut triangle = [0; 3];
            for index in &mut triangle {
                let mut vertex = [0.; 3];
                for component in &mut vertex {
                    let mut value = [0; 8];
                    input.read_exact(&mut value)?;
                    *component = f64::from_le_bytes(value);
                    ensure!(
                        component.is_finite() && component.abs() <= 1e8,
                        "Invalid STEP vertex"
                    );
                }
                // Adjacent OCCT faces often return distinct floating-point
                // samples of the same seam. Weld at kernel precision (mm).
                let key = vertex.map(|v| (v * 1e7).round() as i64);
                *index = *indices.entry(key).or_insert_with(|| {
                    vertices.push(vertex);
                    (vertices.len() - 1) as u32
                });
            }
            triangles.push(triangle);
        }
        let mesh = Mesh {
            vertices,
            triangles,
        };
        mesh.validate().map_err(anyhow::Error::msg)?;
        parts.push(ImportedPart {
            name: format!("Solid {}", parts.len() + 1),
            mesh,
        });
    }
    ensure!(
        !parts.is_empty() && input.read(&mut header)? == 0,
        "Invalid STEP result"
    );
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn rejects_invalid_helper_responses() {
        for malformed in [
            &b"LWS0"[..],
            b"LWS1\0\0\0\0",
            b"LWS1\x01\0\0\0",
            b"LWS1\xff\xff\xff\xff",
        ] {
            assert!(decode(malformed).is_err());
        }
    }

    #[test]
    #[ignore = "build the isolated Open CASCADE helper first (docs/import.md)"]
    fn step_inch_assembly_and_malformed_input() -> Result<()> {
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/blocks.step");
        let result = crate::read(&fixture, 42.)?;
        assert_eq!(result.parts.len(), 2);
        assert_eq!(result.bytes, std::fs::read(fixture)?);
        assert!(result.warnings.iter().any(|w| w.contains("tessellated")));
        for (i, part) in result.parts.iter().enumerate() {
            assert_eq!(part.mesh.triangles.len(), 12);
            assert_eq!(part.mesh.vertices.len(), 8);
            for (axis, offset) in [50.8, 25.4, 0.].iter().enumerate() {
                let low = part
                    .mesh
                    .vertices
                    .iter()
                    .map(|p| p[axis])
                    .fold(f64::INFINITY, f64::min);
                let high = part
                    .mesh
                    .vertices
                    .iter()
                    .map(|p| p[axis])
                    .fold(f64::NEG_INFINITY, f64::max);
                assert!((low - i as f64 * offset).abs() < 1e-6);
                assert!((high - low - [25.4, 12.7, 6.35][axis]).abs() < 1e-6);
            }
        }
        assert!(convert(b"invalid STEP", &AtomicBool::new(false)).is_err());
        Ok(())
    }
}
