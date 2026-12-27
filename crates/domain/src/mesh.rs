use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

mod numbered;
mod primitives;
pub(crate) use primitives::*;

/// Imported meshes, expanded assemblies and an entire project each have
/// explicit budgets. The geometry kernel has a separate, stricter limit.
pub const MAX_PROJECT_TRIANGLES: usize = 1_000_000;
pub const MAX_TRIANGLES: usize = MAX_PROJECT_TRIANGLES;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mesh {
    pub vertices: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
}
impl Mesh {
    pub fn validate(&self) -> Result<(), String> {
        if self.triangles.is_empty()
            || self.triangles.len() > MAX_TRIANGLES
            || self.vertices.len() > self.triangles.len() * 3
        {
            return Err("Empty mesh or triangle budget exceeded".into());
        }
        if self
            .vertices
            .iter()
            .flatten()
            .any(|v| !v.is_finite() || v.abs() > 1e8)
        {
            return Err("Invalid coordinate or scale".into());
        }
        let mut referenced = vec![false; self.vertices.len()];
        for &t in &self.triangles {
            if t.iter().any(|&i| i as usize >= self.vertices.len()) {
                return Err("Missing mesh vertex".into());
            }
            for i in t {
                referenced[i as usize] = true;
            }
            let [a, b, c] = t.map(|i| self.vertices[i as usize]);
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let cross = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            let area_squared = cross.iter().map(|i| i * i).sum::<f64>();
            if area_squared < 1e-22 {
                // A cut very close to a vertex can leave a tiny but well-shaped
                // face. Twice the area divided by the longest edge gives its
                // minimum altitude. Keep resolvable faces without welding away
                // detail, and reject collapsed edges even at large coordinates.
                let [a, b, c] = [a, b, c].map(glam::DVec3::from_array);
                let longest_squared = a
                    .distance_squared(b)
                    .max(b.distance_squared(c))
                    .max(c.distance_squared(a));
                let magnitude = a.abs().max(b.abs()).max(c.abs()).max_element();
                let tolerance = (32. * f64::EPSILON * magnitude).max(1e-11);
                if area_squared <= longest_squared * tolerance * tolerance {
                    return Err("Degenerate triangle".into());
                }
            }
        }
        if referenced.contains(&false) {
            return Err("Unreferenced vertex".into());
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PinRecipe {
    pub shank_mm: f64,
    pub head_mm: f64,
    pub lip_mm: f64,
    pub slot_mm: f64,
}
impl PinRecipe {
    /// Convert editable gauges between the source recipe and the printed
    /// dimensions. The placement scales the entire pin, including its height.
    pub fn scaled_dimensions(self, factor: f64) -> Self {
        Self {
            shank_mm: self.shank_mm * factor,
            head_mm: self.head_mm * factor,
            lip_mm: self.lip_mm * factor,
            slot_mm: self.slot_mm * factor,
        }
    }
}
impl Default for PinRecipe {
    fn default() -> Self {
        Self {
            shank_mm: 8.9,
            head_mm: 18.,
            lip_mm: 0.65,
            slot_mm: 2.,
        }
    }
}

pub(crate) struct Builder {
    pub mesh: Mesh,
    indices: HashMap<[u64; 3], u32>,
}
impl Builder {
    pub(crate) fn new() -> Self {
        Self {
            mesh: Mesh {
                vertices: vec![],
                triangles: vec![],
            },
            indices: HashMap::new(),
        }
    }
    pub(crate) fn vertex(&mut self, v: [f64; 3]) -> u32 {
        let key = v.map(|x| if x == 0. { 0 } else { x.to_bits() });
        *self.indices.entry(key).or_insert_with(|| {
            let i = self.mesh.vertices.len() as u32;
            self.mesh.vertices.push(v);
            i
        })
    }
    fn ring(&mut self, xy: &[[f64; 2]], z: f64) -> Vec<u32> {
        xy.iter().map(|&[x, y]| self.vertex([x, y, z])).collect()
    }
    fn sides(&mut self, a: &[u32], b: &[u32]) {
        for i in 0..a.len() {
            let j = (i + 1) % a.len();
            self.mesh
                .triangles
                .extend([[a[i], a[j], b[j]], [a[i], b[j], b[i]]])
        }
    }
    // All callers provide convex polygons, including the straight-sided slot lobes.
    fn cap(&mut self, ring: &[u32], up: bool) {
        // An interior fan also handles collinear vertices on the boundary.
        let mut center = [0.; 3];
        for &i in ring {
            for (k, x) in self.mesh.vertices[i as usize].iter().enumerate() {
                center[k] += x / ring.len() as f64
            }
        }
        let center = self.vertex(center);
        for i in 0..ring.len() {
            let j = (i + 1) % ring.len();
            self.mesh.triangles.push(if up {
                [center, ring[i], ring[j]]
            } else {
                [center, ring[j], ring[i]]
            });
        }
    }
}
fn profile(r: f64, half_slot: f64) -> Vec<[f64; 2]> {
    // Export receipts hash the decimal vertex coordinates. Retain the original
    // Linux math for existing projects, and avoid platform libm differences
    // on the two new desktops for the A1 and A1 mini reference projects.
    #[cfg(any(target_os = "macos", windows))]
    let (acos, cos, sin) = (pxfm::f_acos, pxfm::f_cos, pxfm::f_sin);
    #[cfg(not(any(target_os = "macos", windows)))]
    let (acos, cos, sin) = (f64::acos, f64::cos, f64::sin);
    let a = acos(half_slot / r);
    let angles = [-a, a, PI - a, PI + a, TAU - a];
    let counts = [20, 6, 20, 6];
    let mut xy = vec![];
    for i in 0..4 {
        for j in 0..counts[i] {
            let t = angles[i] + (angles[i + 1] - angles[i]) * f64::from(j) / f64::from(counts[i]);
            xy.push([r * cos(t), r * sin(t)]);
        }
    }
    xy
}
pub(crate) fn pin(p: PinRecipe) -> Result<Mesh, String> {
    build_pin(p, None)
}

impl crate::Part {
    /// Two closed, complementary volumes share the same placement. The contact
    /// surface is a 0.6 mm recess in the top of the head, concentric with the pin.
    pub fn inlaid_pin(&self) -> Result<(Mesh, Mesh), String> {
        let crate::Shape::Pin(recipe) = self.shape else {
            return Err("Select an upright pin for the inlay test".into());
        };
        let mut ring = Builder::new();
        let body = build_pin(recipe, Some(&mut ring))?;
        Ok((
            body.placed(self.placement)?,
            ring.mesh.placed(self.placement)?,
        ))
    }
}
fn build_pin(p: PinRecipe, inlay: Option<&mut Builder>) -> Result<Mesh, String> {
    if ![p.shank_mm, p.head_mm, p.lip_mm, p.slot_mm]
        .iter()
        .all(|&v| v.is_finite() && v > 0. && v < 1000.)
        || p.slot_mm >= p.shank_mm
        || p.head_mm <= p.shank_mm + 2. * p.lip_mm
    {
        return Err(
            "Pin needs a positive slot narrower than its shank and a head wider than its lip"
                .into(),
        );
    }
    let mut b = Builder::new();
    let r = p.shank_mm / 2.;
    let slot = p.slot_mm / 2.;
    let shaft = profile(r, slot);
    let lip = profile(r + p.lip_mm, slot);
    let base: Vec<_> = shaft
        .iter()
        .map(|&[x, y]| [x * p.head_mm / p.shank_mm, y * p.head_mm / p.shank_mm])
        .collect();
    let bottom = b.ring(&base, 0.);
    let shoulder = b.ring(&base, 2.);
    let root = b.ring(&shaft, 2.);
    let split = b.ring(&shaft, 6.);
    b.cap(&bottom, false);
    b.sides(&bottom, &shoulder);
    if let Some(ring) = inlay {
        let gap = p.head_mm / 2. - r;
        if gap < 1.6 {
            return Err("Allow at least 1.6 mm around the shank for an inlay".into());
        }
        let contour = |fraction: f64| {
            shaft
                .iter()
                .map(|[x, y]| {
                    let ratio = (r + fraction * gap) / r;
                    [x * ratio, y * ratio]
                })
                .collect::<Vec<_>>()
        };
        let outside = contour(0.75);
        let inside = contour(0.25);
        let outer_top = b.ring(&outside, 2.);
        let outer_floor = b.ring(&outside, 1.4);
        let inner_floor = b.ring(&inside, 1.4);
        let inner_top = b.ring(&inside, 2.);
        b.sides(&shoulder, &outer_top);
        b.sides(&outer_top, &outer_floor);
        b.sides(&outer_floor, &inner_floor);
        b.sides(&inner_floor, &inner_top);
        b.sides(&inner_top, &root);
        let lower = ring.ring(&outside, 1.4);
        let upper = ring.ring(&outside, 2.);
        let inside_upper = ring.ring(&inside, 2.);
        let inside_lower = ring.ring(&inside, 1.4);
        ring.sides(&lower, &upper);
        ring.sides(&upper, &inside_upper);
        ring.sides(&inside_upper, &inside_lower);
        ring.sides(&inside_lower, &lower);
    } else {
        b.sides(&shoulder, &root);
    }
    b.sides(&root, &split);
    // The floor of the slot shares both chord edges with the flat inner walls.
    let floor: Vec<_> = (20..=26)
        .chain(46..52)
        .chain([0])
        .map(|i| split[i])
        .collect();
    b.cap(&floor, true);
    for start in [0, 26] {
        let range = start..=start + 20;
        let lower = &split[range.clone()];
        let plain = &shaft[range.clone()];
        let wider = &lip[range];
        let mid = b.ring(plain, 13.);
        let flare = b.ring(wider, 14.);
        let edge = b.ring(wider, 15.);
        let tip = b.ring(plain, 16.);
        b.sides(lower, &mid);
        b.sides(&mid, &flare);
        b.sides(&flare, &edge);
        b.sides(&edge, &tip);
        b.cap(&tip, true);
    }
    b.mesh.validate()?;
    Ok(b.mesh)
}

// Stack adjacent rectangles with the same Y interval. Shared edges and underside
// subdivisions create one closed surface for the tray and printable gauge.
fn stepped(widths: &[(f64, f64)], depth: f64) -> Mesh {
    let mut b = Builder::new();
    let mut x = 0.;
    for (i, &(width, height)) in widths.iter().enumerate() {
        let next = x + width;
        let levels = |at: usize| -> Vec<f64> {
            let mut levels = vec![0., height];
            if let Some(&(_, h)) = widths.get(at) {
                if h < height {
                    levels.insert(1, h)
                }
            }
            levels
        };
        let left = levels(i.wrapping_sub(1));
        let right = levels(i + 1);
        let outline: Vec<_> = right
            .iter()
            .map(|&z| [next, z])
            .chain(left.iter().rev().map(|&z| [x, z]))
            .collect();
        for (y, up) in [(0., true), (depth, false)] {
            let ring: Vec<_> = outline.iter().map(|&[x, z]| b.vertex([x, y, z])).collect();
            b.cap(&ring, up)
        }
        let mut panel = |x0, z0, x1, z1| {
            let a = b.vertex([x0, 0., z0]);
            let d = b.vertex([x1, 0., z1]);
            let c = b.vertex([x1, depth, z1]);
            let e = b.vertex([x0, depth, z0]);
            b.mesh.triangles.extend([[a, e, c], [a, c, d]]);
        };
        panel(x, 0., next, 0.);
        panel(next, height, x, height);
        let prev = widths.get(i.wrapping_sub(1)).map_or(0., |s| s.1);
        let after = widths.get(i + 1).map_or(0., |s| s.1);
        if height > prev {
            panel(x, height, x, prev)
        }
        if height > after {
            panel(next, after, next, height)
        }
        x = next;
    }
    b.mesh
}
pub(crate) fn rack_tray() -> Mesh {
    stepped(&[(3., 32.), (214., 3.), (3., 32.)], 110.)
}
pub(crate) fn cuboid(size: [f64; 3]) -> Result<Mesh, String> {
    if !size.iter().all(|&v| v.is_finite() && v > 0. && v <= 1e8) {
        return Err("Invalid box dimensions".into());
    }
    Ok(stepped(&[(size[0], size[2])], size[1]))
}
pub(crate) fn clip(t: f64, p: f64) -> Result<Mesh, String> {
    if ![t, p].iter().all(|&v| v.is_finite() && v > 0. && v < 12.) {
        return Err("Invalid clip gauge".into());
    }
    Ok(stepped(&[(3., 8.), (t, 3.), (p, 6.)], 8.))
}
