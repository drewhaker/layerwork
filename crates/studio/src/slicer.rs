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
}

impl Slicer {
    pub const ALL: [Self; 2] = [Self::BambuStudio, Self::PrusaSlicer];

    pub const fn environment(self) -> &'static str {
        match self {
            Self::BambuStudio => "LAYERWORK_STUDIO",
            Self::PrusaSlicer => "LAYERWORK_PRUSASLICER",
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
        }
    }

    pub const fn max_plates(self) -> usize {
        match self {
            Self::BambuStudio => 36,
            Self::PrusaSlicer => 9,
        }
    }

    pub const fn material_limit(printer: Printer) -> usize {
        match printer {
            Printer::PrusaMk4SMmu3 | Printer::PrusaXl5 => 5,
            Printer::PrusaXl2 => 2,
            _ => match Self::for_printer(printer) {
                Self::BambuStudio => MAX_PROJECT_FILAMENTS,
                Self::PrusaSlicer => 1,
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
        }
    }
}
