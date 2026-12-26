use super::Plate;
use anyhow::{ensure, Context, Result};
use layerwork_domain::{Hardware, Printer};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Resolved settings in `Plate::materials` order. Never inferred from tray IDs.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct FilamentSettings {
    pub first_nozzle_c: u16,
    pub first_bed_c: u16,
    pub flow_ratio: f64,
    pub cooling_percent: u8,
    pub max_volumetric_mm3_s: f64,
    /// A request to apply K. Bambu printers require a separate calibration.
    pub measured_k: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ProcessSettings {
    pub layer_height_mm: f64,
    pub inner_wall_mm_s: f64,
    pub first_layer_mm_s: f64,
    pub brim_mm: f64,
    pub support: bool,
    pub prime_tower: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ExportSettings {
    #[serde(default, skip_serializing_if = "Hardware::is_default")]
    pub hardware: Hardware,
    pub filaments: Vec<FilamentSettings>,
    pub process: ProcessSettings,
    /// Each ordered list of part IDs becomes one multipart build object.
    /// Ungrouped parts retain their own build items.
    pub groups: Vec<Vec<String>>,
}

impl ExportSettings {
    pub(crate) fn check(&self, plate: &Plate) -> Result<()> {
        let printer = Printer::from_studio_name(&plate.printer).context("Unknown printer")?;
        ensure!(
            self.hardware.surface.supports(printer),
            "{} does not support {}",
            plate.printer,
            self.hardware.surface.label()
        );
        ensure!(
            self.filaments.len() == plate.materials.len(),
            "Expected one set of filament settings per project material"
        );
        for (material, profile) in plate.materials.iter().zip(&self.filaments) {
            ensure!(
                material.bed_c == plate.materials[0].bed_c
                    && profile.first_bed_c == self.filaments[0].first_bed_c,
                "Review a common bed temperature for each printing stage"
            );
            ensure!(
                (1..=300).contains(&profile.first_nozzle_c)
                    && (1..=100).contains(&profile.first_bed_c),
                "{}: first layer temperature outside supported bounds",
                material.name
            );
            ensure!(
                profile.flow_ratio > 0. && profile.flow_ratio <= 2.,
                "{}: flow ratio must be positive and at most 2",
                material.name
            );
            ensure!(
                profile.cooling_percent <= 100,
                "{}: cooling must be 0–100%",
                material.name
            );
            ensure!(
                profile.max_volumetric_mm3_s > 0. && profile.max_volumetric_mm3_s <= 200.,
                "{}: maximum volumetric flow must be positive and at most 200 mm³/s",
                material.name
            );
            ensure!(profile.measured_k.is_none(),
                "{}: keep measured K as an observation. The A1 and A1 mini do not accept K overrides through Studio project settings.",material.name);
        }
        let p = &self.process;
        let nozzle = self.hardware.nozzle;
        let range = nozzle.layer_heights_mm();
        ensure!(
            range.contains(&p.layer_height_mm),
            "Use a layer height of {}–{} mm with the {} mm nozzle",
            range.start(),
            range.end(),
            nozzle.mm()
        );
        ensure!(
            [p.inner_wall_mm_s, p.first_layer_mm_s]
                .iter()
                .all(|&speed| speed > 0. && speed <= 500.),
            "Use positive wall and first layer speeds up to 500 mm/s"
        );
        ensure!(
            (0.0..=100.).contains(&p.brim_mm),
            "Use a brim width of 0–100 mm"
        );
        Ok(())
    }
}

/// Mesh resource IDs are one-based part indices. Assembly IDs follow the last
/// mesh. This keeps every component reference internal to the same 3MF model.
pub(crate) struct BuildObject {
    pub id: usize,
    pub members: Vec<usize>,
}

pub(crate) fn objects(plate: &Plate, groups: &[Vec<String>]) -> Result<Vec<BuildObject>> {
    let lookup: HashMap<_, _> = plate
        .parts
        .iter()
        .enumerate()
        .map(|(i, p)| (&p.id, i))
        .collect();
    let mut grouped = vec![false; plate.parts.len()];
    let mut objects = Vec::new();
    for (group_index, ids) in groups.iter().enumerate() {
        ensure!(
            ids.len() >= 2 && ids.len() <= plate.parts.len(),
            "A multipart object needs at least two distinct parts"
        );
        let mut members = Vec::with_capacity(ids.len());
        for id in ids {
            let index = *lookup
                .get(id)
                .context("A multipart object refers to a missing part")?;
            ensure!(
                !grouped[index],
                "Each part may appear in only one multipart object"
            );
            grouped[index] = true;
            members.push(index);
        }
        objects.push(BuildObject {
            id: plate.parts.len() + group_index + 1,
            members,
        });
    }
    for (index, used) in grouped.into_iter().enumerate() {
        if !used {
            objects.push(BuildObject {
                id: index + 1,
                members: vec![index],
            });
        }
    }
    objects.sort_by_key(|obj| obj.members[0]);
    Ok(objects)
}
