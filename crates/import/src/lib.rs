//! Read only geometry from user-selected files. The caller can inspect all
//! conversion warnings before retaining the original and accepting a draft.
use anyhow::{bail, ensure, Context, Result};
use layerwork_domain::{import_stl, Mesh, MAX_STL_BYTES};
use std::{
    fs::File,
    io::Read,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

mod mappings;
mod package;
mod step;
mod threemf;

const MAX_PARTS: usize = 512;

#[derive(Debug)]
pub struct Imported {
    pub bytes: Vec<u8>,
    pub parts: Vec<ImportedPart>,
    pub warnings: Vec<String>,
    pub metadata: Metadata,
}

/// Optional, unverified statements embedded in the model. The caller decides
/// which origins can be saved or opened. No URL is followed while decoding.
#[derive(Default, Debug)]
pub struct Metadata {
    pub designer: String,
    pub license: String,
    pub origin: String,
    pub printer: String,
    pub filament: String,
    pub process: String,
    pub version: String,
    /// One entry per expanded mesh. Plate 0 denotes the first source plate.
    pub assignments: Vec<Assignment>,
}

#[derive(Debug, Default, Clone)]
pub struct Assignment {
    pub plate: usize,
    pub color: Option<String>,
}

#[derive(Debug)]
pub struct ImportedPart {
    pub name: String,
    /// Assembled coordinates in millimeters, including instance transforms.
    pub mesh: Mesh,
}

/// The explicit scale is used only for STL, which carries no length unit.
pub fn read(path: &Path, scale_mm: f64) -> Result<Imported> {
    read_cancellable(path, scale_mm, &AtomicBool::new(false))
}

/// Cancellation prevents publication of partial results and terminates a
/// running Open CASCADE converter. The flag belongs to one import request.
pub fn read_cancellable(path: &Path, scale_mm: f64, cancelled: &AtomicBool) -> Result<Imported> {
    ensure!(!cancelled.load(Ordering::Relaxed), "Import canceled");
    ensure!(path.metadata()?.is_file(), "Choose a regular model file");
    let file = File::open(path).context("Open the selected model file")?;
    let size = file.metadata()?.len();
    ensure!(size <= MAX_STL_BYTES as u64, "Model exceeds 64 MiB");
    let mut bytes = Vec::with_capacity(size as usize);
    file.take(MAX_STL_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    read_bytes(path, bytes, scale_mm, cancelled)
}

/// Read a downloaded model with the same limits and converters as a local
/// file. The name selects the format and is never opened as a path.
pub fn read_bytes(
    path: &Path,
    bytes: Vec<u8>,
    scale_mm: f64,
    cancelled: &AtomicBool,
) -> Result<Imported> {
    ensure!(!cancelled.load(Ordering::Relaxed), "Import canceled");
    ensure!(bytes.len() <= MAX_STL_BYTES, "Model exceeds 64 MiB");
    let extension = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    let mut warnings = Vec::new();
    let mut metadata = Metadata::default();
    let parts = match extension.as_str() {
        "stl" => vec![ImportedPart {
            name: path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            mesh: import_stl(&bytes, scale_mm).map_err(anyhow::Error::msg)?,
        }],
        "3mf" => threemf::parse(&bytes, &mut warnings, &mut metadata)?,
        "step" | "stp" => {
            warnings.push("STEP solids are tessellated in millimeters. CAD history, surface-only geometry, annotations and materials are omitted.".into());
            step::convert(&bytes, cancelled)?
        }
        _ => bail!("Choose an STL, 3MF or STEP model"),
    };
    ensure!(!cancelled.load(Ordering::Relaxed), "Import canceled");
    Ok(Imported {
        bytes,
        parts,
        warnings,
        metadata,
    })
}
