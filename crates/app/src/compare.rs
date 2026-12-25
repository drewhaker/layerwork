//! A text comparison uses the same stable part IDs as the viewport and manifests.
use crate::workbench::{printer_name, Design};
use layerwork_domain::{Part, Shape};
use std::collections::BTreeMap;

pub fn revisions(a: &Design, b: &Design) -> Vec<String> {
    let mut changes = Vec::new();
    if a.scene.printer != b.scene.printer {
        changes.push(format!(
            "Printer: {} → {}",
            printer_name(&a.scene.printer),
            printer_name(&b.scene.printer)
        ));
    }
    let before: BTreeMap<_, _> = a.scene.parts.iter().map(|p| (&p.id, p)).collect();
    let after: BTreeMap<_, _> = b.scene.parts.iter().map(|p| (&p.id, p)).collect();
    for (id, old) in &before {
        match after.get(id) {
            None => changes.push(format!("Removed {} ({id})", old.name)),
            Some(new) => compare_part(old, new, &mut changes),
        }
    }
    for (id, new) in after {
        if !before.contains_key(id) {
            changes.push(format!("Added {} ({id})", new.name));
        }
    }
    if a.scene.spacing_mm != b.scene.spacing_mm {
        changes.push(format!(
            "Part clearance: {} → {} mm",
            a.scene.spacing_mm, b.scene.spacing_mm
        ));
    }
    if a.wall_speed != b.wall_speed {
        changes.push(format!(
            "Outer wall: {} → {} mm/s",
            a.wall_speed, b.wall_speed
        ));
    }
    changes
}
fn compare_part(old: &Part, new: &Part, out: &mut Vec<String>) {
    if old.name != new.name {
        out.push(format!("Renamed {} → {}", old.name, new.name));
    }
    if old.material != new.material {
        out.push(format!(
            "{} material: {} → {}",
            new.name, old.material, new.material
        ));
    }
    if old.placement != new.placement {
        out.push(format!(
            "{} placement: {:?} → {:?}",
            new.name, old.placement, new.placement
        ));
    }
    if old.shape != new.shape {
        match (&old.shape, &new.shape) {
            (Shape::Pin(a), Shape::Pin(b)) => {
                for (label, x, y) in [
                    ("shank", a.shank_mm, b.shank_mm),
                    ("head", a.head_mm, b.head_mm),
                    ("lip", a.lip_mm, b.lip_mm),
                    ("slot", a.slot_mm, b.slot_mm),
                ] {
                    if x != y {
                        out.push(format!("{} {label}: {x} → {y} mm", new.name));
                    }
                }
            }
            _ => out.push(format!("{} geometry replaced", new.name)),
        }
    }
}
