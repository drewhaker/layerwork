//! Nominal envelopes and exclusions from Bambu Studio BBL machine profiles.
//! See docs/printers.md for the revision and the distinction between the full
//! plate and the smaller area reachable by a particular toolhead.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Printer {
    A1,
    A1Mini,
    A2L,
    P1P,
    P1S,
    P2S,
    P3C,
    X1,
    X1Carbon,
    X1E,
    X2D,
    H2S,
    H2D,
    H2DPro,
    H2C,
    H3C,
}

impl Printer {
    pub const ALL: [Self; 16] = [
        Self::A1,
        Self::A1Mini,
        Self::A2L,
        Self::P1P,
        Self::P1S,
        Self::P2S,
        Self::P3C,
        Self::X1,
        Self::X1Carbon,
        Self::X1E,
        Self::X2D,
        Self::H2S,
        Self::H2D,
        Self::H2DPro,
        Self::H2C,
        Self::H3C,
    ];

    /// Dense, in-memory index into arrays built in ALL order. Never persisted.
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Canonical Studio name, without the manufacturer prefix.
    pub const fn studio_name(self) -> &'static str {
        match self {
            Self::A1 => "A1",
            Self::A1Mini => "A1 mini",
            Self::A2L => "A2L",
            Self::P1P => "P1P",
            Self::P1S => "P1S",
            Self::P2S => "P2S",
            Self::P3C => "P3C",
            Self::X1 => "X1",
            Self::X1Carbon => "X1 Carbon",
            Self::X1E => "X1E",
            Self::X2D => "X2D",
            Self::H2S => "H2S",
            Self::H2D => "H2D",
            Self::H2DPro => "H2D Pro",
            Self::H2C => "H2C",
            Self::H3C => "H3C",
        }
    }

    pub fn from_studio_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.studio_name() == name)
    }

    /// Independent X, Y and Z limits. Use the profile's printable height
    /// even when a printer's advertised mechanical travel is greater.
    pub const fn volume_mm(self) -> [f64; 3] {
        match self {
            Self::A1 | Self::P2S => [256.; 3],
            Self::A1Mini => [180.; 3],
            Self::P1P | Self::P1S | Self::X1 | Self::X1Carbon | Self::X1E => [256., 256., 250.],
            Self::P3C => [256., 256., 260.],
            Self::X2D => [256., 256., 261.],
            Self::A2L | Self::H2C | Self::H3C => [330., 320., 325.],
            Self::H2D | Self::H2DPro => [350., 320., 325.],
            Self::H2S => [340., 320., 340.],
        }
    }

    pub const fn bed_mm(self) -> [f64; 2] {
        let [x, y, _] = self.volume_mm();
        [x, y]
    }

    /// Upper right corner of the profile's lower-left bed exclusion.
    pub const fn excluded_corner_mm(self) -> Option<[f64; 2]> {
        match self {
            Self::P1P | Self::P1S | Self::X1 | Self::X1Carbon | Self::X1E => Some([18., 28.]),
            _ => None,
        }
    }

    pub const fn dual_nozzle(self) -> bool {
        matches!(self, Self::H2C | Self::H2D | Self::H2DPro | Self::X2D)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BuildSurface;

    #[test]
    fn identifiers_and_surfaces_match_the_profile_catalogue() {
        for (index, printer) in Printer::ALL.into_iter().enumerate() {
            assert_eq!(printer.index(), index);
            assert_eq!(
                Printer::from_studio_name(printer.studio_name()),
                Some(printer)
            );
            assert!(BuildSurface::default().supports(printer));
            assert!(!BuildSurface::Effect.supports(printer));
            let saved = serde_json::to_string(&printer).unwrap();
            assert_eq!(serde_json::from_str::<Printer>(&saved).unwrap(), printer);
        }
        assert_eq!(serde_json::to_value(Printer::A1Mini).unwrap(), "A1Mini");
        assert_eq!(Printer::from_studio_name("unknown"), None);
        assert!(!BuildSurface::Smooth.supports(Printer::H2C));
        assert!(!BuildSurface::Cool.supports(Printer::P2S));
        assert!(BuildSurface::Cool.supports(Printer::X1Carbon));
        assert!(BuildSurface::Engineering.supports(Printer::H2DPro));
    }
}
