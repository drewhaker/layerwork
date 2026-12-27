//! Generate editable build plates and request a local slicer launch.
use anyhow::{bail, ensure, Context, Result};
use layerwork_domain::{Printer, FIT_EPSILON};
use layerwork_fs::{command_path, is_plain_file, open_regular, rename_noreplace, sync_directory};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::Duration,
};
use uuid::Uuid;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

mod discovery;
mod native;
mod package;
pub use native::{write_native, NativePlate};
mod plan;
mod prusa;
mod slicer;
pub use slicer::{Capabilities, Slicer};
mod settings;
mod verify;
pub use discovery::{default_executable, validate_executable};
pub use settings::{ExportSettings, FilamentSettings, ProcessSettings};

/// Resolve the same native executable used for a GUI launch, including a
/// macOS application bundle. This does not execute the program.
pub fn executable_path(path: &Path) -> Result<PathBuf> {
    discovery::launch_path(path)
}

/// Bambu Studio's MAX_PHYSICAL_FILAMENT_COUNT (Model.hpp, 9d78c04efd9d).
/// Each distinct revision gets a project index, independent of loaded trays.
pub const MAX_PROJECT_FILAMENTS: usize = 32;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Plate {
    pub project_id: String,
    pub revision: String,
    pub printer: String,
    pub materials: Vec<Material>,
    pub parts: Vec<Part>,
    pub outer_wall_mm_s: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Material {
    pub revision: String,
    pub name: String,
    pub family: String,
    pub color: String,
    pub nozzle_c: u16,
    pub bed_c: u16,
    /// A suggested physical tray (1–4). None means an external spool for a
    /// single-filament project, or an unassigned tray for multiple filaments.
    pub slot: Option<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Part {
    pub id: String,
    pub name: String,
    pub vertices: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
    /// Index into Plate.materials, independent of the suggested physical slot.
    pub material: usize,
}

#[derive(Debug)]
pub struct Artifact {
    pub path: PathBuf,
    pub sha256: String,
    pub manifest: Value,
}

fn valid_label(s: &str) -> bool {
    !s.trim().is_empty()
        && s.len() <= 1024
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}'))
}

fn check(p: &Plate, settings: Option<&ExportSettings>) -> Result<Printer> {
    let printer = Printer::from_studio_name(&p.printer).context("Unknown printer")?;
    let limits = printer.volume_mm();
    ensure!(
        valid_label(&p.project_id) && valid_label(&p.revision),
        "Missing or invalid snapshot identifiers"
    );
    ensure!(
        !p.parts.is_empty() && p.parts.len() <= 1024,
        "Plate must contain 1–1024 parts"
    );
    ensure!(
        (1..=MAX_PROJECT_FILAMENTS).contains(&p.materials.len()),
        "Choose 1–{MAX_PROJECT_FILAMENTS} project filaments"
    );
    ensure!(
        p.outer_wall_mm_s > 0. && p.outer_wall_mm_s <= 500.,
        "Invalid outer wall speed"
    );
    let mut slots = HashSet::new();
    let mut revisions = HashSet::new();
    for m in &p.materials {
        ensure!(
            revisions.insert(&m.revision),
            "Use a single slot for each material revision"
        );
        ensure!(
            [&m.name, &m.family, &m.revision]
                .iter()
                .all(|s| valid_label(s)),
            "Incomplete material identity"
        );
        ensure!(
            m.color.len() == 7
                && m.color.starts_with('#')
                && m.color[1..].bytes().all(|c| c.is_ascii_hexdigit()),
            "Expected #RRGGBB"
        );
        ensure!(
            (1..=300).contains(&m.nozzle_c) && (1..=100).contains(&m.bed_c),
            "Temperature outside supported bounds"
        );
        if let Some(slot) = m.slot {
            ensure!(
                (1..=4).contains(&slot) && slots.insert(slot),
                "Invalid or duplicate AMS slot"
            );
        }
    }
    if let Some(options) = settings {
        options.check(p, printer)?;
    }
    let brim = settings.map_or(0., |s| s.process.brim_mm);
    let mut ids = HashSet::new();
    let mut triangles = 0;
    let mut vertices = 0;
    for part in &p.parts {
        ensure!(
            valid_label(&part.id) && ids.insert(&part.id) && valid_label(&part.name),
            "Invalid or duplicate part identifier or name"
        );
        ensure!(
            part.material < p.materials.len(),
            "Unknown material assignment"
        );
        triangles += part.triangles.len();
        vertices += part.vertices.len();
        ensure!(
            triangles <= 1_000_000 && vertices <= 3_000_000 && !part.triangles.is_empty(),
            "Empty or oversized plate"
        );
        ensure!(
            part.vertices
                .iter()
                .all(|point| point.iter().zip(limits).all(|(value, limit)| {
                    (-FIT_EPSILON..=limit + FIT_EPSILON).contains(value)
                })),
            "{} exceeds the {} printer envelope",
            part.name,
            p.printer
        );
        for face in &part.triangles {
            ensure!(
                face.iter().all(|&i| (i as usize) < part.vertices.len()),
                "Triangle refers to missing vertex"
            );
            let [a, b, c] = face.map(|i| part.vertices[i as usize]);
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            ensure!(
                [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0]
                ]
                .iter()
                .any(|&x| x != 0.),
                "Degenerate triangle"
            );
        }
        ensure!(
            printer
                .avoids_excluded_corner(&part.vertices, brim)
                .map_err(anyhow::Error::msg)?,
            "{} or its brim overlaps the reserved front-left corner on {}",
            part.name,
            p.printer
        );
    }
    Ok(printer)
}

fn checksum(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    let mut file = open_regular(path)?;
    let mut buffer = [0u8; 16384];
    loop {
        let count = match file.read(&mut buffer) {
            Ok(count) => count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error.into()),
        };
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok(hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

pub fn write_project(dir: &Path, plate: &Plate) -> Result<Artifact> {
    write_project_tracked(dir, plate, None, |_| Ok(()))
}

pub fn write_project_with(
    dir: &Path,
    plate: &Plate,
    settings: &ExportSettings,
) -> Result<Artifact> {
    write_project_tracked(dir, plate, Some(settings), |_| Ok(()))
}

/// The callback receives a checked artifact with its final path and digest
/// immediately before the staged directory is published. A callback error
/// discards the staging directory, allowing the caller to cancel or journal.
pub fn write_project_tracked(
    dir: &Path,
    plate: &Plate,
    settings: Option<&ExportSettings>,
    before_publish: impl FnOnce(&Artifact) -> Result<()>,
) -> Result<Artifact> {
    publish(dir, plan::Project::single(plate, settings)?, before_publish)
}

/// Export one project with globally numbered resources and material profiles.
/// Input order determines the plate numbers shown in Studio, starting at one.
pub fn write_plates_tracked(
    dir: &Path,
    plates: &[(Plate, ExportSettings)],
    before_publish: impl FnOnce(&Artifact) -> Result<()>,
) -> Result<Artifact> {
    if let [(plate, settings)] = plates {
        return write_project_tracked(dir, plate, Some(settings), before_publish);
    }
    publish(dir, plan::Project::multiple(plates)?, before_publish)
}

fn publish(
    dir: &Path,
    project: plan::Project<'_>,
    before_publish: impl FnOnce(&Artifact) -> Result<()>,
) -> Result<Artifact> {
    fs::create_dir_all(dir)?;
    // The export journal records a canonical destination. Use that same
    // spelling in the receipt, return value and any post-publication errors,
    // including for macOS paths under /var (an alias of /private/var).
    let dir = dir.canonicalize()?;
    let temp = tempfile::tempdir_in(&dir)?;
    let id = Uuid::new_v4().to_string();
    let name = format!("plate-{id}.3mf");
    let staging = temp.path().join(&name);
    let mut zip = ZipWriter::new(File::create_new(&staging)?);
    let slicer = Slicer::for_printer(project.printer);
    for (name, data) in slicer.files(&project)? {
        zip.start_file(
            name,
            // The original exporter wrote Unix metadata on every host.
            // A platform-dependent producer byte breaks receipt replay.
            SimpleFileOptions::default()
                .system(zip::System::Unix)
                .compression_method(CompressionMethod::Deflated),
        )?;
        zip.write_all(data.as_bytes())?;
    }
    let mut file = zip.finish()?;
    // Receipts include the ZIP producer version. Keep the original 4.6
    // designation in our own central directory so existing exports replay
    // byte for byte. The required extraction version remains unchanged.
    let directory = zip::ZipArchive::new(open_regular(&staging)?)?;
    for index in 0..directory.len() {
        let header = directory.by_index_data(index)?.central_header_start();
        file.seek(SeekFrom::Start(header + 4))?;
        file.write_all(&[46])?;
    }
    drop(directory);
    file.sync_all()?;
    drop(file);
    verify::read_back(&staging, &project)?;
    let sha256 = checksum(&staging)?;
    let mut assignments = Vec::new();
    let multi = project.beds.len() > 1;
    for object in &project.objects {
        for (volume, &index) in object.members.iter().enumerate() {
            let p = &project.parts[index];
            let mut entry =
                json!({"part":p.part.id,"object_id":object.id,"material_index":p.material+1});
            if slicer == Slicer::PrusaSlicer {
                entry["volume_index"] = json!(volume);
            } else if project.settings.is_some() {
                entry["mesh_id"] = json!(index + 1);
            }
            if multi {
                entry["plate"] = json!(p.bed + 1);
            }
            assignments.push(entry);
        }
    }
    let serializer = if slicer == Slicer::PrusaSlicer {
        "layerwork-prusa-v1"
    } else if multi {
        "layerwork-multiplate-v3"
    } else if project.settings.is_some() {
        "layerwork-multipart-v2"
    } else {
        "layerwork-single-plate-v1"
    };
    let mut manifest = json!({
        "export_id":id, "exporter_version":env!("CARGO_PKG_VERSION"), "serializer":serializer,
        "file":name, "sha256":sha256, "project_id":project.project_id, "revision":project.revision,
        "printer":project.printer.studio_name(), "nozzle_mm":project.hardware().nozzle.mm(), "surface":project.hardware().surface.studio_name(),
        "materials":project.materials, "outer_wall_mm_s":project.outer_wall_mm_s,
        "assignments":assignments, "advisory":"Confirm physical slot assignments and slicer-dependent clearances in Studio."
    });
    if slicer == Slicer::PrusaSlicer {
        manifest["slicer"] = json!(slicer.name());
        manifest["advisory"] = json!("Review the printer preset, sheet, extruder order and clearances in PrusaSlicer before slicing.");
    }
    if project.printer.dual_nozzle() {
        manifest["advisory"] = json!("Confirm nozzle reach, physical slot assignments and slicer-dependent clearances in Studio.");
    }
    if multi {
        manifest["plate_count"] = json!(project.beds.len());
        manifest["plates"] = Value::Array(
            project
                .beds
                .iter()
                .enumerate()
                .map(|(i, bed)| {
                    json!({
                        "plate":i+1, "origin_mm":bed.origin, "groups":bed.groups,
                        "material_indices":bed.materials.iter().map(|n|n+1).collect::<Vec<_>>()
                    })
                })
                .collect(),
        );
    } else {
        manifest["plate"] = json!(1);
    }
    if let Some(s) = &project.settings {
        manifest["settings"] = serde_json::to_value(s)?;
    }
    if slicer == Slicer::BambuStudio && project.materials.len() > 1 {
        // Review information belongs in the receipt. Studio extruder numbers
        // are project indices and must never imply physical tray assignments.
        let unassigned: Vec<_> = project
            .materials
            .iter()
            .enumerate()
            .filter_map(|(i, m)| m.slot.is_none().then_some(i + 1))
            .collect();
        let bed_differs = project
            .materials
            .windows(2)
            .any(|m| m[0].bed_c != m[1].bed_c);
        let first_differs = project.settings.as_ref().map_or(bed_differs, |s| {
            s.filaments
                .windows(2)
                .any(|f| f[0].first_bed_c != f[1].first_bed_c)
        });
        manifest["filament_review"] = json!({
            "filament_count":project.materials.len(),
            "unassigned_material_indices":unassigned,
            "first_layer_bed_temperatures_differ":first_differs,
            "bed_temperatures_differ":bed_differs,
        });
        if let Value::String(advisory) = &mut manifest["advisory"] {
            advisory.push_str(" Multiple filaments. Review compatibility, bed temperatures and purging for each plate before slicing.");
            if !unassigned.is_empty() {
                advisory.push_str(" Assign the remaining filaments in Studio.");
            }
        }
    }
    finish_export(dir, temp, name, sha256, manifest, before_publish)
}

fn finish_export(
    dir: PathBuf,
    temp: tempfile::TempDir,
    name: String,
    sha256: String,
    manifest: Value,
    before_publish: impl FnOnce(&Artifact) -> Result<()>,
) -> Result<Artifact> {
    let id = manifest["export_id"]
        .as_str()
        .context("Missing export identifier")?;
    let mut f = File::create_new(temp.path().join("manifest.json"))?;
    serde_json::to_writer_pretty(&mut f, &manifest)?;
    f.sync_all()?;
    drop(f);
    sync_directory(temp.path())?;
    let dest = dir.join(id);
    let artifact = Artifact {
        path: dest.join(&name),
        sha256,
        manifest,
    };
    before_publish(&artifact)?;
    rename_noreplace(temp.path(), &dest)?;
    let _ = temp.keep();
    sync_directory(&dir)?;
    Ok(artifact)
}

fn launch_command(executable: &Path, project: &Path) -> Result<Command> {
    let mut command = Command::new(discovery::launch_path(executable)?);
    command.arg(command_path(project).as_os_str());
    Ok(command)
}

pub fn launch(executable: &Path, project: &Path, expected_sha256: &str) -> Result<()> {
    ensure!(
        is_plain_file(project),
        "Choose a regular Studio project file"
    );
    let path = project.canonicalize()?;
    ensure!(
        checksum(&path)? == expected_sha256,
        "Export checksum changed; generate a fresh export"
    );
    let mut child = launch_command(executable, &path)?
        .spawn()
        .context("Could not launch Studio. Locate the executable and retry the saved export")?;
    thread::sleep(Duration::from_millis(250));
    if let Some(status) = child.try_wait()? {
        ensure!(
            status.success(),
            "Studio exited immediately ({status}); retry the saved export"
        );
    } else {
        thread::spawn(move || {
            let _ = child.wait();
        });
    }
    Ok(())
}

#[cfg(test)]
mod checksum_tests {
    #[test]
    fn checksum_matches_standard_sha256_across_multiple_buffers() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("data");
        std::fs::write(&path, vec![b'a'; 40_000])?;
        assert_eq!(
            super::checksum(&path)?,
            "72a2f8d2643328a2e03dcb1b66fdc6610b95ba3019d88d8849ce060d0be634ce"
        );
        Ok(())
    }
}
