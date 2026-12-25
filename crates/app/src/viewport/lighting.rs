//! Smooth lighting follows the camera. Only the normals of neighbouring
//! faces with a gentle bend are blended, so a slot stays a sharp cut.
use super::{vec2, Color32, Mesh, Projection, Vec2};

type Normal = [f32; 3];

/// Approximate the extra saturation from light scattering within coloured
/// plastic. Neutrals stay neutral and the brightest channel is unchanged.
pub(super) fn diffuse(base: Color32) -> Color32 {
    let rgb = [base.r(), base.g(), base.b()];
    let peak = rgb.into_iter().max().unwrap().max(1) as f32;
    let [r, g, b] = rgb.map(|v| (v as f32 * (0.55 + 0.45 * (v as f32 / peak))) as u8);
    Color32::from_rgb(r, g, b)
}

fn dot(a: Normal, b: Normal) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(n: Normal) -> Normal {
    let inverse = 1. / dot(n, n).sqrt().max(f32::MIN_POSITIVE);
    n.map(|x| x * inverse)
}

#[derive(Default)]
pub(super) struct Normals {
    pub corners: Vec<[u32; 3]>,
    directions: Vec<Normal>,
}

impl Normals {
    pub fn new(mesh: &Mesh) -> Self {
        // Several groups can meet at the same position. Keep each group's
        // original direction as the threshold to bound both rounding and
        // work per vertex, even at the centre of a very large triangle fan.
        let mut heads = vec![None; mesh.vertices.len()];
        let mut groups = Vec::<(Normal, Option<usize>)>::new();
        let mut directions = Vec::<Normal>::new();
        let mut corners = Vec::with_capacity(mesh.triangles.len());
        for tri in &mesh.triangles {
            let p = tri.map(|i| mesh.vertices[i as usize]);
            let edge = |i: usize| std::array::from_fn(|a| (p[(i + 1) % 3][a] - p[i][a]) as f32);
            let edges = [edge(0), edge(1), edge(2)];
            let [u, v, _] = edges;
            let normal = unit([
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ]);
            let edges = edges.map(unit);
            corners.push(std::array::from_fn(|i| {
                let head = &mut heads[tri[i] as usize];
                let mut current = *head;
                let index = loop {
                    let Some(index) = current else {
                        let index = groups.len();
                        groups.push((normal, *head));
                        directions.push([0.; 3]);
                        *head = Some(index);
                        break index;
                    };
                    if dot(normal, groups[index].0) >= 0.92 {
                        break index;
                    }
                    current = groups[index].1;
                };
                // Angle weighting keeps an arbitrary triangulation diagonal
                // from making the two ends of a cylinder shade differently.
                let angle = (-dot(edges[i], edges[(i + 2) % 3])).clamp(-1., 1.).acos();
                for (value, n) in directions[index].iter_mut().zip(normal) {
                    *value += angle * n;
                }
                index as u32
            }));
        }
        for n in &mut directions {
            *n = unit(*n);
        }
        Self {
            corners,
            directions,
        }
    }

    /// Diffuse multiplier and white reflected light per smooth corner.
    /// Evaluate the lights per normal, then interpolate across each face.
    pub fn illuminate(&self, camera: Projection) -> Vec<Vec2> {
        let (s, c) = camera.yaw;
        let (sp, cp) = camera.pitch;
        self.directions
            .iter()
            .map(|&[x, y, up]| {
                let right = x * c - y * s;
                let front = -x * s - y * c;
                let toward_eye = front * cp + up * sp;
                let key = (right * 0.59 + front * 0.29 + up * 0.75).max(0.);
                let diffuse = 0.46 + 0.17 * up + 0.52 * key + 0.17 * toward_eye.abs();
                // Two broad studio lights and a narrow grazing highlight.
                let soft = (0.68 * right + 0.73 * front + 0.07 * up).max(0.).powi(10);
                let rim = (-0.92 * right + 0.38 * front + 0.07 * up).max(0.).powi(26);
                let grazing = (1. - toward_eye.abs()).max(0.).powi(5);
                let reflection = soft * 16. + rim * 31. + grazing * 13. + up.max(0.) * 4.;
                vec2(diffuse, reflection)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoothly_curved_walls_keep_flat_caps_and_crisp_undercuts() {
        let part = layerwork_domain::Scene::pins().parts.remove(0);
        let mesh = part.placed_mesh().unwrap();
        let normals = Normals::new(&mesh);
        let [x0, y0, z0] = mesh.vertices[0];
        let mut surfaces = std::collections::BTreeSet::new();
        for (tri, indices) in mesh.triangles.iter().zip(&normals.corners) {
            for (&vertex, &index) in tri.iter().zip(indices) {
                if mesh.vertices[vertex as usize] == [x0, y0, z0] {
                    surfaces.insert(index);
                }
            }
        }
        assert_eq!(
            surfaces.len(),
            2,
            "wall and underside have separate normals"
        );
        let mut values = surfaces.into_iter().map(|i| normals.directions[i as usize]);
        assert!(values.any(|[_, _, z]| z < -0.99));
        for &n in &normals.directions {
            assert!((dot(n, n) - 1.).abs() < 0.00001);
        }
    }
}
