//! Admission limits for a single solid edit. This is a working-memory
//! estimate, not a reservation or a limit on the process allocator.
use crate::{Shape, MAX_PROJECT_TRIANGLES};

/// The reference allowance keeps the limits used by saved recipes and the CLI.
/// Allow roughly 4 KiB per input face for the two manifolds, adjacency, spatial
/// indices, temporary copies and generated faces. Intersections vary by shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SolidBudget {
    input: usize,
    output: usize,
}

impl Default for SolidBudget {
    fn default() -> Self {
        Self {
            input: 125_000,
            output: 250_000,
        }
    }
}

impl SolidBudget {
    pub const REFERENCE_BYTES: u64 = 512 * 1024 * 1024;

    pub fn from_bytes(bytes: u64) -> Self {
        let reference = Self::default();
        let scale = |faces: usize| {
            (bytes.saturating_mul(faces as u64) / Self::REFERENCE_BYTES)
                .min(MAX_PROJECT_TRIANGLES as u64) as usize
        };
        Self {
            input: scale(reference.input),
            output: scale(reference.output),
        }
    }

    pub fn input_triangles(self) -> usize {
        self.input
    }

    pub fn output_triangles(self) -> usize {
        self.output
    }

    pub(super) fn check_input(self, count: usize) -> Result<(), String> {
        if count > self.input {
            return Err(limit_error("input", count, self.input));
        }
        Ok(())
    }

    pub(super) fn check_output(self, count: usize) -> Result<(), String> {
        if count > self.output {
            return Err(limit_error("result", count, self.output));
        }
        Ok(())
    }
}

fn limit_error(stage: &str, count: usize, limit: usize) -> String {
    let advice = if limit >= MAX_PROJECT_TRIANGLES {
        "Simplify the inputs to stay within the project limit."
    } else {
        "Increase Geometry memory in Settings → Advanced or simplify one of the inputs."
    };
    format!("Solid {stage} exceeds the triangle limit. {count} triangles exceed the limit of {limit}. {advice}")
}

/// A stored recipe uses its original limits. A chain of fresh features
/// extends only the base. A dimensions edit can change either subtree.
#[derive(Clone, Copy)]
pub(crate) enum Change<'a> {
    Replay,
    Added(usize),
    Reshaped(Option<&'a Shape>),
}

impl<'a> Change<'a> {
    pub fn for_shape(self, current: &Shape) -> Self {
        match self {
            Self::Added(0) => Self::Replay,
            Self::Reshaped(Some(old)) if old == current => Self::Replay,
            _ => self,
        }
    }

    pub fn operands(self) -> (Self, Self) {
        match self {
            Self::Added(n) => (Self::Added(n.saturating_sub(1)), Self::Replay),
            Self::Reshaped(Some(Shape::Boolean { base, tool, .. })) => {
                (Self::Reshaped(Some(base)), Self::Reshaped(Some(tool)))
            }
            Self::Reshaped(_) => (Self::Reshaped(None), Self::Reshaped(None)),
            Self::Replay => (Self::Replay, Self::Replay),
        }
    }

    pub fn source(self) -> Self {
        match self {
            Self::Reshaped(Some(
                Shape::Section { source, .. } | Shape::Oriented { source, .. },
            )) => Self::Reshaped(Some(source)),
            Self::Reshaped(_) => Self::Reshaped(None),
            _ => Self::Replay,
        }
    }
}

/// Materialize otherwise unreplayable features so the design can be
/// reopened on another computer without passing along a local preference.
#[derive(Default)]
pub(crate) struct Features {
    pub budget: SolidBudget,
    pub bake: bool,
}
impl Features {
    pub fn budget_for(&self, change: Change<'_>) -> SolidBudget {
        match change {
            Change::Replay => SolidBudget::default(),
            _ => self.budget,
        }
    }

    pub fn record(&mut self, input: usize, output: usize) {
        let reference = SolidBudget::default();
        self.bake |= input > reference.input || output > reference.output;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_scale_both_sides_without_overflow() {
        let reference = SolidBudget::REFERENCE_BYTES;
        assert_eq!(SolidBudget::from_bytes(reference), SolidBudget::default());
        let small = SolidBudget::from_bytes(reference / 2);
        assert_eq!(small.input_triangles(), 62_500);
        assert_eq!(small.output_triangles(), 125_000);
        assert!(small.check_input(62_500).is_ok());
        assert!(small.check_input(62_501).unwrap_err().contains("Advanced"));
        assert!(small.check_output(125_000).is_ok());
        assert!(small.check_output(125_001).is_err());
        assert_eq!(
            SolidBudget::from_bytes(reference * 2).input_triangles(),
            250_000
        );
        let max = SolidBudget::from_bytes(u64::MAX);
        assert_eq!(max.input_triangles(), MAX_PROJECT_TRIANGLES);
        assert_eq!(max.output_triangles(), MAX_PROJECT_TRIANGLES);
        assert!(max
            .check_input(MAX_PROJECT_TRIANGLES + 1)
            .unwrap_err()
            .contains("project limit"));
        assert!(SolidBudget::from_bytes(0).check_input(1).is_err());
    }
}
