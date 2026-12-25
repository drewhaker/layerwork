//! Stage-specific range intersection. A proposal requires explicit confirmation.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Range {
    pub min: f64,
    pub max: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BedDecision {
    Propose { overlap: Range, celsius: f64 },
    Confirmed { overlap: Range, celsius: f64 },
    Unknown { reviewed_celsius: Option<f64> },
}
pub fn resolve_bed(ranges: &[Option<Range>], choice: Option<f64>) -> Result<BedDecision, String> {
    let mut low = f64::NEG_INFINITY;
    let mut high = f64::INFINITY;
    for r in ranges.iter().flatten() {
        if !r.min.is_finite() || !r.max.is_finite() || r.min > r.max {
            return Err("Invalid bed temperature range".into());
        }
        low = low.max(r.min);
        high = high.min(r.max);
    }
    if low > high {
        return Err("Bed temperature ranges do not overlap".into());
    }
    if let Some(c) = choice {
        if !c.is_finite() || c < low || c > high {
            return Err("Chosen bed temperature is outside known bounds".into());
        }
    }
    if ranges.is_empty() || ranges.contains(&None) {
        return Ok(BedDecision::Unknown {
            reviewed_celsius: choice,
        });
    }
    let overlap = Range {
        min: low,
        max: high,
    };
    Ok(match choice {
        Some(celsius) => BedDecision::Confirmed { overlap, celsius },
        None => BedDecision::Propose {
            overlap,
            celsius: low,
        },
    })
}
pub fn outer_wall_limit(limits_mm_s: &[Option<f64>]) -> Result<Option<f64>, String> {
    let mut limit: Option<f64> = None;
    for &v in limits_mm_s.iter().flatten() {
        if !v.is_finite() || v <= 0. {
            return Err("Invalid wall speed (mm/s)".into());
        }
        limit = Some(limit.map_or(v, |n| n.min(v)));
    }
    Ok(limit)
}
