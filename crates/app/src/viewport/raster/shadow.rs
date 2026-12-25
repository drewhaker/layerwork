//! Project the actual printed geometry along a slanted light onto Z=0.
//! A small soft contact shadow and a wider penumbra share a half-resolution
//! height field. Shadows never enter the mesh depth buffer or hit testing.
use super::{vec2, Color32, ColorImage, Frame, Object, Projection, Raster, Vertex, EMPTY};
use eframe::egui::Vec2;

pub(super) fn floor(view: Projection, [x, y, z]: [f64; 3]) -> Vec2 {
    let (s, c) = view.yaw;
    // Shift away from the key light in camera-relative XY.
    let dx = f64::from(0.43 * c - 0.22 * s) * z;
    let dy = f64::from(-0.43 * s - 0.22 * c) * z;
    view.project([x + dx, y + dy, 0.]).0
}

pub(super) fn radius(view: Projection) -> f32 {
    (view.scale * 1.6).clamp(4., 16.)
}

impl Frame {
    pub(super) fn shadow(&self, objects: &[Object], image: &mut ColorImage) {
        let view = self.projection;
        if view.pitch.0 <= 0.01 {
            return;
        }
        let mut map = Raster::default();
        map.reset(self.size.map(|n| n.div_ceil(4)));
        let (w, h) = (map.width, map.height);
        let factor = vec2(w as f32, h as f32) / self.extent;
        let mut projected = Vec::new();
        for o in objects.iter().filter(|o| o.visible && !o.wire) {
            projected.clear();
            projected.extend(o.mesh.vertices.iter().map(|&[x, y, z]| {
                let p = floor(view, [x, y, z]) * factor;
                Vertex {
                    x: p.x,
                    y: p.y,
                    z: -z.abs() as f32 * view.scale,
                    light: vec2(1., 0.),
                }
            }));
            for (face, tri) in o.mesh.triangles.iter().enumerate() {
                map.triangle(tri.map(|i| projected[i as usize]), 0, o.color(face));
            }
        }
        // Keep a neutral contact and tint the wider penumbra with the
        // closest filament. Blur premultiplied channels so the reflected
        // color stays local even on a plate with different materials.
        let mut contact = Vec::with_capacity(w * h);
        let mut diffuse = Vec::with_capacity(w * h);
        for v in &map.samples {
            if v.owner == EMPTY {
                contact.push([0.]);
                diffuse.push([0.; 4]);
            } else {
                contact.push([168. / (1. - v.depth)]);
                let alpha = 117. / (1. - v.depth / 85.);
                let light = |channel: u8| (0.045 + channel as f32 * 0.0016) * alpha;
                diffuse.push([
                    light(v.color.r()),
                    light(v.color.g()),
                    light(v.color.b()),
                    alpha,
                ]);
            }
        }
        let radius = radius(view) * factor.min_elem();
        blur(&mut contact, w, h, (radius * 0.2).round() as usize);
        blur(&mut diffuse, w, h, radius.round() as usize);
        let opacity = (view.pitch.0 * 6.).min(1.);
        for (shade, [near]) in diffuse.iter_mut().zip(contact) {
            shade[3] += near;
        }
        let source = |i: usize, samples: usize, pixels: usize| {
            let p = ((i as f32 + 0.5) * samples as f32 / pixels as f32 - 0.5)
                .clamp(0., (samples - 1) as f32);
            let n = (p as usize).min(samples - 2);
            (n, p - n as f32)
        };
        let [width, height] = self.size;
        let edge = (width.min(height) as f32 * 0.075).max(1.);
        for (y, row) in image.pixels.chunks_exact_mut(self.size[0]).enumerate() {
            let (v, blend) = source(y, h, height);
            let top = v * w;
            for (x, pixel) in row.iter_mut().enumerate() {
                if pixel.a() == 255 {
                    continue;
                }
                let (u, t) = source(x, w, width);
                let i = top + u;
                let along =
                    |i: usize, k: usize| diffuse[i][k] + (diffuse[i + 1][k] - diffuse[i][k]) * t;
                let fade = if self.selected.is_none() {
                    let distance = x.min(width - 1 - x).min(y).min(height - 1 - y);
                    (distance as f32 / edge).min(1.)
                } else {
                    1.
                };
                let channel = |k| {
                    let a = along(i, k);
                    ((a + (along(i + w, k) - a) * blend) * fade * opacity) as u8
                };
                let alpha = channel(3);
                if alpha > 0 {
                    let shade =
                        Color32::from_rgba_premultiplied(channel(0), channel(1), channel(2), alpha);
                    *pixel = shade.blend(*pixel);
                }
            }
        }
    }
}

// Two separable box passes give a smooth falloff at constant cost per pixel.
// Transpose as we go so both directions read contiguous rows.
fn blur<const N: usize>(image: &mut [[f32; N]], w: usize, h: usize, radius: usize) {
    let mut scratch = vec![[0.; N]; w * h];
    let scale = 1. / (2 * radius + 1) as f32;
    let pass = |src: &[[f32; N]], dst: &mut [[f32; N]], width, height| {
        for (y, row) in src.chunks_exact(width).enumerate() {
            let mut sum = [0.; N];
            for pixel in row.iter().take(radius) {
                for i in 0..N {
                    sum[i] += pixel[i];
                }
            }
            for x in 0..width {
                if x + radius < width {
                    for i in 0..N {
                        sum[i] += row[x + radius][i];
                    }
                }
                if x > radius {
                    for i in 0..N {
                        sum[i] -= row[x - radius - 1][i];
                    }
                }
                dst[x * height + y] = sum.map(|v| v * scale);
            }
        }
    };
    for _ in 0..2 {
        pass(image, &mut scratch, w, h);
        pass(&scratch, image, h, w);
    }
}
