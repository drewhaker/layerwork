//! The supported target controls the project dialect, bed layout and launcher.
//! Legacy callers and receipts identify the target by the selected printer.
use super::*;
use layerwork_domain::Brand;

#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    Eq,
    PartialEq,
    Ord,
    PartialOrd,
    serde::Serialize,
    serde::Deserialize,
)]
pub enum Slicer {
    #[default]
    BambuStudio,
    PrusaSlicer,
    OrcaSlicer,
    Cura,
    CrealityPrint,
}

/// Launch support is independent of verified command-line slicing. Core-only
/// adapters deliberately make no claim about a physical printer preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    pub format: &'static str,
    pub max_plates: usize,
    pub max_materials: usize,
    pub printer_preset: bool,
    pub material_settings: bool,
}

impl Slicer {
    pub const ALL: [Self; 5] = [
        Self::BambuStudio,
        Self::PrusaSlicer,
        Self::OrcaSlicer,
        Self::Cura,
        Self::CrealityPrint,
    ];

    pub const fn portable(self) -> bool {
        matches!(self, Self::OrcaSlicer | Self::Cura | Self::CrealityPrint)
    }

    pub fn capabilities(self, printer: Printer) -> Option<Capabilities> {
        if !self.portable() && self != Self::for_printer(printer) {
            return None;
        }
        Some(Capabilities {
            format: match self {
                Self::BambuStudio => "Bambu Studio project 3MF",
                Self::PrusaSlicer => "PrusaSlicer project 3MF",
                _ => "3MF Core objects and base colors",
            },
            max_plates: self.max_plates(),
            max_materials: if self.portable() {
                MAX_PROJECT_FILAMENTS
            } else {
                Self::material_limit(printer)
            },
            printer_preset: !self.portable(),
            material_settings: !self.portable(),
        })
    }

    pub const fn environment(self) -> &'static str {
        match self {
            Self::BambuStudio => "LAYERWORK_STUDIO",
            Self::PrusaSlicer => "LAYERWORK_PRUSASLICER",
            Self::OrcaSlicer => "LAYERWORK_ORCASLICER",
            Self::Cura => "LAYERWORK_CURA",
            Self::CrealityPrint => "LAYERWORK_CREALITY_PRINT",
        }
    }

    pub const fn for_printer(printer: Printer) -> Self {
        match printer.brand() {
            Brand::BambuLab => Self::BambuStudio,
            Brand::Prusa => Self::PrusaSlicer,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::BambuStudio => "Bambu Studio",
            Self::PrusaSlicer => "PrusaSlicer",
            Self::OrcaSlicer => "OrcaSlicer",
            Self::Cura => "UltiMaker Cura",
            Self::CrealityPrint => "Creality Print",
        }
    }

    pub const fn max_plates(self) -> usize {
        match self {
            Self::BambuStudio => 36,
            Self::PrusaSlicer => 9,
            Self::OrcaSlicer | Self::Cura | Self::CrealityPrint => 1,
        }
    }

    pub const fn material_limit(printer: Printer) -> usize {
        match printer {
            Printer::PrusaMk4SMmu3 | Printer::PrusaXl5 => 5,
            Printer::PrusaXl2 => 2,
            _ => match Self::for_printer(printer) {
                Self::BambuStudio => MAX_PROJECT_FILAMENTS,
                _ => 1,
            },
        }
    }

    pub fn default_executable(self) -> PathBuf {
        discovery::detect(self)
    }

    pub(crate) fn origin(self, printer: Printer, index: usize, count: usize) -> [f64; 2] {
        let [w, h] = printer.bed_mm();
        match self {
            Self::BambuStudio => {
                let columns = (count as f64).sqrt().ceil() as usize;
                let row = index / columns;
                [
                    (index % columns) as f64 * (w * 1.2),
                    if row == 0 {
                        0.
                    } else {
                        -(row as f64) * (h * 1.2)
                    },
                ]
            }
            Self::OrcaSlicer | Self::Cura | Self::CrealityPrint => [0., 0.],
            Self::PrusaSlicer => {
                // PrusaSlicer 2.9.8 MultipleBeds::get_bed_translation.
                const GRID: [[u8; 2]; 9] = [
                    [0, 0],
                    [1, 0],
                    [0, 1],
                    [1, 1],
                    [2, 0],
                    [2, 1],
                    [0, 2],
                    [1, 2],
                    [2, 2],
                ];
                let [x, y] = GRID[index];
                let gap = (0.3 * w.hypot(h)).min(100.);
                [f64::from(x) * (w + gap), f64::from(y) * (h + gap)]
            }
        }
    }

    pub(crate) fn files(self, p: &plan::Project<'_>) -> Result<Vec<(&'static str, String)>> {
        match self {
            Self::BambuStudio => package::files(p),
            Self::PrusaSlicer => prusa::files(p),
            _ => bail!("Use the portable 3MF writer for this slicer"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_printer_has_one_project_dialect_and_three_geometry_imports() {
        for printer in Printer::ALL {
            let supported: Vec<_> = Slicer::ALL
                .iter()
                .filter_map(|s| s.capabilities(printer))
                .collect();
            assert_eq!(supported.len(), 4);
            assert_eq!(
                supported
                    .iter()
                    .filter(|c| c.printer_preset && c.material_settings)
                    .count(),
                1
            );
            assert_eq!(
                supported
                    .iter()
                    .filter(|c| !c.material_settings && c.max_plates == 1)
                    .count(),
                3
            );
        }
    }
}
