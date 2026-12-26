//! The native CAD kernel runs in a separate, resource-limited process.
use crate::{ImportedPart, MAX_PARTS};
use anyhow::{bail, ensure, Context, Result};
use layerwork_domain::{Mesh, MAX_TRIANGLES};
use std::{
    collections::HashMap,
    fs::File,
    io::{BufReader, Read, Seek, Write},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

// LWS1 header, one count per solid, 9 little-endian f64s per triangle, EOF.
const MAX_OUTPUT: u64 = 72 * 1024 * 1024;
const _: () = assert!(8 + MAX_PARTS * 4 + MAX_TRIANGLES * 72 <= MAX_OUTPUT as usize);
const DEADLINE: Duration = Duration::from_secs(35);
const MISSING: &str = "STEP adapter unavailable. Install the complete Layerwork package or build layerwork-step beside the application.";

fn adapter(exe: &Path) -> Result<PathBuf> {
    // Resolve beside the executable, never against a project or the PATH.
    let mut directory = exe.parent().context("Cannot locate the STEP adapter")?;
    if cfg!(test) && directory.ends_with("deps") {
        directory = directory.parent().context("Cannot locate the test build")?;
    }
    let path = directory.join(format!("layerwork-step{}", std::env::consts::EXE_SUFFIX));
    ensure!(path.is_file(), MISSING);
    Ok(path)
}

fn check_limits(output: &File, cancelled: &AtomicBool, elapsed: Duration) -> Result<()> {
    ensure!(!cancelled.load(Ordering::Relaxed), "Import canceled");
    ensure!(
        elapsed < DEADLINE,
        "STEP conversion timed out. Simplify the model and try again."
    );
    ensure!(
        output.metadata()?.len() <= MAX_OUTPUT,
        "STEP conversion exceeds 72 MiB"
    );
    Ok(())
}

fn wait(child: &mut Child, output: &File, cancelled: &AtomicBool) -> Result<ExitStatus> {
    let start = Instant::now();
    loop {
        let status = child.try_wait()?;
        // Check even on the final iteration, when no further writes are possible.
        check_limits(output, cancelled, start.elapsed())?;
        if let Some(status) = status {
            return Ok(status);
        }
        thread::sleep(Duration::from_millis(25));
    }
}

pub fn convert(bytes: &[u8], cancelled: &AtomicBool) -> Result<Vec<ImportedPart>> {
    ensure!(!cancelled.load(Ordering::Relaxed), "Import canceled");
    let helper = adapter(&std::env::current_exe()?)?;
    let mut input = tempfile::tempfile()?;
    input.write_all(bytes)?;
    input.rewind()?;
    let mut output = tempfile::tempfile()?;
    let mut command = Command::new(helper);
    command.env_clear();
    #[cfg(windows)]
    let scratch = tempfile::tempdir()?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Keep relative file access away from the project and inherit no
        // program search path. The STEP DLLs ship alongside the executable.
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        command
            .current_dir(scratch.path())
            .creation_flags(CREATE_NO_WINDOW);
        if let Some(root) = std::env::var_os("SystemRoot") {
            command.env("SystemRoot", root);
        }
    }
    #[cfg(not(windows))]
    command.current_dir("/");
    #[cfg(target_os = "linux")]
    if let Some(paths) = std::env::var_os("LD_LIBRARY_PATH") {
        command.env("LD_LIBRARY_PATH", paths);
    }
    let mut child = command
        .stdin(input)
        .stdout(output.try_clone()?)
        .stderr(Stdio::null())
        .spawn()
        .context(MISSING)?;
    let status = wait(&mut child, &output, cancelled).inspect_err(|_| {
        let _ = child.kill();
        let _ = child.wait();
    })?;
    match status.code() {
        Some(0) => (),
        Some(2) => bail!("Cannot parse this STEP file"),
        Some(3) => bail!("STEP file lacks a recognized length unit"),
        Some(4) => bail!("Incomplete STEP assembly or no transferable solids"),
        Some(5) => bail!("Cannot write STEP geometry. Check free temporary disk space."),
        Some(6) => bail!("STEP exceeds 512 solids"),
        Some(7) => bail!("A STEP solid is invalid or requires more than 1,000,000 triangles. Repair the solid or export a simpler model."),
        Some(8) => bail!("The STEP converter could not run within its resource limits"),
        Some(127) => bail!("Install the Open CASCADE runtime for STEP import"),
        #[cfg(windows)]
        Some(code) if matches!(code as u32, 0xc0000135 | 0xc0000139 | 0xc000007b) => {
            bail!("Missing or incompatible STEP runtime DLLs. Reinstall the complete Layerwork package.")
        }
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
            .context("This STEP exceeds 1,000,000 triangles. Export a lower-detail model or import fewer parts at once.")?;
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
    #[test]
    fn locates_only_the_platform_specific_companion_beside_the_app() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path().join("Layerwork · 設計");
        std::fs::create_dir(&dir)?;
        let app = dir.join("Layerwork");
        let name = if cfg!(windows) {
            "layerwork-step.exe"
        } else {
            "layerwork-step"
        };
        std::fs::write(root.path().join(name), b"outside")?;
        assert_eq!(adapter(&app).unwrap_err().to_string(), MISSING);
        let helper = dir.join(name);
        std::fs::write(&helper, b"adjacent")?;
        assert_eq!(adapter(&app)?, helper);
        assert_eq!(adapter(&dir.join("deps").join("unit-test"))?, helper);
        Ok(())
    }

    #[test]
    fn rejects_late_oversize_and_cancelled_step_results() -> Result<()> {
        let file = tempfile::tempfile()?;
        let cancelled = AtomicBool::new(false);
        file.set_len(MAX_OUTPUT)?;
        check_limits(&file, &cancelled, Duration::ZERO)?;
        assert!(check_limits(&file, &cancelled, DEADLINE).is_err());
        file.set_len(MAX_OUTPUT + 1)?;
        assert!(check_limits(&file, &cancelled, Duration::ZERO).is_err());
        file.set_len(0)?;
        cancelled.store(true, Ordering::Relaxed);
        assert!(check_limits(&file, &cancelled, Duration::ZERO).is_err());
        Ok(())
    }

    #[test]
    fn converted_solids_share_the_same_budget_and_keep_millimeters() -> Result<()> {
        let count = 300_000u32;
        let mut input = b"LWS1".to_vec();
        input.extend_from_slice(&count.to_le_bytes());
        let facet: Vec<_> = [0_f64, 0., 0., 5., 0., 0., 0., 2.5, 0.]
            .into_iter()
            .flat_map(f64::to_le_bytes)
            .collect();
        input.extend_from_slice(&facet.repeat(count as usize));
        input.extend_from_slice(&0u32.to_le_bytes());
        let solids = decode(&input[..])?;
        assert_eq!(solids[0].mesh.triangles.len(), count as usize);
        assert_eq!(solids[0].mesh.vertices[2], [0., 2.5, 0.]);
        input.truncate(input.len() - 4);
        input.extend_from_slice(&700_001u32.to_le_bytes());
        assert!(decode(&input[..])
            .unwrap_err()
            .to_string()
            .contains("1,000,000 triangles"));
        Ok(())
    }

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
        let root = tempfile::tempdir()?;
        let selected = root.path().join("Équerre · 部品.STP");
        std::fs::copy(&fixture, &selected)?;
        let result = crate::read(&selected, 42.)?;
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
