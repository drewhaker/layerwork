//! Bind proposal-local names in order, then check every operand against
//! its transmitted plate in Request::checked. Permanent IDs are local.
use super::*;
use std::collections::BTreeMap;

#[derive(Clone)]
pub(super) struct Operand {
    pub id: String,
    pub created_by: Option<usize>,
}

// Measure only after a rejected union, while the staged scene still contains
// the two parts. Bounds can rule out contact, but cannot prove solid overlap.
// Keep measurements in the UI context and the fixed cause in diagnostics.
pub(super) fn join_hint(design: &Design, id: &str, tool_id: &str) -> Option<String> {
    let bounds = |id: &str| {
        design
            .scene
            .parts
            .iter()
            .find(|p| p.id == id)?
            .bounds()
            .ok()
    };
    let base = bounds(id)?;
    let tool = bounds(tool_id)?;
    let mut shifts = Vec::new();
    for (i, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        let low = base.min[i] - tool.max[i];
        let high = tool.min[i] - base.max[i];
        let (gap, direction) = if low > high {
            (low, "+")
        } else {
            (high, "−")
        };
        if gap.abs() <= layerwork_domain::FIT_EPSILON {
            shifts.push(format!("{direction}{axis} (bounds touch)"));
        } else if gap > 0. {
            let distance = if gap < 0.001 {
                "under 0.001".to_owned()
            } else {
                format!("{gap:.3}")
            };
            shifts.push(format!("{direction}{axis} (gap {distance} mm)"));
        }
    }
    Some(if shifts.is_empty() {
        "The bounds overlap but the solids share no measurable volume. Check for openings or an offset after splitting.".into()
    } else {
        format!(
            "Move the joining piece past contact toward {} in bed coordinates.",
            shifts.join(" and ")
        )
    })
}

impl Request {
    pub(super) fn scope(&self, plate: usize) -> Option<(&BTreeSet<String>, bool)> {
        if plate == self.plate {
            Some((&self.targets, self.full_plate))
        } else {
            self.others
                .iter()
                .find(|(n, _)| *n == plate)
                .map(|(_, other)| (&other.parts, other.complete))
        }
    }

    pub(super) fn resolve_parts(&self, operations: &mut [Operation]) -> Result<Vec<Vec<Operand>>> {
        let mut aliases = BTreeMap::<String, Operand>::new();
        let mut operands = Vec::new();
        let mut consumed = BTreeSet::new();
        for (index, op) in operations.iter_mut().enumerate() {
            bounded(&serde_json::to_string(op)?, 8192)?;
            match op {
                Operation::RemoveParts { ids } => {
                    ensure!(
                        (1..=16).contains(&ids.len())
                            && ids.iter().collect::<BTreeSet<_>>().len() == ids.len(),
                        "Choose 1–16 distinct parts to remove"
                    );
                }
                Operation::UnionPattern { offsets_mm, .. } => {
                    ensure!(
                        (1..=16).contains(&offsets_mm.len()),
                        "Choose 1–16 placements for the pattern"
                    );
                }
                _ => {}
            }
            let mut inputs = Vec::new();
            for id in op.inputs_mut() {
                if let Some(alias) = aliases.get(id) {
                    *id = alias.id.clone();
                    inputs.push(alias.clone());
                } else {
                    inputs.push(Operand {
                        id: id.clone(),
                        created_by: None,
                    });
                }
                ensure!(
                    !consumed.contains(id),
                    "This part was already removed or joined"
                );
            }
            operands.push(inputs);
            match op {
                Operation::Remove { id } => {
                    consumed.insert(id.clone());
                }
                Operation::RemoveParts { ids } => consumed.extend(ids.iter().cloned()),
                Operation::Union { id, tool_id } | Operation::UnionPattern { id, tool_id, .. } => {
                    ensure!(
                        id != tool_id,
                        "Choose different parts for the base and tool"
                    );
                    consumed.insert(tool_id.clone());
                }
                Operation::CopyPart {
                    as_id: Some(alias), ..
                }
                | Operation::Duplicate {
                    as_id: Some(alias), ..
                }
                | Operation::Split {
                    upper_as_id: Some(alias),
                    ..
                } => {
                    ensure!(
                        alias
                            .strip_prefix('$')
                            .is_some_and(|name| (1..=32).contains(&name.len())
                                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
                            && !self.reserved_aliases.contains(alias)
                            && !aliases.contains_key(alias),
                        "Use a unique temporary part name like $base"
                    );
                    let generated = Uuid::new_v4().to_string();
                    aliases.insert(
                        alias.clone(),
                        Operand {
                            id: generated.clone(),
                            created_by: Some(index),
                        },
                    );
                    *alias = generated;
                }
                _ => {}
            }
        }
        Ok(operands)
    }
}

impl Operation {
    // Derive review details from the staged parts, including temporary copies
    // that will no longer appear in the final scene comparison.
    pub(super) fn transfer_detail(&self, design: &Design) -> Option<String> {
        let plate = design.plate();
        let current = |id: &str| design.scene.parts.iter().find(|p| p.id == id);
        match self {
            Self::CopyPart {
                id,
                source_plate,
                offset_mm,
                ..
            } => {
                let part = design
                    .plates()
                    .nth(source_plate.checked_sub(1)?)?
                    .parts
                    .iter()
                    .find(|p| p.id == *id)?;
                Some(format!(
                    "Copy {} · Plate {source_plate} → Plate {plate} · XYZ offset {offset_mm:?} mm",
                    part.name
                ))
            }
            Self::Split {
                id,
                axis,
                offset_mm,
                ..
            } => Some(format!(
                "Plate {plate} · Split {} at {offset_mm} mm from its {axis:?} minimum",
                current(id)?.name
            )),
            Self::Union { id, tool_id } | Self::UnionPattern { id, tool_id, .. } => {
                let tool = current(tool_id)?;
                let placement = tool.placement;
                let mut detail = format!(
                    "Plate {plate} · Join {} into {} · XYZ {:?} mm · {}° · {}%",
                    tool.name,
                    current(id)?.name,
                    placement.xyz,
                    placement.rotation_deg,
                    placement.scale * 100.
                );
                if let Self::UnionPattern { offsets_mm, .. } = self {
                    detail.push_str(&format!(
                        " · {} placements · XYZ offsets {offsets_mm:?} mm",
                        offsets_mm.len()
                    ));
                }
                Some(detail)
            }
            _ => None,
        }
    }
}
