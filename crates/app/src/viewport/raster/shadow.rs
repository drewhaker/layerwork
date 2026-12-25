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
            for tri in &o.mesh.triangles {
                map.triangle(tri.map(|i| projected[i as usize]), 0, Color32::BLACK);
            }
        }
        let mut contact = Vec::with_capacity(w * h);
        let mut diffuse = Vec::with_capacity(w * h);
        for v in &map.samples {
            if v.owner == EMPTY {
                contact.push(0.);
                diffuse.push(0.);
            } else {
                contact.push(168. / (1. - v.depth));
                diffuse.push(106. / (1. - v.depth / 85.));
            }
        }
        let radius = radius(view) * factor.min_elem();
        let mut temp = vec![0.; w * h];
        blur(
            &mut contact,
            &mut temp,
            w,
            h,
            (radius * 0.2).round() as usize,
        );
        blur(&mut diffuse, &mut temp, w, h, radius.round() as usize);
        let opacity = (view.pitch.0 * 6.).min(1.);
        for (a, b) in contact.iter_mut().zip(diffuse) {
            *a = (*a + b) * opacity;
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
                let along = |i: usize| contact[i] + (contact[i + 1] - contact[i]) * t;
                let mut alpha = along(i) * (1. - blend) + along(i + w) * blend;
                if self.selected.is_none() {
                    let distance = x.min(width - 1 - x).min(y).min(height - 1 - y);
                    alpha *= (distance as f32 / edge).min(1.);
                }
                if alpha >= 1. {
                    let shade = Color32::from_rgb(6, 33, 42).gamma_multiply_u8(alpha as u8);
                    *pixel = shade.blend(*pixel);
                }
            }
        }
    }
}

// Two separable box passes give a smooth falloff at constant cost per pixel.
// Transpose as we go so both directions read contiguous rows.
fn blur(image: &mut [f32], scratch: &mut [f32], w: usize, h: usize, radius: usize) {
    let pass = |src: &[f32], dst: &mut [f32], width, height| {
        for (y, row) in src.chunks_exact(width).enumerate() {
            let mut sum: f32 = row.iter().take(radius).sum();
            for x in 0..width {
                if x + radius < width {
                    sum += row[x + radius];
                }
                if x > radius {
                    sum -= row[x - radius - 1];
                }
                dst[x * height + y] = sum / (2 * radius + 1) as f32;
            }
        }
    };
    for _ in 0..2 {
        pass(image, scratch, w, h);
        pass(scratch, image, h, w);
    }
}
