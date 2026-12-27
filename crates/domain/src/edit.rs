use crate::{BooleanOp, Change, FitOptions, Part, Placement, Proposal, Scene, Shape, SolidBudget};
use glam::{DQuat, DVec3};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    pub fn index(self) -> usize {
        match self {
            Self::X => 0,
            Self::Y => 1,
            Self::Z => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Anchor {
    Min,
    Center,
    Max,
}

/// Changes are addressed by stable part ID, independent of the order used by
/// the part list, plate packing or the Studio exporter.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub enum Edit {
    Add(Part),
    Reshape {
        id: String,
        shape: Shape,
    },
    Transform {
        id: String,
        placement: Placement,
    },
    Rotate {
        id: String,
        axis: Axis,
        degrees: f64,
    },
    Duplicate {
        id: String,
        new_id: String,
        offset_mm: [f64; 3],
    },
    Remove {
        id: String,
    },
    Align {
        id: String,
        reference: String,
        axis: Axis,
        anchor: Anchor,
    },
    Arrange {
        spacing_mm: f64,
    },
    Assign {
        id: String,
        material: String,
    },
    Boolean {
        target: String,
        tool: String,
        op: BooleanOp,
    },
    Split {
        id: String,
        new_id: String,
        axis: Axis,
        offset_mm: f64,
    },
}

fn check_text(field: &str, text: &str) -> Result<(), String> {
    if text.trim().is_empty() || text.len() > 1024 || text.chars().any(char::is_control) {
        return Err(format!("Enter a valid {field} (1–1024 bytes)"));
    }
    Ok(())
}

impl Part {
    fn rotate(&mut self, axis: Axis, degrees: f64) -> Result<(), String> {
        if !degrees.is_finite() {
            return Err("Enter a finite rotation in degrees".into());
        }
        let bounds = self.bounds()?;
        let center = (DVec3::from_array(bounds.min) + DVec3::from_array(bounds.max)) / 2.;
        let angle = (degrees % 360.).to_radians();
        let turn = match axis {
            Axis::X => DQuat::from_rotation_x(angle),
            Axis::Y => DQuat::from_rotation_y(angle),
            Axis::Z => DQuat::from_rotation_z(angle),
        };
        let offset = DVec3::from_array(self.placement.xyz) - center;
        self.placement.xyz = (center + turn * offset).to_array();
        if axis == Axis::Z {
            self.placement.rotation_deg = (self.placement.rotation_deg + degrees) % 360.;
        } else {
            // Compose the world turn with plate yaw and the current tilt in a
            // single orientation, regardless of how often the user rotates.
            let (source, tilt) = match &self.shape {
                Shape::Oriented { source, xyzw } => (source.as_ref(), DQuat::from_array(*xyzw)),
                source => (source, DQuat::IDENTITY),
            };
            let yaw = DQuat::from_rotation_z(self.placement.rotation_deg.to_radians());
            let combined = (turn * yaw * tilt).normalize();
            self.shape = if combined.xyz().length() < 1e-14 {
                source.clone()
            } else {
                Shape::Oriented {
                    source: Box::new(source.clone()),
                    xyzw: combined.to_array(),
                }
            };
            self.placement.rotation_deg = 0.;
        }
        self.placement.xyz[2] -= self.bounds()?.min[2];
        Ok(())
    }
}
impl Scene {
    pub(crate) fn part_index(&self, id: &str) -> Result<usize, String> {
        self.parts
            .iter()
            .position(|p| p.id == id)
            .ok_or_else(|| "Part no longer exists".to_string())
    }

    fn part_mut(&mut self, id: &str) -> Result<&mut Part, String> {
        let index = self.part_index(id)?;
        Ok(&mut self.parts[index])
    }

    fn align(
        &mut self,
        id: &str,
        reference: &str,
        axis: Axis,
        anchor: Anchor,
    ) -> Result<(), String> {
        if id == reference {
            return Err("Choose two different parts for alignment".into());
        }
        let coordinate = |part: &Part| -> Result<f64, String> {
            let bounds = part.bounds()?;
            let i = axis.index();
            Ok(match anchor {
                Anchor::Min => bounds.min[i],
                Anchor::Max => bounds.max[i],
                Anchor::Center => (bounds.min[i] + bounds.max[i]) / 2.,
            })
        };
        let reference_value = coordinate(&self.parts[self.part_index(reference)?])?;
        let target = self.part_mut(id)?;
        target.placement.xyz[axis.index()] += reference_value - coordinate(target)?;
        Ok(())
    }

    fn run_edit(&mut self, edit: Edit, opts: &FitOptions) -> Result<(), String> {
        match edit {
            Edit::Add(part) => self.parts.push(part),
            Edit::Reshape { id, shape } => self.part_mut(&id)?.shape = shape,
            Edit::Transform { id, placement } => self.part_mut(&id)?.placement = placement,
            Edit::Rotate { id, axis, degrees } => self.part_mut(&id)?.rotate(axis, degrees)?,
            Edit::Duplicate {
                id,
                new_id,
                offset_mm,
            } => {
                let mut part = self.parts[self.part_index(&id)?].clone();
                part.id = new_id;
                part.name.push_str(" copy");
                for (value, offset) in part.placement.xyz.iter_mut().zip(offset_mm) {
                    *value += offset;
                }
                self.parts.push(part);
            }
            Edit::Remove { id } => {
                let index = self.part_index(&id)?;
                self.parts.remove(index);
            }
            Edit::Align {
                id,
                reference,
                axis,
                anchor,
            } => self.align(&id, &reference, axis, anchor)?,
            Edit::Assign { id, material } => self.part_mut(&id)?.material = material,
            Edit::Boolean { target, tool, op } => self.combine_parts(&target, &tool, op)?,
            Edit::Split {
                id,
                new_id,
                axis,
                offset_mm,
            } => self.split_part(&id, new_id, axis, offset_mm)?,
            Edit::Arrange { spacing_mm } => {
                self.spacing_mm = spacing_mm;
                let mut plates = self.pack_plates(opts)?;
                if plates.len() != 1 {
                    return Err(format!(
                        "Parts require {} plates. Preview multiple plates.",
                        plates.len()
                    ));
                }
                *self = plates.remove(0);
            }
        }
        Ok(())
    }
}

impl Proposal {
    pub fn edit(scene: &Scene, edit: Edit) -> Result<Self, String> {
        Self::edit_with(scene, edit, &FitOptions::default())
    }

    /// Invalid geometry is rejected here. Printable area errors are available
    /// via preview().fit_with(opts), allowing the user to correct placement.
    pub fn edit_with(scene: &Scene, edit: Edit, opts: &FitOptions) -> Result<Self, String> {
        Self::edit_with_budget(scene, edit, opts, SolidBudget::default())
    }

    pub fn edit_with_budget(
        scene: &Scene,
        edit: Edit,
        opts: &FitOptions,
        budget: SolidBudget,
    ) -> Result<Self, String> {
        if !scene.parts.is_empty() {
            scene.check_layout(opts)?;
        }
        let mut after = scene.clone();
        let changed = match &edit {
            Edit::Boolean { target, .. } => vec![(target.clone(), Change::Added(1))],
            Edit::Split { id, new_id, .. } => vec![
                (id.clone(), Change::Added(1)),
                (new_id.clone(), Change::Added(1)),
            ],
            Edit::Reshape { id, .. } => {
                let previous = &scene.parts[scene.part_index(id)?].shape;
                vec![(id.clone(), Change::Reshaped(Some(previous)))]
            }
            Edit::Add(part) => vec![(part.id.clone(), Change::Reshaped(None))],
            _ => Vec::new(),
        };
        after.run_edit(edit, opts)?;
        if !after.parts.is_empty() {
            after.check_layout(opts)?;
        }
        for part in &mut after.parts {
            check_text("part ID", &part.id)?;
            check_text("name", &part.name)?;
            check_text("material", &part.material)?;
            let mesh = if let Some((_, change)) = changed.iter().find(|(id, _)| *id == part.id) {
                part.shape.prepare_change(*change, budget)?
            } else {
                part.mesh()?
            };
            mesh.placed(part.placement)?;
        }
        Ok(Self {
            base: scene.clone(),
            after,
        })
    }
}
