use super::{mesh::cross, Bounds, Printer, Scene};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

// Tolerance in mm for nominal boundaries and spacing checks.
pub const FIT_EPSILON: f64 = 1e-6;
#[derive(Clone, Debug, PartialEq)]
pub struct Fit {
    pub min: [f64; 3],
    pub max: [f64; 3],
    pub errors: Vec<String>,
    /// Stable IDs for singling out invalid parts even when names repeat.
    pub offending: HashSet<String>,
    pub warnings: Vec<String>,
}
#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq)]
pub struct FitOptions {
    /// Added around every footprint, including at bed edges.
    pub brim_mm: f64,
    /// User-reserved purge/support or exclusion rectangles in bed coordinates.
    pub reserved: Vec<([f64; 2], [f64; 2])>,
}
type XY = [f64; 2];
fn hull(mut points: Vec<XY>) -> Vec<XY> {
    points.sort_unstable_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    fn chain<'a>(points: impl Iterator<Item = &'a XY>) -> Vec<XY> {
        let mut stack = Vec::new();
        for &pt in points {
            while stack.len() >= 2
                && cross(stack[stack.len() - 2], stack[stack.len() - 1], pt) <= 0.
            {
                stack.pop();
            }
            stack.push(pt)
        }
        stack.pop();
        stack
    }
    let mut out = chain(points.iter());
    out.extend(chain(points.iter().rev()));
    out
}
fn edges(p: &[XY]) -> impl Iterator<Item = (XY, XY)> + '_ {
    p.iter().copied().zip(p.iter().copied().cycle().skip(1))
}
fn distance(p: XY, a: XY, b: XY) -> f64 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let denom = dx * dx + dy * dy;
    let t = if denom == 0. {
        0.
    } else {
        (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / denom).clamp(0., 1.)
    };
    (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
}
fn separated(a: &[XY], b: &[XY], gap: f64) -> bool {
    // Every footprint is CCW. A separating edge with a large enough
    // normal gap suffices; diagonal corner separation needs Euclidean distance.
    let mut apart = false;
    for (one, other) in [(a, b), (b, a)] {
        for (p, q) in edges(one) {
            let len = (q[0] - p[0]).hypot(q[1] - p[1]);
            if len == 0. {
                continue;
            }
            let max = other
                .iter()
                .map(|&v| cross(p, q, v) / len)
                .fold(f64::NEG_INFINITY, f64::max);
            if max <= FIT_EPSILON {
                apart = true;
                if -max + FIT_EPSILON >= gap {
                    return true;
                }
            }
        }
    }
    apart
        && [(a, b), (b, a)].iter().all(|(one, other)| {
            one.iter()
                .all(|&v| edges(other).all(|(p, q)| distance(v, p, q) + FIT_EPSILON >= gap))
        })
}
struct Footprint {
    id: Option<String>,
    name: String,
    points: Vec<XY>,
    min: XY,
    max: XY,
}
impl Footprint {
    fn rectangle(lo: XY, hi: XY) -> Self {
        Self::new(
            None,
            "reserved area".into(),
            vec![lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]],
        )
    }

    fn new(id: Option<String>, name: String, points: Vec<XY>) -> Self {
        let min =
            std::array::from_fn(|i| points.iter().map(|p| p[i]).fold(f64::INFINITY, f64::min));
        let max = std::array::from_fn(|i| {
            points
                .iter()
                .map(|p| p[i])
                .fold(f64::NEG_INFINITY, f64::max)
        });
        Self {
            id,
            name,
            points,
            min,
            max,
        }
    }
    fn clear(&self, other: &Self, gap: f64) -> Result<bool, String> {
        if (0..2).any(|i| {
            self.min[i] - other.max[i] + FIT_EPSILON >= gap
                || other.min[i] - self.max[i] + FIT_EPSILON >= gap
        }) {
            return Ok(true);
        }
        if self.points.len().saturating_mul(other.points.len()) > 2_000_000 {
            return Err(format!("Spacing check exceeds detail budget for {} and {}. Separate them or simplify the mesh.",self.name,other.name));
        }
        Ok(separated(&self.points, &other.points, gap))
    }
}
enum Prepared {
    Part(Bounds, Footprint),
    Invalid(String),
    OverBudget,
}

impl Printer {
    /// Check an already placed mesh against the same convex corner clearance
    /// used in the scene preview, including an optional brim.
    pub fn avoids_excluded_corner(
        self,
        vertices: &[[f64; 3]],
        brim_mm: f64,
    ) -> Result<bool, String> {
        let Some(hi) = self.excluded_corner_mm() else {
            return Ok(true);
        };
        if !brim_mm.is_finite() || brim_mm < 0. || vertices.iter().flatten().any(|v| !v.is_finite())
        {
            return Err("Invalid print coordinates or brim".into());
        }
        let points = hull(vertices.iter().map(|v| [v[0], v[1]]).collect());
        if points.len() < 3 {
            return Err("No printable XY footprint".into());
        }
        Footprint::new(None, "part".into(), points)
            .clear(&Footprint::rectangle([0.; 2], hi), brim_mm)
    }

    pub(crate) fn reserved_areas<'a>(
        self,
        opts: &'a FitOptions,
    ) -> impl Iterator<Item = ([f64; 2], [f64; 2])> + 'a {
        opts.reserved
            .iter()
            .copied()
            .chain(self.excluded_corner_mm().map(|hi| ([0.; 2], hi)))
    }
}

impl Scene {
    pub(crate) fn check_layout(&self, opts: &FitOptions) -> Result<(), String> {
        if self.parts.is_empty() {
            return Err("The plate is empty".into());
        }
        if self.parts.len() > 512 || opts.reserved.len() > 256 {
            return Err("Plate exceeds the validation budget".into());
        }
        if ![opts.brim_mm, self.spacing_mm]
            .iter()
            .all(|n| n.is_finite() && *n >= 0.)
        {
            return Err("Brim and part spacing must be nonnegative finite distances".into());
        }
        for &(lo, hi) in &opts.reserved {
            if !(0..2).all(|i| lo[i].is_finite() && hi[i].is_finite() && lo[i] < hi[i]) {
                return Err("Invalid reserved area".into());
            }
        }
        let mut ids = HashSet::new();
        for part in &self.parts {
            if part.id.trim().is_empty() || !ids.insert(&part.id) {
                return Err(format!("{}: missing or duplicate part ID", part.name));
            }
        }
        Ok(())
    }

    pub fn fit(&self) -> Fit {
        self.fit_with(&FitOptions::default())
    }
    pub fn fit_with(&self, opts: &FitOptions) -> Fit {
        self.fit_on(self.printer, opts, &mut None)
    }

    /// Evaluate every export target in catalog order. A plate can contain a
    /// million triangles, so share mesh generation, bounds and convex hulls.
    pub fn fit_catalog(
        &self,
        options: impl Fn(Printer) -> FitOptions,
    ) -> [Fit; Printer::ALL.len()] {
        let mut prepared = None;
        Printer::ALL.map(|printer| self.fit_on(printer, &options(printer), &mut prepared))
    }

    fn prepare_parts(&self) -> Vec<Prepared> {
        let mut parts = Vec::with_capacity(self.parts.len());
        let mut faces = 0;
        for part in &self.parts {
            let mesh = match part.placed_mesh() {
                Ok(mesh) => mesh,
                Err(error) => {
                    parts.push(Prepared::Invalid(error));
                    continue;
                }
            };
            faces += mesh.triangles.len();
            if faces > super::MAX_PLATE_FACES {
                parts.push(Prepared::OverBudget);
                break;
            }
            let points = hull(mesh.vertices.iter().map(|v| [v[0], v[1]]).collect());
            parts.push(Prepared::Part(
                mesh.extents(),
                Footprint::new(Some(part.id.clone()), part.name.clone(), points),
            ));
        }
        parts
    }

    fn fit_on(
        &self,
        printer: Printer,
        opts: &FitOptions,
        prepared: &mut Option<Vec<Prepared>>,
    ) -> Fit {
        let limits = printer.volume_mm();
        let mut report = Fit {
            min: [0.; 3],
            max: [0.; 3],
            errors: vec![],
            offending: HashSet::new(),
            warnings: vec![
                "Nominal bed only. Confirm slicer-generated supports, purge, brim and printer restrictions in Studio.".into()
            ],
        };
        if printer.dual_nozzle() {
            report.warnings.push("The full plate is shown. Confirm each nozzle can reach its assigned parts in Studio.".into());
        }
        if let Err(e) = self.check_layout(opts) {
            report.errors.push(e);
            return report;
        }
        report.min = [f64::INFINITY; 3];
        report.max = [f64::NEG_INFINITY; 3];
        let mut footprints: Vec<&Footprint> = vec![];
        let reserves: Vec<_> = printer
            .reserved_areas(opts)
            .map(|(lo, hi)| Footprint::rectangle(lo, hi))
            .collect();
        let parts = prepared.get_or_insert_with(|| self.prepare_parts());
        for (p, shape) in self.parts.iter().zip(parts.iter()) {
            let (bounds, foot) = match shape {
                Prepared::Part(bounds, foot) => (bounds, foot),
                Prepared::Invalid(e) => {
                    report.offending.insert(p.id.clone());
                    report.errors.push(format!("{}: {e}", p.name));
                    continue;
                }
                Prepared::OverBudget => {
                    report.errors.push(
                        "Plate exceeds one million triangles. Remove parts or use a separate project."
                            .into(),
                    );
                    break;
                }
            };
            let lo = bounds.min;
            let hi = bounds.max;
            for i in 0..3 {
                let limit = limits[i];
                let axis = ["X", "Y", "Z"][i];
                report.min[i] = report.min[i].min(lo[i]);
                report.max[i] = report.max[i].max(hi[i]);
                let margin = if i == 2 { 0. } else { opts.brim_mm };
                let excess = hi[i] - lo[i] + 2. * margin - limit;
                if excess > FIT_EPSILON {
                    report.offending.insert(p.id.clone());
                    report.errors.push(format!(
                        "{}: {axis} span exceeds {limit} mm by {excess:.2} mm",
                        p.name
                    ))
                } else if lo[i] - margin < -FIT_EPSILON || hi[i] + margin > limit + FIT_EPSILON {
                    report.offending.insert(p.id.clone());
                    report.errors.push(format!(
                        "{}: {axis} placement {:.2}..{:.2} mm exceeds 0..{limit} mm",
                        p.name,
                        lo[i] - margin,
                        hi[i] + margin
                    ));
                }
            }
            if foot.points.len() < 3 {
                report.offending.insert(p.id.clone());
                report
                    .errors
                    .push(format!("{}: no printable XY footprint", p.name));
                continue;
            }
            let spacing = self.spacing_mm + 2. * opts.brim_mm;
            let neighbors = footprints.iter().map(|&other| (other, spacing));
            let reserved = reserves.iter().map(|other| (other, opts.brim_mm));
            for (other, gap) in neighbors.chain(reserved) {
                match foot.clear(other, gap) {
                    Ok(true) => continue,
                    Ok(false) => report.errors.push(format!(
                        "{}: convex footprint conflicts with {} ({gap:.2} mm clearance)",
                        foot.name, other.name
                    )),
                    Err(e) => report.errors.push(e),
                }
                report.offending.insert(p.id.clone());
                if let Some(id) = &other.id {
                    report.offending.insert(id.clone());
                }
            }
            footprints.push(foot);
        }
        if report.min[0].is_infinite() {
            report.min = [0.; 3];
            report.max = [0.; 3]
        }
        report
    }
}
