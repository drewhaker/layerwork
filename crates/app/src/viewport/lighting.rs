//! Smooth lighting follows the camera. Only the normals of neighbouring
//! faces with a gentle bend are blended, so a slot stays a sharp cut.
use super::{vec2, Bounds, Color32, Mesh, Projection, Vec2};

type Normal = [f32; 3];

/// Approximate the extra saturation from light scattering within coloured
/// plastic. Neutrals stay neutral and the brightest channel is unchanged.
fn diffuse(base: Color32) -> Color32 {
    let rgb = [base.r(), base.g(), base.b()];
    let peak = rgb.into_iter().max().unwrap().max(1) as f32;
    // Stretch channels by the same factor about the peak. This keeps
    // hue ratios intact even for saturated orange and blue spools.
    let scatter = 0.92 * rgb.into_iter().min().unwrap() as f32 / peak;
    let [r, g, b] = rgb.map(|v| (v as f32 - scatter * (peak - v as f32)).round() as u8);
    Color32::from_rgb(r, g, b)
}

/// A light filament reflects some of the studio illumination onto its
/// shaded walls. A second encounter with the same pigment filters the
/// bounce, while the reflection from its outer surface stays neutral.
pub(super) struct Finish {
    pub stock: Color32,
    pub pigment: Color32,
    bounce: f32,
}

#[derive(Clone, Copy)]
pub(super) struct Light {
    diffuse: f32,
    reflection: f32,
    sky: f32,
}

impl Finish {
    pub fn new(stock: Color32) -> Self {
        let direct = diffuse(stock);
        let rgb = [direct.r(), direct.g(), direct.b()];
        let peak = rgb.into_iter().max().unwrap().max(1) as f32;
        let bounce = (peak / 255.).powi(4);
        let chroma = (peak - stock.r().min(stock.g()).min(stock.b()) as f32) / 255.;
        let tint = 0.57 * bounce * chroma.powi(4);
        let [r, g, b] = rgb.map(|v| {
            let channel = v as f32;
            let reflected = channel * channel / peak;
            (channel + tint * (reflected - channel)).round() as u8
        });
        Self {
            stock,
            pigment: Color32::from_rgb(r, g, b),
            bounce,
        }
    }

    pub fn shade(&self, light: Light, fill: f32) -> Vec2 {
        // Compress highlights into a broad white reflection before an
        // individual pigment channel clips and shifts the apparent hue.
        let direct = light.diffuse * fill;
        let bounced = 0.632 + 0.235 * direct.min(0.99);
        let shine = 49. * light.sky + 44. * (0.72 - direct).max(0.) + 27. * (direct - 1.).max(0.);
        vec2(
            direct + self.bounce * (bounced - direct),
            light.reflection * fill + self.bounce * shine,
        )
    }
}

/// A soft light falling across the bed breaks up otherwise uniform planes.
/// The bottom rim receives less sky light where it touches the plate.
pub(super) fn fill(bounds: Bounds, camera: Projection) -> impl Fn([f64; 3]) -> f32 {
    let (s, c) = camera.yaw;
    let [w, d, h] = bounds.size();
    let [cx, cy, _] = bounds.center();
    let inverse = 1. / w.max(d).max(0.001);
    let height = 1. / h.max(0.001);
    move |[x, y, z]| {
        let x = (x - cx) as f32 * inverse;
        let y = (y - cy) as f32 * inverse;
        let z = (z - bounds.low[2]) as f32 * height;
        let right = x * c - y * s;
        let back = x * s + y * c;
        0.94 + 0.10 * z + 0.13 * right + 0.20 * back - (0.19 - 1.7 * z).max(0.)
    }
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
            // Take the cross product before narrowing to display precision.
            // Very long, thin imported faces can otherwise collapse to zero.
            let edge = |i: usize| std::array::from_fn(|a| p[(i + 1) % 3][a] - p[i][a]);
            let edges = [edge(0), edge(1), edge(2)];
            let [u, _, w] = edges;
            let normal = unit([
                (u[2] * w[1] - u[1] * w[2]) as f32,
                (u[0] * w[2] - u[2] * w[0]) as f32,
                (u[1] * w[0] - u[0] * w[1]) as f32,
            ]);
            let edges = edges.map(|e: [f64; 3]| unit(e.map(|c| c as f32)));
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
                    if dot(normal, groups[index].0) >= 0.82 {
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
        for (n, (fallback, _)) in directions.iter_mut().zip(groups) {
            *n = if dot(*n, *n) > 0. { unit(*n) } else { fallback };
        }
        Self {
            corners,
            directions,
        }
    }

    /// Diffuse multiplier and white reflected light per smooth corner.
    /// Evaluate the lights per normal, then interpolate across each face.
    pub fn illuminate(&self, camera: Projection) -> Vec<Light> {
        let (s, c) = camera.yaw;
        let (sp, cp) = camera.pitch;
        self.directions
            .iter()
            .map(|&[x, y, up]| {
                let right = x * c - y * s;
                let front = -x * s - y * c;
                let toward_eye = front * cp + up * sp;
                let angle = right * 0.59 + front * 0.29 + up * 0.75;
                let key = 0.5 * (angle + (angle * angle + 0.09).sqrt());
                // Two broad studio lights and a narrow grazing highlight.
                let soft = (0.68 * right + 0.73 * front + 0.07 * up).max(0.).powi(7);
                let rim = (-0.92 * right + 0.38 * front + 0.07 * up).max(0.).powi(17);
                let grazing = (1. - toward_eye.abs()).max(0.).powi(5);
                let diffuse = 0.46
                    + 0.18 * up
                    + 0.47 * key
                    + 0.15 * toward_eye.abs()
                    + 0.13 * soft
                    + 0.07 * rim;
                let reflection = soft * 10. + rim * 23. + grazing * 19. + up.max(0.) * 4.;
                // The softbox catches a narrow edge of the bevel where
                // the smooth normal turns from horizontal to upright.
                let top = up.max(0.).powi(2);
                let bevel = (4. * top * (1. - top)).powi(4);
                Light {
                    diffuse,
                    reflection,
                    sky: top * top + bevel * 0.86,
                }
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

    #[test]
    fn thin_imported_triangle_keeps_its_direction_at_large_coordinates() {
        let mesh = Mesh {
            vertices: vec![
                [0., 0., 0.],
                [99_999_999., 99_999_998., 0.],
                [99_999_999., 99_999_999., 0.],
            ],
            triangles: vec![[0, 1, 2]],
        };
        mesh.validate().unwrap();
        let normals = Normals::new(&mesh);
        assert!(normals.directions.iter().all(|n| n[2] > 0.9999));
    }

    #[test]
    fn light_stock_reflects_onto_walls_and_keeps_a_white_highlight() {
        let stock = Color32::from_rgb(255, 136, 15);
        let finish = Finish::new(stock);
        let wall = Light {
            diffuse: 0.55,
            reflection: 3.,
            sky: 0.,
        };
        let shadow = finish.shade(wall, 1.);
        let top = finish.shade(
            Light {
                diffuse: 1.12,
                sky: 1.,
                ..wall
            },
            1.,
        );
        assert_eq!(finish.stock, stock);
        assert!(wall.diffuse < shadow.x && shadow.x < top.x && top.x <= 1.);
        assert!(top.y > shadow.y + 20.);
        let dark = Finish::new(Color32::from_gray(40)).shade(wall, 1.);
        assert!(dark.x - wall.diffuse < 0.01);
    }

    #[test]
    fn studio_light_preserves_neutral_stock_and_hue_order() {
        for gray in [0, 8, 79, 128, 255] {
            let base = Color32::from_gray(gray);
            assert_eq!(diffuse(base), base);
            assert_eq!(Finish::new(base).pigment, base);
        }
        for rgb in [[56, 139, 133], [246, 171, 40], [45, 88, 201], [15, 177, 88]] {
            let base = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
            let lit = diffuse(base);
            let mut order = [0, 1, 2];
            order.sort_by_key(|&i| rgb[i]);
            let [lo, mid, hi] = order;
            assert_eq!(lit[hi], rgb[hi]);
            let hue = |c: Color32| (c[mid] - c[lo]) as f32 / (c[hi] - c[lo]) as f32;
            assert!((hue(lit) - hue(base)).abs() < 0.01);
        }
    }
}
