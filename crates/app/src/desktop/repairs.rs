//! Every repair is evaluated on a private design copy. A boundary with more
//! than one possible filling is deliberately left for a modeling tool.
use super::*;
use layerwork_domain::Mesh;

fn fill_triangle(mesh: &mut Mesh) -> bool {
    let mut edges = BTreeMap::<(u32, u32), Vec<(u32, u32)>>::new();
    for &[a, b, c] in &mesh.triangles {
        for (x, y) in [(a, b), (b, c), (c, a)] {
            edges.entry((x.min(y), x.max(y))).or_default().push((y, x));
        }
    }
    if edges.values().any(|e| e.len() > 2) {
        return false;
    }
    let boundary: Vec<_> = edges
        .values()
        .filter(|e| e.len() == 1)
        .map(|e| e[0])
        .collect();
    if boundary.len() != 3 {
        return false;
    }
    let (a, b) = boundary[0];
    let Some(&(_, c)) = boundary.iter().find(|(x, _)| *x == b) else {
        return false;
    };
    if !boundary.contains(&(c, a)) {
        return false;
    }
    mesh.triangles.push([a, b, c]);
    if mesh.surface_issues().is_ok_and(|issues| issues.is_empty()) {
        return true;
    }
    mesh.triangles.pop();
    false
}

pub(super) fn propose(original: &Design) -> Result<Design> {
    let mut copy = original.clone();
    let report = copy.fit();
    let volume = copy.scene.printer.volume_mm();
    let brim = copy
        .clearance_for(copy.scene.printer, &copy.clearance)
        .brim_mm;
    let mut changed = false;
    for part in &mut copy.scene.parts {
        if !report.offending.contains(&part.id) {
            continue;
        }
        if let Shape::Mesh(mesh) = &mut part.shape {
            changed |= fill_triangle(mesh);
        }
        let bounds = part.bounds().map_err(anyhow::Error::msg)?;
        for (axis, limit) in volume.iter().enumerate() {
            let margin = if axis == 2 { 0. } else { brim };
            let low = margin - bounds.min[axis];
            let high = limit - margin - bounds.max[axis];
            if low <= high {
                let step = 0_f64.clamp(low, high);
                if step.abs() > 1e-6 {
                    part.placement.xyz[axis] += step;
                    changed = true;
                }
            }
        }
    }
    if changed && copy.fit().errors.is_empty() {
        copy.validate()?;
        return Ok(copy);
    }
    // One bounded retry can resolve overlaps introduced by moving a part to
    // the plate edge. Never resize a part to make it fit.
    copy.arrange(copy.scene.spacing_mm, copy.clearance.clone())?;
    copy.validate()?;
    for (i, scene) in copy.plates().enumerate() {
        if !scene.parts.is_empty() {
            if let Some(issue) = copy.check_plate(scene).errors.first() {
                anyhow::bail!("Plate {} · {issue}. No safe automatic fix found.", i + 1);
            }
        }
    }
    anyhow::ensure!(copy.bytes()? != original.bytes()?, "No repair is needed.");
    Ok(copy)
}

impl App {
    pub(super) fn preview_repair(&mut self) {
        self.act("Preview geometry repair",|bench|{
            let next=propose(&bench.design)?;
            let mut review=Review::new(bench,"Review geometry repair",next)?;
            review.warnings.push("Applying protects the previous draft with a checkpoint. Check the new placement and any filled triangle.".into());
            let mut preview=Preview::from_review(bench,review,false)?;
            preview.repair=true;
            Ok(Notice {preview:Some(preview),..note("Review the repair or discard it.")})
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repair_only_closes_one_triangular_boundary() {
        let mut mesh = Mesh {
            vertices: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            triangles: vec![[0, 2, 1], [0, 1, 3], [1, 2, 3]],
        };
        let original = mesh.clone();
        assert!(fill_triangle(&mut mesh));
        assert!(mesh.surface_issues().unwrap().is_empty());
        assert_eq!(original.triangles.len(), 3);
        let mut open = original;
        open.triangles.pop();
        assert!(!fill_triangle(&mut open));
        assert_eq!(open.triangles.len(), 2);
    }
    #[test]
    fn proposal_is_detached_until_explicit_application() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut b = Bench::create(&temp.path().join("rack"), true, temp.path())?;
        let mut outside = b.design.clone();
        outside.scene.parts.truncate(1);
        outside.scene.parts[0].placement.xyz[0] = -500.;
        b.draft(outside.clone())?;
        let before = b.project.head()?;
        let fixed = propose(&outside)?;
        assert_eq!(b.design.bytes()?, outside.bytes()?);
        assert_eq!(before, b.project.head()?);
        assert!(fixed.fit().errors.is_empty());
        let review = Review::new(&b, "Repair", fixed)?;
        b.accept_repair(review)?;
        assert_ne!(before, b.project.head()?);
        b.undo()?;
        assert_eq!(outside.bytes()?, b.design.bytes()?);
        Ok(())
    }
}
