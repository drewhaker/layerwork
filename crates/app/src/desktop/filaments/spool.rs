//! The wound cylinder receives the inventory color. The flanges, cast
//! shadow and reflections stay neutral on a second transparent layer.
//! One texture pair per viewing angle serves every color and display scale.
use eframe::egui::{self, Color32, ColorImage, Pos2, Rect, TextureHandle, TextureOptions, Ui};

#[derive(Clone)]
struct Plates {
    thread: TextureHandle,
    finish: TextureHandle,
}

/// Paint the reel within `body`. Its soft contact shadow extends just outside
/// the bounds. A wide rectangle reveals the hub, as in the material inspector.
pub(in crate::desktop) fn paint(ui: &Ui, body: Rect, color: Color32) {
    if !body.is_positive() || !ui.is_rect_visible(body) {
        return;
    }
    let front = body.aspect_ratio() >= 0.805;
    let id = egui::Id::new(("filament-spool", front));
    let plates = ui
        .ctx()
        .data(|d| d.get_temp::<Plates>(id))
        .unwrap_or_else(|| {
            let (thread, finish) = raster(front);
            let opts = TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
            let result = Plates {
                thread: ui.ctx().load_texture("winding", thread, opts),
                finish: ui.ctx().load_texture("flanges", finish, opts),
            };
            ui.ctx().data_mut(|d| d.insert_temp(id, result.clone()));
            result
        });
    let pos = body.expand2(body.size() * 0.125);
    let uv = Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.));
    // Leave headroom for reflected light on dark colors.
    let light = 1. + 0.55 * (1. - f32::from(color.r().max(color.g()).max(color.b())) / 255.);
    let peak = color.r().max(color.g()).max(color.b());
    let tint = |c: u8| ((f32::from(c) - f32::from(peak - c) * 0.16) * light).round() as u8;
    let tint = Color32::from_rgb(tint(color.r()), tint(color.g()), tint(color.b()));
    ui.painter().image(plates.thread.id(), pos, uv, tint);
    ui.painter()
        .image(plates.finish.id(), pos, uv, Color32::WHITE);
}

fn bell(v: f32) -> f32 {
    (-v * v).exp()
}

fn hub(mut x: f32, mut y: f32, grain: f32) -> u8 {
    let radius = (x * x + y * y).sqrt();
    let edge = bell((radius - 0.988) / 0.009);
    let mut luminance = 57. - 13. * y + 4. * x + grain + edge * (15. - 17. * x - 20. * y)
        - 21. * bell((radius - 1.) / 0.006);
    // Four small filament anchors surround the bore. Their lower lips catch
    // a glancing reflection from the surface underneath the spool.
    let mut aperture = 0.329;
    if radius > 0.4 {
        let (cx, cy) = match (x > 0., y > 0.) {
            (true, true) => (0.19, 0.40),
            (true, false) => (0.44, -0.19),
            (false, true) => (-0.44, 0.19),
            (false, false) => (-0.19, -0.40),
        };
        x -= cx;
        y -= cy;
        aperture = 0.038;
    }
    let d = (x * x + y * y).sqrt();
    if d < aperture {
        luminance = 7.
            + 0.4 * grain
            + 16. * (1. + y / aperture).powi(2) * 0.28
            + 24. * bell((d - aperture) / 0.018);
    } else if d < aperture + 0.03 {
        luminance += (7. + 20. * (y + x) / d) * bell((d - aperture - 0.006) / 0.012);
    }
    luminance as u8
}

fn raster(front: bool) -> (ColorImage, ColorImage) {
    // Unit radius in the image plane, with an oblique view of the flanges.
    let (height, aspect, oblique, turns) = if front {
        (720, 0.90_f32, 0.457, 18.)
    } else {
        (400, 0.69_f32, 0.254, 14.)
    };
    let width = (height as f32 * aspect) as usize;
    let mut thread = ColorImage::new([width, height], Color32::TRANSPARENT);
    let mut finish = thread.clone();
    let side = aspect - oblique;
    let rim = 0.068;
    let mut seed = 17199u32;
    for j in 0..height {
        let y = ((j as f32 + 0.5) / height as f32 - 0.5) * 2.5;
        let disk = oblique * (1. - y * y).max(0.).sqrt();
        let exposed = (0.94 * 0.94 - y * y).max(0.).sqrt();
        let start = -side + rim - oblique * exposed;
        let end = side - rim - disk;
        let light = bell((y + 0.36) / 0.26);
        let reflection = bell((y + 0.36) / 0.12);
        let diffuse = 0.51 + 0.46 * exposed - 0.24 * y + 0.07 * light;
        let lip = 39. - 13. * y + 31. * bell((y + 0.58) / 0.34);
        for i in 0..width {
            let x = ((i as f32 + 0.5) / width as f32 - 0.5) * 2.5 * aspect;
            let k = j * width + i;
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let grain = ((seed >> 24) as f32 / 255. - 0.5) * 21.;
            // Overlap the flanges slightly to prevent filtering a pale seam
            // between the two layers at fractional scale.
            if exposed > 0. && x >= start - 0.04 && x <= end + 0.04 {
                thread.pixels[k] = Color32::from_gray(86);
            }
            if y.abs() <= 1. && x >= side - disk && x <= side + disk {
                finish.pixels[k] = Color32::from_gray(hub((x - side) / oblique, y, grain));
            } else if y.abs() <= 1. && x >= end && x < side - disk {
                let u = (x - end) / rim;
                let value = lip + grain + 40. * bell((u - 0.16) / 0.10) - 25. * u;
                finish.pixels[k] = Color32::from_gray(value as u8);
            } else if exposed > 0. && x >= start && x < end {
                // One circular strand per turn, with soft occlusion between
                // strands, a small helical pitch, and a narrow specular streak.
                let u = (x - start) / (2. * (side - rim));
                let phase = (turns * u + 0.16 * y).rem_euclid(1.) * 2. - 1.;
                let normal = (1. - phase * phase).sqrt();
                let occlusion = 1. - 0.36 * bell(u / 0.043) - 0.48 * bell((1. - u) / 0.084);
                let shade = diffuse * (0.34 + 0.62 * normal - 0.11 * phase) * occlusion;
                let sheen = (0.008
                    + 0.08 * light
                    + 0.13 * reflection
                    + (0.065 + 0.41 * light) * bell((phase + 0.39) / 0.25)
                    + 0.04 * bell((y + 0.84) / 0.10))
                    * occlusion;
                thread.pixels[k] = Color32::from_gray((255. * shade + 0.27 * grain) as u8);
                let spec = (255. * sheen) as u8;
                finish.pixels[k] = Color32::from_rgba_premultiplied(spec, spec, spec, spec);
            } else if y.abs() <= 1. && x >= -side - disk && x <= -side + disk + rim {
                let u = ((x + side + disk) / rim).min(1.);
                let value = lip - 22. * u + 23. * bell((u - 0.18) / 0.14) + grain;
                finish.pixels[k] = Color32::from_gray(value as u8);
            } else if y > 0.63 {
                let wide = bell((x - 0.08) / (aspect * 0.8)) * bell((y - 0.97 + 0.045 * x) / 0.127);
                let contact = bell(x / (0.51 * aspect)) * bell((y - 0.99) / 0.044);
                let fade = ((1.25 - x.abs() / aspect) * 5.).clamp(0., 1.);
                finish.pixels[k] =
                    Color32::from_black_alpha(((77. * wide + 151. * contact) * fade) as u8);
            }
        }
    }
    (thread, finish)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_winding_is_tinted_in_both_views() {
        for front in [false, true] {
            let (base, finish) = raster(front);
            let [width, height] = base.size;
            let line = &base.pixels[width * (height / 2)..][..width];
            let tinted = line.iter().filter(|p| p.a() > 0).count();
            assert!((width / 4..width / 2).contains(&tinted));
            let grooves = line
                .windows(3)
                .filter(|p| p[1].r() > p[0].r() && p[1].r() >= p[2].r())
                .count();
            assert!(grooves >= 12);
            assert_eq!(finish[(3 * width / 4, height / 2)].a(), 255);
            assert!(finish[(width / 2, height * 9 / 10)].a() > 0);
            assert_eq!(finish[(0, 0)], Color32::TRANSPARENT);
        }
    }
}
