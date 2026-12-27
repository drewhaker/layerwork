//! A text comparison uses the same stable part IDs as the viewport and manifests.
use crate::workbench::{printer_name, Design};
use layerwork_domain::{Part, Printer, Shape};
use std::collections::BTreeMap;

pub fn revisions(a: &Design, b: &Design) -> Vec<String> {
    let mut changes = Vec::new();
    for printer in Printer::ALL {
        let old = a.hardware.get(printer);
        let new = b.hardware.get(printer);
        if old != new {
            changes.push(format!(
                "{} · {} mm nozzle · {} → {} mm nozzle · {}",
                printer_name(&printer),
                old.nozzle.mm(),
                old.surface.label(),
                new.nozzle.mm(),
                new.surface.label(),
            ));
        }
    }
    for number in 1..=a.count().max(b.count()) {
        let pair = (a.plates().nth(number - 1), b.plates().nth(number - 1));
        let (Some(old), Some(new)) = pair else {
            changes.push(format!(
                "Plate {number} {}",
                if pair.0.is_some() { "removed" } else { "added" }
            ));
            continue;
        };
        let mut plate_changes = Vec::new();
        compare_plate(old, new, &mut plate_changes);
        if !plate_changes.is_empty() && (a.count() > 1 || b.count() > 1) {
            changes.push(format!("Plate {number}"));
        }
        changes.extend(plate_changes);
    }
    fn index(d: &Design) -> BTreeMap<&str, (usize, &Part)> {
        d.plates()
            .enumerate()
            .flat_map(|(plate, scene)| {
                scene
                    .parts
                    .iter()
                    .map(move |part| (part.id.as_str(), (plate + 1, part)))
            })
            .collect()
    }
    let before = index(a);
    let after = index(b);
    for (id, (source, old)) in &before {
        if !after.contains_key(id) {
            changes.push(format!("Removed {} ({id}) · Plate {source}", old.name));
        }
    }
    for (id, (destination, part)) in after {
        if let Some((source, old)) = before.get(id) {
            if *source != destination {
                changes.push(format!(
                    "{} moved · Plate {source} → Plate {destination}",
                    part.name
                ));
            }
            compare_part(old, part, &mut changes);
            if old.material != part.material
                || a.colors.get(&part.id) != b.colors.get(&part.id)
                || a.links.get(&part.id) != b.links.get(&part.id)
            {
                changes.push(format!(
                    "{}\nBefore · {}\nAfter · {}",
                    part.name,
                    paint(a, old),
                    paint(b, part)
                ));
            }
        } else {
            changes.push(format!("Added {} ({id}) · Plate {destination}", part.name));
            if b.colors.contains_key(&part.id) {
                changes.push(format!("{} · {}", part.name, paint(b, part)));
            }
        }
    }
    if a.concept != b.concept {
        changes.push("Approved design concept changed".into());
    }
    if a.cad_sources != b.cad_sources {
        changes.push("CadQuery templates changed".into());
    }
    if a.instances != b.instances {
        changes.push("Physical printer configuration changed".into());
    }
    if a.sources != b.sources {
        changes.push("Source references changed · details unknown".into());
    }
    if a.process != b.process {
        changes.push(format!(
            "Process changed to {}",
            b.process
                .as_ref()
                .map_or("legacy settings", |p| p.name.as_str())
        ));
    }
    for (id, link) in &b.links {
        if a.links.get(id) != Some(link) {
            changes.push(format!(
                "{id} · {} · {} °C bed · {}",
                link.label(),
                link.profile.bed,
                link.profile.rationale
            ));
        }
    }
    for id in a.links.keys().filter(|id| !b.links.contains_key(*id)) {
        changes.push(format!("{id} · removed inlay"));
    }
    if a.clearance != b.clearance {
        changes.push("Brim or reserved areas changed".into());
    }
    if a.wall_speed != b.wall_speed {
        changes.push(format!(
            "Outer wall: {} → {} mm/s",
            a.wall_speed, b.wall_speed
        ));
    }
    changes
}
fn paint(design: &Design, part: &Part) -> String {
    let name = |id: &String| {
        let f = &design.profiles[id];
        format!("{} {} ({})", f.name, f.color, id.get(..8).unwrap_or(id))
    };
    if let Some(plan) = design.colors.get(&part.id) {
        let cuts = plan
            .offsets_mm
            .iter()
            .map(|n| {
                format!("{n:.4}")
                    .trim_end_matches('0')
                    .trim_end_matches('.')
                    .to_owned()
            })
            .collect::<Vec<_>>()
            .join(", ");
        let colors = plan
            .profiles
            .iter()
            .map(name)
            .collect::<Vec<_>>()
            .join("\n  ");
        return format!(
            "{:?} bands · cuts at {cuts} mm from minimum\n  {colors}",
            plan.axis
        );
    }
    if let Some(link) = design.link(&part.id) {
        return format!(
            "{} + {} inlay",
            name(&part.material),
            name(&link.members[1])
        );
    }
    name(&part.material)
}
fn compare_plate(
    a: &layerwork_domain::Scene,
    b: &layerwork_domain::Scene,
    changes: &mut Vec<String>,
) {
    if a.printer != b.printer {
        changes.push(format!(
            "Printer: {} → {}",
            printer_name(&a.printer),
            printer_name(&b.printer)
        ));
    }
    if a.spacing_mm != b.spacing_mm {
        changes.push(format!(
            "Part clearance: {} → {} mm",
            a.spacing_mm, b.spacing_mm
        ));
    }
}
fn compare_part(old: &Part, new: &Part, out: &mut Vec<String>) {
    if old.name != new.name {
        out.push(format!("Renamed {} → {}", old.name, new.name));
    }
    if old.placement.scale != new.placement.scale {
        out.push(format!(
            "{} scale · {:.2}% → {:.2}%",
            new.name,
            old.placement.scale * 100.,
            new.placement.scale * 100.
        ));
    }
    if old.placement.rotation_deg != new.placement.rotation_deg {
        out.push(format!(
            "{} rotation · {:.2}° → {:.2}°",
            new.name, old.placement.rotation_deg, new.placement.rotation_deg
        ));
    }
    if old.shape != new.shape || old.placement != new.placement {
        if let (Ok(a), Ok(b)) = (old.bounds(), new.bounds()) {
            let (start, end) = (a.base_center(), b.base_center());
            let [dx, dy, dz]: [f64; 3] = std::array::from_fn(|i| end[i] - start[i]);
            if [dx, dy, dz].iter().any(|v| v.abs() > 1e-6) {
                out.push(format!(
                    "{} moved · X {dx:+.2}  Y {dy:+.2}  Z {dz:+.2} mm",
                    new.name
                ));
            }
            if a.size()
                .iter()
                .zip(b.size())
                .any(|(v, w)| (v - w).abs() > 1e-6)
            {
                let [x, y, z] = a.size();
                let [w, d, h] = b.size();
                out.push(format!(
                    "{}: {x:.2} × {y:.2} × {z:.2} → {w:.2} × {d:.2} × {h:.2} mm (X {:+.2}, Y {:+.2}, Z {:+.2})",
                    new.name, w-x, d-y, h-z
                ));
            }
        } else {
            out.push(format!("{} · dimensional differences unknown", new.name));
        }
    }
    if old.shape != new.shape {
        match (&old.shape, &new.shape) {
            (
                Shape::Cylinder {
                    diameter_mm: d1,
                    height_mm: h1,
                },
                Shape::Cylinder {
                    diameter_mm: d2,
                    height_mm: h2,
                },
            ) => {
                for (label, x, y) in [("diameter", d1, d2), ("height", h1, h2)] {
                    let (x, y) = (x * old.placement.scale, y * new.placement.scale);
                    if x != y {
                        out.push(format!(
                            "{} {label} · {x:.2} → {y:.2} mm ({:+.2} mm)",
                            new.name,
                            y - x
                        ));
                    }
                }
            }
            (Shape::Pin(a), Shape::Pin(b)) => {
                let a = a.scaled_dimensions(old.placement.scale);
                let b = b.scaled_dimensions(new.placement.scale);
                for (label, x, y) in [
                    ("shank", a.shank_mm, b.shank_mm),
                    ("head", a.head_mm, b.head_mm),
                    ("lip", a.lip_mm, b.lip_mm),
                    ("slot", a.slot_mm, b.slot_mm),
                ] {
                    if x != y {
                        out.push(format!(
                            "{} {label}: {x} → {y} mm ({:+.2} mm)",
                            new.name,
                            y - x
                        ));
                    }
                }
            }
            _ => out.push(format!(
                "{} geometry replaced · exact feature differences unknown",
                new.name
            )),
        }
    }
}

#[cfg(test)]
mod comparison_tests {
    use super::*;
    use layerwork_domain::Scene;

    #[test]
    fn cylinder_dimensions_are_signed_and_reversible() {
        let mut a = Design::new(Scene::pins());
        let cylinder = |diameter_mm, height_mm| Shape::Cylinder {
            diameter_mm,
            height_mm,
        };
        a.scene.parts[0].shape = cylinder(8.9, 22.);
        let mut b = a.clone();
        b.scene.parts[0].shape = cylinder(9.1, 22.);
        let mut c = b.clone();
        c.scene.parts[0].shape = cylinder(9.1, 26.);
        for (start, end, name, amount) in [(&a, &b, "diameter", "0.20"), (&b, &c, "height", "4.00")]
        {
            for (from, to, sign) in [(start, end, "+"), (end, start, "-")] {
                let delta = format!("({sign}{amount} mm)");
                assert!(revisions(from, to)
                    .iter()
                    .any(|line| line.contains(name) && line.contains(&delta)));
            }
        }
    }

    #[test]
    fn moved_parts_keep_their_identity() {
        let a = Design::new(Scene::pins());
        let mut b = a.clone();
        b.add_plate().unwrap();
        b.select(1).unwrap();
        b.move_part(&a.scene.parts[0].id, 2).unwrap();
        let changes = revisions(&a, &b);
        assert!(changes.iter().any(|s| s.contains("Plate 1 → Plate 2")));
        assert!(!changes
            .iter()
            .any(|s| s.starts_with("Added") || s.starts_with("Removed")));
    }
}
