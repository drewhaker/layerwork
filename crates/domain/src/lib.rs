//! Versioned scene data and deterministic CPU geometry in millimeters.
mod edit;
mod fit;
mod layout;
mod material;
mod mesh;
mod solid;
mod stl;

pub use edit::*;
pub use fit::*;
pub use layout::*;
pub use material::*;
pub use mesh::*;
use serde::{Deserialize, Serialize};
pub use solid::BooleanOp;
pub use stl::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Printer {
    A1,
    A1Mini,
}

impl Printer {
    pub fn limit_mm(self) -> f64 {
        match self {
            Self::A1 => 256.0,
            Self::A1Mini => 180.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    pub xyz: [f64; 3],
    pub rotation_deg: f64,
    /// A uniform local-space multiplier applied before yaw and translation.
    /// Preserve the serialized form of older, unscaled placements.
    #[serde(default = "unit_scale", skip_serializing_if = "is_unit_scale")]
    pub scale: f64,
}

fn unit_scale() -> f64 {
    1.
}

fn is_unit_scale(value: &f64) -> bool {
    *value == 1.
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            xyz: [0.; 3],
            rotation_deg: 0.,
            scale: unit_scale(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    pub printer: Printer,
    pub parts: Vec<Part>,
    pub spacing_mm: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub id: String,
    pub name: String,
    pub shape: Shape,
    pub placement: Placement,
    pub material: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Shape {
    Mesh(Mesh),
    Pin(PinRecipe),
    Box {
        size: [f64; 3],
    },
    Cylinder {
        diameter_mm: f64,
        height_mm: f64,
    },
    Sphere {
        diameter_mm: f64,
    },
    Extrude {
        outline: Vec<[f64; 2]>,
        height_mm: f64,
    },
    Clip {
        tongue_mm: f64,
        peg_mm: f64,
    },
    /// Both operands are recipes in target-local coordinates. Repositioning
    /// the resulting part never changes the relative location of the tool.
    Boolean {
        base: Box<Shape>,
        tool: Box<Shape>,
        tool_placement: Placement,
        op: BooleanOp,
    },
    Section {
        source: Box<Shape>,
        rotation_deg: f64,
        axis: Axis,
        offset_mm: f64,
        upper: bool,
    },
    Oriented {
        source: Box<Shape>,
        xyzw: [f64; 4],
    },
}
impl Shape {
    /// Preview only. Newly requested joins must overlap an existing solid.
    /// Previously saved recipes may legitimately contain multiple shells.
    pub fn check_new_joins(&self, features: usize) -> Result<(), String> {
        self.tessellate(0, features).map(|_| ())
    }

    fn tessellate(&self, depth: usize, new_features: usize) -> Result<Mesh, String> {
        if depth > 10 {
            return Err("A part can have at most ten nested solid features".into());
        }
        let mesh = match self {
            Shape::Mesh(m) => {
                m.validate()?;
                m.clone()
            }
            Shape::Pin(p) => pin(*p)?,
            Shape::Box { size } => cuboid(*size)?,
            Shape::Cylinder {
                diameter_mm,
                height_mm,
            } => cylinder(*diameter_mm, *height_mm)?,
            Shape::Sphere { diameter_mm } => sphere(*diameter_mm)?,
            Shape::Extrude { outline, height_mm } => extrude(outline, *height_mm)?,
            Shape::Clip { tongue_mm, peg_mm } => clip(*tongue_mm, *peg_mm)?,
            Shape::Oriented { source, xyzw } => {
                let rotation = glam::DQuat::from_array(*xyzw);
                if !rotation.is_finite() || (rotation.length_squared() - 1.).abs() > 1e-10 {
                    return Err("Part orientation must be a unit quaternion".into());
                }
                let mut mesh = source.tessellate(depth + 1, 0)?;
                for vertex in &mut mesh.vertices {
                    *vertex = (rotation * glam::DVec3::from_array(*vertex)).to_array();
                }
                mesh.validate()?;
                mesh
            }
            Shape::Boolean {
                base,
                tool,
                tool_placement,
                op,
            } => {
                let base = base.tessellate(depth + 1, new_features.saturating_sub(1))?;
                let tool = tool.tessellate(depth + 1, 0)?.placed(*tool_placement)?;
                solid::combine(&base, &tool, *op, new_features > 0)?
            }
            Shape::Section {
                source,
                rotation_deg,
                axis,
                offset_mm,
                upper,
            } => {
                let mesh = source.tessellate(depth + 1, 0)?.placed(Placement {
                    rotation_deg: *rotation_deg,
                    ..Placement::default()
                })?;
                solid::section(&mesh, *axis, *offset_mm, *upper)?
            }
        };
        Ok(mesh)
    }
}
impl Part {
    /// Change only the uniform scale, anchoring the XY center and the bottom
    /// face in printer coordinates, even after rotating an off-center mesh.
    pub fn scaled_placement(&self, factor: f64) -> Result<Placement, String> {
        let mut next = self.placement;
        next.scale *= factor;
        if !next.scale.is_finite() || next.scale <= 0. {
            return Err("Enter a positive, finite scale".into());
        }
        let bounds = self.bounds()?;
        let mut pivot = bounds.min;
        for (axis, value) in pivot.iter_mut().enumerate().take(2) {
            *value = (bounds.min[axis] + bounds.max[axis]) * 0.5;
        }
        for (value, center) in next.xyz.iter_mut().zip(pivot) {
            *value += (*value - center) * (factor - 1.);
        }
        Ok(next)
    }

    pub fn mesh(&self) -> Result<Mesh, String> {
        self.shape.tessellate(0, 0)
    }
    pub fn placed_mesh(&self) -> Result<Mesh, String> {
        self.mesh()?.placed(self.placement)
    }
}
impl Mesh {
    fn placed(mut self, placement: Placement) -> Result<Self, String> {
        if !placement.scale.is_finite() || placement.scale <= 0. {
            return Err("Enter a positive, finite scale".into());
        }
        let [dx, dy, dz] = placement.xyz;
        let (s, c) = placement.rotation_deg.to_radians().sin_cos();
        for v in &mut self.vertices {
            let [x, y, z] = v.map(|value| value * placement.scale);
            *v = [x * c - y * s + dx, x * s + y * c + dy, z + dz];
        }
        self.validate()?;
        Ok(self)
    }
}
fn sample(id: &str, name: &str, shape: Shape, xyz: [f64; 3]) -> Part {
    Part {
        id: id.into(),
        name: name.into(),
        shape,
        placement: Placement {
            xyz,
            ..Placement::default()
        },
        material: "pla".into(),
    }
}
impl Scene {
    pub fn rack() -> Self {
        Self {
            printer: Printer::A1,
            spacing_mm: 0.0,
            parts: vec![sample(
                "rack",
                "Pull-out spice rack",
                Shape::Mesh(rack_tray()),
                [10., 10., 0.],
            )],
        }
    }
    pub fn pins() -> Self {
        let parts = (0..5)
            .map(|i| {
                let name = if i == 2 {
                    "Pin 3 (control)".into()
                } else {
                    format!("Pin {}", i + 1)
                };
                sample(
                    &format!("pin-{}", i + 1),
                    &name,
                    Shape::Pin(PinRecipe {
                        shank_mm: f64::from(87 + i) / 10.,
                        ..Default::default()
                    }),
                    [20. + 24. * f64::from(i), 30., 0.],
                )
            })
            .collect();
        Self {
            printer: Printer::A1,
            spacing_mm: 2.,
            parts,
        }
    }
    pub fn clips() -> Self {
        let parts = (0..6)
            .map(|i| {
                sample(
                    &format!("clip-{}", i + 1),
                    &format!("Clip {}", i + 1),
                    Shape::Clip {
                        tongue_mm: 4. + 0.2 * f64::from(i % 3),
                        peg_mm: 2. + 0.2 * f64::from(i / 3),
                    },
                    [
                        20. + 24. * f64::from(i % 3),
                        30. + 28. * f64::from(i / 3),
                        0.,
                    ],
                )
            })
            .collect();
        Self {
            printer: Printer::A1,
            spacing_mm: 2.,
            parts,
        }
    }
}
/// A reviewed change batch, bound to the exact scene the user previewed.
pub struct Proposal {
    base: Scene,
    after: Scene,
}
impl Proposal {
    pub fn edit_pin(scene: &Scene, part_id: &str, recipe: PinRecipe) -> Result<Self, String> {
        let part = scene
            .parts
            .iter()
            .find(|p| p.id == part_id)
            .ok_or("Part no longer exists")?;
        if !matches!(part.shape, Shape::Pin(_)) {
            return Err("Selected part is not a parametric pin".into());
        }
        Self::edit(
            scene,
            Edit::Reshape {
                id: part_id.to_owned(),
                shape: Shape::Pin(recipe),
            },
        )
    }
    pub fn pin_plate(scene: &Scene) -> Result<Self, String> {
        let mut after = Scene::pins();
        after.printer = scene.printer;
        after.spacing_mm = scene.spacing_mm;
        if let Some(source) = scene
            .parts
            .iter()
            .find(|p| matches!(p.shape, Shape::Pin(_)))
            .or(scene.parts.first())
        {
            for p in &mut after.parts {
                p.material.clone_from(&source.material);
                if let (Shape::Pin(control), Shape::Pin(candidate)) = (&source.shape, &mut p.shape)
                {
                    p.placement.scale = source.placement.scale;
                    candidate.head_mm = control.head_mm;
                    candidate.lip_mm = control.lip_mm;
                    candidate.slot_mm = control.slot_mm;
                    pin(*candidate)?;
                }
            }
        }
        Ok(Self {
            base: scene.clone(),
            after,
        })
    }
    pub fn preview(&self) -> &Scene {
        &self.after
    }
    pub fn apply(self, scene: &mut Scene) -> Result<(), String> {
        if *scene != self.base {
            return Err("The scene changed. Preview the edit again.".into());
        }
        *scene = self.after;
        Ok(())
    }
}
