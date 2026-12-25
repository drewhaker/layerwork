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

mod package;
mod step;
mod threemf;

const MAX_PARTS: usize = 512;

#[derive(Debug)]
pub struct Imported {
    pub bytes: Vec<u8>,
    pub parts: Vec<ImportedPart>,
    pub warnings: Vec<String>,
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
    let mut bytes = Vec::new();
    file.take(MAX_STL_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() <= MAX_STL_BYTES, "Model exceeds 32 MiB");
    let extension = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    let mut warnings = Vec::new();
    let parts = match extension.as_str() {
        "stl" => vec![ImportedPart {
            name: path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            mesh: import_stl(&bytes, scale_mm).map_err(anyhow::Error::msg)?,
        }],
        "3mf" => threemf::parse(&bytes, &mut warnings)?,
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
    })
}
