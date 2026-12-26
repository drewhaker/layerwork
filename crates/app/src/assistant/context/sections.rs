//! A few sample lines let a model estimate openings, webs and wall thickness
//! without sending vertex arrays, an attachment or the original source file.
//! A surface crossing on its own does not imply a closed or printable object.
use super::*;
use layerwork_domain::{Bounds, Mesh};

fn round(v: f64) -> f64 {
    (v * 1000.).round() / 1000.
}

// Intersect a line parallel to axis with the triangle projected onto the
// other two axes. Coplanar triangles have no isolated crossing.
fn crossings(mesh: &Mesh, axis: usize, at: [f64; 3]) -> Vec<f64> {
    let u = (axis + 1) % 3;
    let v = (axis + 2) % 3;
    let mut hits = Vec::new();
    for tri in &mesh.triangles {
        let [a, b, c] = tri.map(|i| &mesh.vertices[i as usize]);
        if at[u] < a[u].min(b[u]).min(c[u])
            || at[u] > a[u].max(b[u]).max(c[u])
            || at[v] < a[v].min(b[v]).min(c[v])
            || at[v] > a[v].max(b[v]).max(c[v])
        {
            continue;
        }
        let det = (b[u] - a[u]) * (c[v] - a[v]) - (c[u] - a[u]) * (b[v] - a[v]);
        if det.abs() < 1e-12 {
            continue;
        }
        let s = ((at[u] - a[u]) * (c[v] - a[v]) - (at[v] - a[v]) * (c[u] - a[u])) / det;
        let t = ((at[v] - a[v]) * (b[u] - a[u]) - (at[u] - a[u]) * (b[v] - a[v])) / det;
        if s >= 0. && t >= 0. && s + t <= 1. {
            hits.push(round(
                a[axis] + s * (b[axis] - a[axis]) + t * (c[axis] - a[axis]),
            ));
            if hits.len() > 128 {
                // An incomplete sequence is misleading for fitting.
                return Vec::new();
            }
        }
    }
    hits.sort_by(f64::total_cmp);
    hits.dedup();
    hits
}

pub(super) fn sample(mesh: &Mesh, bounds: Bounds) -> Vec<Value> {
    let size = bounds.size();
    let mut rows = Vec::new();
    for axis in 0..3 {
        for (u, v) in [(0.5, 0.5), (0.25, 0.5), (0.75, 0.5), (0.5, 0.1), (0.5, 0.9)] {
            // Avoid aligning a ray exactly with the seams in a symmetric mesh.
            let mut point = [0.; 3];
            for (i, k) in [
                ((axis + 1) % 3, u + 0.000001),
                ((axis + 2) % 3, v + 0.0000003),
            ] {
                point[i] = bounds.min[i] + size[i] * k;
            }
            let hits = crossings(mesh, axis, point);
            if hits.is_empty() || hits.len() > 32 {
                continue;
            }
            let mut at = point.map(|p| Some(round(p)));
            at[axis] = None;
            rows.push(json!({"at_xyz_mm":at,"crossings_mm":hits}));
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use layerwork_domain::BooleanOp;
    #[test]
    fn oriented_plate_samples_report_real_slot_edges_in_bed_coordinates() -> Result<()> {
        let mut p = Part {
            name: "Slotted panel".into(),
            id: "panel".into(),
            material: "pla".into(),
            shape: Shape::Boolean {
                base: Box::new(Shape::Box {
                    size: [40., 20., 3.],
                }),
                tool: Box::new(Shape::Box {
                    size: [12., 10., 5.],
                }),
                tool_placement: Placement {
                    xyz: [14., 5., -1.],
                    ..Default::default()
                },
                op: BooleanOp::Cut,
            },
            placement: Placement {
                xyz: [60., 20., 0.],
                rotation_deg: 90.,
                ..Default::default()
            },
        };
        p.shape = Shape::Mesh(p.mesh().map_err(anyhow::Error::msg)?);
        let rows = sample(
            &p.placed_mesh().map_err(anyhow::Error::msg)?,
            p.bounds().map_err(anyhow::Error::msg)?,
        );
        assert_eq!(
            rows[0],
            json!({"at_xyz_mm":[null,40.,1.5],"crossings_mm":[40.,45.,55.,60.]})
        );
        assert!(rows
            .iter()
            .any(|r| r["crossings_mm"] == json!([20., 34., 46., 60.])));
        assert!(rows.iter().any(|r| r["crossings_mm"] == json!([0., 3.])));
        let mut scene = layerwork_domain::Scene::pins();
        scene.parts = (0..5)
            .map(|i| Part {
                id: format!("panel-{i}"),
                ..p.clone()
            })
            .collect();
        let d = Design::new(scene);
        let data = plate(&d, &d.scene, 1, Some(4))?;
        let parts = data["parts"].as_array().unwrap();
        assert_eq!(
            parts
                .iter()
                .filter(|p| p.get("surface_samples").is_some())
                .count(),
            4
        );
        assert!(parts[3].get("surface_samples").is_none());
        assert_eq!(parts[4]["id"], "panel-4");
        assert_eq!(parts[4]["surface_samples"], json!(rows));
        Ok(())
    }
}
