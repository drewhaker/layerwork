//! Estimate local ridges and recesses from the visible depth map. Opposite
//! slopes cancel on a plane, so a triangle edge by itself cannot cast a shadow.
use super::{Color32, Raster, EMPTY};

impl Raster {
    pub(super) fn relief(&mut self, density: f32, scale: f32) {
        let (w, h) = (self.width, self.height);
        // Opposite subpixels use staggered radii. Resolving one pixel
        // samples six distances without six passes on every subpixel.
        let distances = [[0.55, 3., 7.5], [1.5, 5., 10.]].map(|row| {
            row.map(|r| {
                let step = (density * r).round().max(1.) as usize;
                (step, step as f32 / (density * scale))
            })
        });
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let sample = self.samples[i];
                if sample.owner == EMPTY {
                    continue;
                }
                let mut shade = 1.;
                let mut glint = 0.;
                for ((step, mm), weight) in
                    distances[(x ^ y) & 1].into_iter().zip([0.53, 0.31, 0.16])
                {
                    let slope = |x: usize, y: usize| {
                        if x >= w || y >= h {
                            return 0.;
                        }
                        let near = self.samples[y * w + x];
                        if near.owner == EMPTY {
                            return -1.;
                        }
                        let rise = near.depth - sample.depth;
                        rise / (mm + rise.abs())
                    };
                    let left = slope(x.wrapping_sub(step), y);
                    let right = slope(x + step, y);
                    let top = slope(x, y.wrapping_sub(step));
                    let bottom = slope(x, y + step);
                    let cross = left + right;
                    let vertical = top + bottom;
                    // Ignore small changes in slope from approximating a
                    // curved wall with short flat facets.
                    let recess = (cross.max(0.) + vertical.max(0.) - 0.04).max(0.);
                    shade -= weight * (0.5 * recess + 0.11 * (-bottom).max(0.));
                    let ridge = ((-cross).max(0.) + (-vertical).max(0.) - 0.04).max(0.);
                    let polish = (1. - step as f32 / (5. * density)).max(0.);
                    glint += weight * polish * ridge * (91. + 32. * (bottom - top));
                }
                let [r, g, b] = [sample.color.r(), sample.color.g(), sample.color.b()]
                    .map(|c| (c as f32 * shade.max(0.34) + glint) as u8);
                self.samples[i].color = Color32::from_rgb(r, g, b);
            }
        }
    }
}
