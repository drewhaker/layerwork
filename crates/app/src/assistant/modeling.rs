//! Bounded recipes, never a model-supplied mesh, program or filesystem path.
//! Keep each feature in the part's local coordinates so moving or rotating
//! the resulting object preserves the relative placement of its cuts.
use super::*;
use layerwork_domain::BooleanOp;

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Primitive {
    Box {
        size_mm: [f64; 3],
    },
    Cylinder {
        diameter_mm: f64,
        height_mm: f64,
    },
    Sphere {
        diameter_mm: f64,
    },
    Extrusion {
        outline_mm: Vec<[f64; 2]>,
        height_mm: f64,
    },
}

impl Primitive {
    pub(super) fn shape(self) -> Result<Shape> {
        Ok(match self {
            Self::Box { size_mm } => Shape::Box { size: size_mm },
            Self::Cylinder {
                diameter_mm,
                height_mm,
            } => Shape::Cylinder {
                diameter_mm,
                height_mm,
            },
            Self::Sphere { diameter_mm } => Shape::Sphere { diameter_mm },
            Self::Extrusion {
                mut outline_mm,
                height_mm,
            } => {
                if outline_mm.first() == outline_mm.last() {
                    outline_mm.pop();
                }
                ensure!(
                    (3..=128).contains(&outline_mm.len()),
                    "Use 3 to 128 distinct outline points"
                );
                Shape::Extrude {
                    outline: outline_mm,
                    height_mm,
                }
            }
        })
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Method {
    Join,
    Cut,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Feature {
    operation: Method,
    xyz: [f64; 3],
    #[serde(default)]
    rotation_deg: f64,
    shape: Primitive,
}

pub(super) fn build(
    mut base: Shape,
    features: Vec<Feature>,
    scale: f64,
    budget: layerwork_domain::SolidBudget,
) -> Result<Shape> {
    ensure!(features.len() <= 8, "Use at most eight features in a solid");
    let count = features.len();
    for feature in features {
        base = Shape::Boolean {
            base: Box::new(base),
            tool: Box::new(feature.shape.shape()?),
            // Model-supplied dimensions are physical. Convert to the
            // target's local space exactly once, before its outer scale.
            tool_placement: Placement {
                xyz: feature.xyz.map(|mm| mm / scale),
                rotation_deg: feature.rotation_deg,
                scale: scale.recip(),
            },
            op: match feature.operation {
                Method::Join => BooleanOp::Union,
                Method::Cut => BooleanOp::Cut,
            },
        };
    }
    if count > 0 {
        base.prepare_features(count, budget)
            .map_err(anyhow::Error::msg)?;
    }
    Ok(base)
}
