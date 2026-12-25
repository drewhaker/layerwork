//! Decorative FDM finish on close-ups. This is a shading pass only.
//! Print settings, picked depth and the exported geometry are independent.
use super::{Color32, ColorImage, Frame, Raster, EMPTY};

const PITCH_MM: f32 = 0.24;

// A smooth periodic profile with a zero mean. Derivatives fade the texture
// to zero on top faces and where a pixel would span most of a layer.
fn line(phase: f32, cycles_per_pixel: f32) -> f32 {
    let weight = (cycles_per_pixel * 40.).min(1.) * (2.6 * (0.74 - cycles_per_pixel)).clamp(0., 1.);
    let p = 4. * (phase - phase.floor() - 0.5).abs() - 1.;
    weight * p * (3. - p * p) * 0.5
}

// A small, repeatable variation in surface finish. Anchor the grain to
// the object so that moving the camera never regenerates the pattern.
fn grain(x: f32, y: f32, z: f32) -> f32 {
    let [u, v, w] = [x, y, z].map(|p| (p * 12.).floor() as i32 as u32);
    let n = u.wrapping_mul(73_856_093) ^ v.wrapping_mul(19_349_663) ^ w.wrapping_mul(83_492_791);
    let mixed = (n ^ (n >> 16)).wrapping_mul(0x45d9f3b);
    (mixed >> 24) as f32 * (2. / 255.) - 1.
}

impl Frame {
    pub(super) fn layers(&self, raster: &Raster, image: &mut ColorImage) {
        let view = self.projection;
        let samples = self.sample_scale();
        let pixels_per_mm = view.scale * samples.y * 0.5;
        if pixels_per_mm * PITCH_MM < 1.3 {
            return;
        }
        let (sp, cp) = view.pitch;
        let (sin_yaw, cos_yaw) = view.yaw;
        let [cx, cy, cz] = view.center.map(|v| v as f32);
        let grain_gain =
            2.6 * (12. / pixels_per_mm).min(1.) * (pixels_per_mm * PITCH_MM - 1.3).min(1.);
        let x_pixel = 2. / (view.scale * samples.x);
        let center_x = view.offset.x / view.scale;
        let start = view.center[2].rem_euclid(PITCH_MM as f64) as f32;
        let pixel = 1. / pixels_per_mm;
        let center_y = view.offset.y / view.scale;
        for (y, row) in image.pixels.chunks_exact_mut(self.size[0]).enumerate() {
            let upper = 2 * y * raster.width;
            let sy = center_y - (y as f32 + 0.5) * pixel;
            for (x, color) in row.iter_mut().enumerate() {
                let i = upper + 2 * x;
                let a = raster.samples[i];
                if a.owner == EMPTY {
                    continue;
                }
                let b = raster.samples[i + 1];
                let c = raster.samples[i + raster.width];
                let d = raster.samples[i + raster.width + 1];
                if [b.owner, c.owner, d.owner] != [a.owner; 3] {
                    continue;
                }
                // Invert the perspective divide and pitch rotation. Every
                // visible surface at the same world Z gets the same phase.
                let depth = (a.depth + b.depth + c.depth + d.depth) * 0.25;
                let w = 1. / (1. + view.perspective * depth);
                let z = (sy * cp + depth * sp) * w;
                let phase = (start + z) / PITCH_MM;
                // Adjacent samples are half a pixel apart. The difference of
                // two column or row sums is a full-pixel derivative.
                let slope = sp - z * view.perspective;
                let dx = (b.depth - a.depth + d.depth - c.depth) * slope;
                let dy = (c.depth - a.depth + d.depth - b.depth) * slope - cp * pixel;
                let cycles = (dx * dx + dy * dy).sqrt() * w / PITCH_MM;
                if !(0.0001..1.).contains(&cycles) {
                    continue;
                }
                let lateral = ((x as f32 + 0.5) * x_pixel - center_x) * w;
                let back = (sy * sp - depth * cp) * w;
                let grain = grain(
                    cx + lateral * cos_yaw + back * sin_yaw,
                    cy - lateral * sin_yaw + back * cos_yaw,
                    cz + z,
                );
                let light = 4. * line(phase, cycles) + grain * grain_gain;
                let [r, g, b] =
                    [color.r(), color.g(), color.b()].map(|c| (c as f32 + light).round() as u8);
                *color = Color32::from_rgb(r, g, b);
            }
        }
    }
}
