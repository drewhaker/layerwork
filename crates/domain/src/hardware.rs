//! The printer, build surface and hotend are separate choices. The supported
//! combinations follow the machine catalog. Layer height ranges apply to both slicers.
use super::Printer;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "f64", into = "f64")]
pub enum Nozzle {
    Mm02,
    #[default]
    Mm04,
    Mm06,
    Mm08,
}

impl Nozzle {
    pub const ALL: [Self; 4] = [Self::Mm02, Self::Mm04, Self::Mm06, Self::Mm08];

    pub fn mm(self) -> f64 {
        match self {
            Self::Mm02 => 0.2,
            Self::Mm04 => 0.4,
            Self::Mm06 => 0.6,
            Self::Mm08 => 0.8,
        }
    }

    pub fn layer_heights_mm(self) -> std::ops::RangeInclusive<f64> {
        match self {
            Self::Mm02 => 0.04..=0.14,
            Self::Mm04 => 0.08..=0.28,
            Self::Mm06 => 0.12..=0.42,
            Self::Mm08 => 0.16..=0.56,
        }
    }
}

impl From<Nozzle> for f64 {
    fn from(value: Nozzle) -> Self {
        value.mm()
    }
}

impl TryFrom<f64> for Nozzle {
    type Error = &'static str;
    fn try_from(mm: f64) -> Result<Self, Self::Error> {
        Self::ALL
            .into_iter()
            .find(|n| n.mm() == mm)
            .ok_or("Choose a 0.2, 0.4, 0.6 or 0.8 mm nozzle")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum BuildSurface {
    #[default]
    Textured,
    Smooth,
    SuperTack,
    Cool,
    Engineering,
    Effect,
}

impl BuildSurface {
    pub const ALL: [Self; 6] = [
        Self::Textured,
        Self::Smooth,
        Self::SuperTack,
        Self::Cool,
        Self::Engineering,
        Self::Effect,
    ];

    /// Stored values match Studio's curr_bed_type enum, including the older
    /// names used for Smooth PEI and Cool Plate SuperTack.
    pub const fn studio_name(self) -> &'static str {
        match self {
            Self::Textured => "Textured PEI Plate",
            Self::Smooth => "High Temp Plate",
            Self::SuperTack => "Supertack Plate",
            Self::Cool => "Cool Plate",
            Self::Engineering => "Engineering Plate",
            Self::Effect => "3D Effect Plate",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Smooth => "Smooth PEI / High Temp Plate",
            Self::SuperTack => "Cool Plate SuperTack",
            _ => self.studio_name(),
        }
    }

    pub fn supports(self, printer: Printer) -> bool {
        if printer.brand() == crate::Brand::Prusa {
            return matches!(self, Self::Smooth | Self::Textured);
        }
        match self {
            Self::Textured | Self::SuperTack => true,
            Self::Smooth => !matches!(printer, Printer::H2C | Printer::H3C | Printer::P3C),
            Self::Cool => matches!(
                printer,
                Printer::A1
                    | Printer::P1P
                    | Printer::P1S
                    | Printer::X1
                    | Printer::X1Carbon
                    | Printer::X1E
            ),
            Self::Engineering => printer != Printer::A1Mini,
            Self::Effect => false,
        }
    }
}

impl From<BuildSurface> for String {
    fn from(value: BuildSurface) -> Self {
        value.studio_name().into()
    }
}

impl TryFrom<String> for BuildSurface {
    type Error = &'static str;
    fn try_from(name: String) -> Result<Self, Self::Error> {
        Self::ALL
            .into_iter()
            .find(|s| s.studio_name() == name)
            .ok_or("Choose a supported build plate")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hardware {
    #[serde(rename = "nozzle_mm")]
    pub nozzle: Nozzle,
    pub surface: BuildSurface,
}

impl Hardware {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hardware_roundtrips_studio_names_and_rejects_unknown_values() {
        for nozzle in Nozzle::ALL {
            for surface in BuildSurface::ALL {
                let hardware = Hardware { nozzle, surface };
                let value = serde_json::to_value(hardware).unwrap();
                assert_eq!(value["nozzle_mm"], nozzle.mm());
                assert_eq!(value["surface"], surface.studio_name());
                assert_eq!(serde_json::from_value::<Hardware>(value).unwrap(), hardware);
            }
        }
        assert!(Nozzle::try_from(0.5).is_err());
        assert!(BuildSurface::try_from("Mystery".to_owned()).is_err());
        assert!(BuildSurface::Cool.supports(Printer::A1));
        assert!(!BuildSurface::Cool.supports(Printer::A1Mini));
        assert!(!BuildSurface::Effect.supports(Printer::A1));
    }
}
