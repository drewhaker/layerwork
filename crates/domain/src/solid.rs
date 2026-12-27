use crate::{cuboid, Axis, Mesh, Part, Placement, Scene, Shape, FIT_EPSILON};
use golf_boolmesh::prelude::{compute_boolean, Manifold, OpType};
use serde::{Deserialize, Serialize};

mod budget;
pub use budget::SolidBudget;
pub(crate) use budget::{Change, Features};
mod regions;

// Keep the CPU work guard independent of the per-device memory allowance.
const MAX_TRIANGLE_PAIRS: usize = 64_000_000;
const TOO_DETAILED: &str = "Solid operation exceeds the detail budget. Too many triangle pairs need checking. Separate the copies or simplify one of the inputs.";
/// A union succeeded geometrically but the two solids share no measurable volume.
pub const JOIN_REQUIRES_OVERLAP: &str =
    "The joined feature needs to overlap the part. Move it into the solid.";

#[derive(Clone, Copy)]
enum Scope {
    Whole,
    Pattern,
}

// A pattern is baked into one mesh after every join. Previously attached
// copies can dominate its face count even if they are far from the next
// placement. Count every base triangle that could participate in the next
// copy's edge/face tests OR its winding queries, in either direction.
// The latter project onto XY, so excluding faces by Z would undercount.
// Both meshes must be validated and in the same local coordinate system.
fn pattern_pairs_fit(base: &Mesh, tool: &Mesh) -> bool {
    let bounds = tool.extents();
    let limit = MAX_TRIANGLE_PAIRS / tool.triangles.len();
    let mut count = 0;
    for face in &base.triangles {
        let points = face.map(|i| base.vertices[i as usize]);
        let outside = (0..2).any(|axis| {
            points.iter().all(|p| p[axis] < bounds.min[axis])
                || points.iter().all(|p| p[axis] > bounds.max[axis])
        });
        if !outside {
            count += 1;
            if count > limit {
                return false;
            }
        }
    }
    true
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum BooleanOp {
    Union,
    Cut,
}

// An origin near the object keeps volume comparisons stable after translations.
fn signed_volume(mesh: &Mesh) -> f64 {
    let origin = mesh.vertices[0];
    mesh.triangles
        .iter()
        .map(|tri| {
            let [a, b, c]: [[f64; 3]; 3] =
                tri.map(|i| std::array::from_fn(|k| mesh.vertices[i as usize][k] - origin[k]));
            a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0])
        })
        .sum::<f64>()
        / 6.
}

fn operand(mesh: &Mesh) -> Result<Manifold, String> {
    if signed_volume(mesh) <= 0. {
        return Err("A solid needs a closed, outward-facing surface".into());
    }
    let indices: Vec<_> = mesh
        .triangles
        .as_flattened()
        .iter()
        .map(|&i| i as usize)
        .collect();
    Manifold::new(mesh.vertices.as_flattened(), &indices)
        .map_err(|_| "A solid needs a closed mesh with consistent edges".into())
}

fn evaluate(
    a: &Mesh,
    b: &Mesh,
    op: OpType,
    scope: Scope,
    budget: SolidBudget,
) -> Result<Mesh, String> {
    budget.check_input(a.triangles.len().saturating_add(b.triangles.len()))?;
    a.validate()?;
    b.validate()?;
    if a.triangles.len().saturating_mul(b.triangles.len()) > MAX_TRIANGLE_PAIRS
        && !(matches!(scope, Scope::Pattern) && pattern_pairs_fit(a, b))
    {
        return Err(TOO_DETAILED.into());
    }
    // A rejected or pathological mesh must leave the editor and its draft usable.
    let result = std::panic::catch_unwind(|| {
        let left = operand(a)?;
        let right = operand(b)?;
        compute_boolean(&left, &right, op).map_err(|e| format!("Solid operation failed: {e}"))
    })
    .map_err(|_| "Solid operation failed. Check both meshes for overlapping faces.")??;
    budget.check_output(result.nf)?;
    if !result.is_manifold() {
        return Err("Solid result has open edges.".into());
    }
    let mesh = Mesh {
        vertices: result.ps.iter().map(|point| point.to_array()).collect(),
        triangles: result
            .hs
            .as_chunks::<3>()
            .0
            .iter()
            .map(|[a, b, c]| [a.tail as u32, b.tail as u32, c.tail as u32])
            .collect(),
    };
    mesh.validate()?;
    if signed_volume(&mesh) <= 0. {
        return Err("Solid operation left no printable volume".into());
    }
    Ok(mesh)
}

fn join(
    a: &Mesh,
    b: &Mesh,
    require_overlap: bool,
    scope: Scope,
    budget: SolidBudget,
) -> Result<Mesh, String> {
    let result = evaluate(a, b, OpType::Add, scope, budget)?;
    if require_overlap
        && signed_volume(&result) >= (signed_volume(a) + signed_volume(b)) * (1. - 1e-10)
    {
        return Err(JOIN_REQUIRES_OVERLAP.into());
    }
    Ok(result)
}

pub(crate) fn combine(
    a: &Mesh,
    b: &Mesh,
    op: BooleanOp,
    require_overlap: bool,
    budget: SolidBudget,
) -> Result<Mesh, String> {
    match op {
        BooleanOp::Union => join(a, b, require_overlap, Scope::Whole, budget),
        BooleanOp::Cut => {
            let result = evaluate(a, b, OpType::Subtract, Scope::Whole, budget)?;
            if signed_volume(&result) >= signed_volume(a) * (1. - 1e-12) {
                return Err(
                    "The cutting tool does not remove material. Check its placement.".into(),
                );
            }
            Ok(result)
        }
    }
}

fn cut_coordinate(bounds: crate::Bounds, axis: Axis, offset: f64) -> Result<f64, String> {
    let index = axis.index();
    if !offset.is_finite() || offset <= FIT_EPSILON || offset >= bounds.size()[index] - FIT_EPSILON
    {
        return Err("Place the split strictly inside the selected dimension".into());
    }
    Ok(bounds.min[index] + offset)
}

pub(crate) fn section(
    source: &Mesh,
    axis: Axis,
    offset: f64,
    upper: bool,
    budget: SolidBudget,
) -> Result<Mesh, String> {
    let bounds = source.extents();
    let index = axis.index();
    let cut = cut_coordinate(bounds, axis, offset)?;
    // Intersect with an oversized half-box. Only its interior face crosses the
    // original solid, so the kernel also caps holes and disconnected contours.
    let mut low = bounds.min.map(|n| n - 1.);
    let mut high = bounds.max.map(|n| n + 1.);
    if upper {
        low[index] = cut;
    } else {
        high[index] = cut;
    }
    let clip = cuboid(std::array::from_fn(|k| high[k] - low[k]))?.placed(Placement {
        xyz: low,
        ..Placement::default()
    })?;
    evaluate(source, &clip, OpType::Intersect, Scope::Whole, budget)
}

impl Placement {
    /// Express a tool's bed placement in this part's local coordinates.
    fn relative_tool(self, tool: Placement) -> Placement {
        // A decimal duplicate offset can put two coincident origins a few
        // ULPs apart (139.54 - 84.54 vs 55). The Boolean kernel can turn
        // that residual into a long, zero-width face. Normalize only the
        // subtraction noise in bed space, before applying inverse scale.
        let [x, y, z]: [f64; 3] = std::array::from_fn(|k| {
            let (a, b) = (tool.xyz[k], self.xyz[k]);
            let delta = a - b;
            if delta.abs() <= 4. * f64::EPSILON * a.abs().max(b.abs()) {
                0.
            } else {
                delta / self.scale
            }
        });
        let (sin, cos) = self.rotation_deg.to_radians().sin_cos();
        Placement {
            xyz: [x * cos + y * sin, y * cos - x * sin, z],
            rotation_deg: tool.rotation_deg - self.rotation_deg,
            scale: tool.scale / self.scale,
        }
    }
}

impl Part {
    /// Evaluate a pattern once. Storing the finished local mesh avoids a deep
    /// Boolean tree and repeated copies of a potentially large source recipe.
    pub fn union_pattern(&self, tool: &Part, offsets_mm: &[[f64; 3]]) -> Result<Shape, String> {
        self.union_pattern_with_budget(tool, offsets_mm, SolidBudget::default())
    }

    pub fn union_pattern_with_budget(
        &self,
        tool: &Part,
        offsets_mm: &[[f64; 3]],
        budget: SolidBudget,
    ) -> Result<Shape, String> {
        if self.id == tool.id {
            return Err("Choose different parts for the base and tool".into());
        }
        if self.material != tool.material {
            return Err("Assign the same material to both parts before joining them".into());
        }
        if !(1..=16).contains(&offsets_mm.len()) {
            return Err("Choose 1–16 pattern positions".into());
        }
        let mut base = self.mesh()?;
        let operand = tool.mesh()?;
        for (i, offset) in offsets_mm.iter().enumerate() {
            if offsets_mm[..i].contains(offset) {
                return Err("Choose distinct pattern positions".into());
            }
            let mut placement = tool.placement;
            for (coordinate, shift) in placement.xyz.iter_mut().zip(offset) {
                *coordinate += shift;
            }
            let placed = operand
                .clone()
                .placed(self.placement.relative_tool(placement))?;
            let joined = join(&base, &placed, true, Scope::Pattern, budget)
                .map_err(|e| format!("Pattern position {} · {e}", i + 1))?;
            if signed_volume(&joined) <= signed_volume(&base) * (1. + 1e-12) {
                return Err(format!("Pattern position {} adds no material", i + 1));
            }
            base = joined;
        }
        Ok(Shape::Mesh(base))
    }
}

impl Scene {
    pub(crate) fn combine_parts(
        &mut self,
        target: &str,
        tool: &str,
        op: BooleanOp,
    ) -> Result<(), String> {
        if target == tool {
            return Err("Choose different parts for the base and tool".into());
        }
        let tool = self.parts.remove(self.part_index(tool)?);
        let index = self.part_index(target)?;
        let target = &mut self.parts[index];
        if op == BooleanOp::Union && target.material != tool.material {
            return Err("Assign the same material to both parts before joining them".into());
        }
        let tool_placement = target.placement.relative_tool(tool.placement);
        target.shape = Shape::Boolean {
            base: Box::new(target.shape.clone()),
            tool: Box::new(tool.shape),
            tool_placement,
            op,
        };
        Ok(())
    }

    pub(crate) fn split_part(
        &mut self,
        id: &str,
        new_id: String,
        axis: Axis,
        offset_mm: f64,
    ) -> Result<(), String> {
        let index = self.part_index(id)?;
        let part = &mut self.parts[index];
        let bounds = part.bounds()?;
        let mut second = part.clone();
        let recipe = |upper| Shape::Section {
            source: Box::new(part.shape.clone()),
            rotation_deg: part.placement.rotation_deg,
            axis,
            offset_mm: offset_mm / part.placement.scale,
            upper,
        };
        second.shape = recipe(true);
        part.shape = recipe(false);
        // The recipe stores the old yaw to preserve the original cutting plane.
        part.placement.rotation_deg = 0.;
        second.placement.rotation_deg = 0.;
        second.id = new_id;
        second.name.push_str(" (upper)");
        part.name.push_str(" (lower)");
        let gap = self.spacing_mm.max(2.);
        if axis == Axis::Z {
            second.placement.xyz[0] += bounds.size()[0] + gap;
            second.placement.xyz[2] -= offset_mm;
        } else {
            second.placement.xyz[axis.index()] += gap;
        }
        self.parts.insert(index + 1, second);
        Ok(())
    }
}
