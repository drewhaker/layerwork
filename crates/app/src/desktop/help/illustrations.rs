//! A schematic build plate shows the same block through the tutorial.
use super::super::filaments::spool;
use crate::skin::{self, paint_icon, ACTION, AMBER, INK, INSET, PAPER, SELECTED};
use eframe::egui::{vec2, Align2, Color32, Pos2, Rect, Sense, Shape, Stroke, Ui};

const TEAL: Color32 = Color32::from_rgb(25, 152, 146);

pub(super) fn draw(ui: &mut Ui, icon: &str, height: f32) {
    let (bounds, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    if !ui.is_rect_visible(bounds) {
        return;
    }
    let paint = ui.painter();
    paint.rect_filled(bounds, 12, INSET);
    let s = (bounds.width() / 400.).min(height / 140.);
    let center = bounds.center();
    let left = center - vec2(108. * s, 0.);
    let right = center + vec2(108. * s, 0.);
    paint_icon(ui, center, "arrow-right", 33. * s, ACTION);
    let symbol = |point, name| {
        paint.circle_filled(point, 48. * s, SELECTED);
        paint_icon(ui, point, name, 49. * s, INK);
    };
    let plate = |point: Pos2, block: Option<Color32>, offset: f32| {
        let origin = point + vec2(0., 10.) * s;
        // Isometric grid, with x and y measured in grid squares.
        let p = |x: f32, y: f32, z: f32| origin + vec2((x - y) * 10., (x + y - 8.) * 5.5 - z) * s;
        let face = |points: [Pos2; 4], color| {
            paint.add(Shape::convex_polygon(points.into(), color, Stroke::NONE));
        };
        let slab = |x: f32, y: f32, w: f32, d: f32, z: f32, h: f32, color: Color32| {
            let corners = |z| {
                [
                    p(x, y, z),
                    p(x + w, y, z),
                    p(x + w, y + d, z),
                    p(x, y + d, z),
                ]
            };
            let [_, b, c, d] = corners(z);
            let top = corners(z + h);
            let shade = |amount: f32| {
                let [r, g, b, _] = color.gamma_multiply(amount).to_array();
                Color32::from_rgb(r, g, b)
            };
            face([top[1], b, c, top[2]], shade(0.66));
            face([top[2], c, d, top[3]], shade(0.87));
            face(top, color);
        };
        slab(0., 0., 8., 8., -5., 5., INK);
        for i in 0..=8 {
            let a = i as f32;
            let line = Stroke::new(s, Color32::from_white_alpha(72));
            paint.line_segment([p(a, 0., 0.), p(a, 8., 0.)], line);
            paint.line_segment([p(0., a, 0.), p(8., a, 0.)], line);
        }
        if let Some(color) = block {
            slab(2. + offset, 2.5 - offset, 4., 3., 0., 29., color);
        }
    };
    match icon {
        "move" => {
            plate(left, Some(TEAL), -1.5);
            plate(right, Some(TEAL), 0.);
        }
        "spool" => {
            spool::paint(ui, Rect::from_center_size(left, vec2(89., 111.) * s), AMBER);
            plate(right, Some(AMBER), 0.);
        }
        "layout-grid" => {
            plate(left, Some(TEAL), 0.);
            plate(right, None, 0.);
            paint_icon(ui, right, "plus", 30. * s, PAPER);
        }
        "git-branch" => {
            plate(left, Some(TEAL), 0.);
            symbol(right, "bookmark-check");
        }
        "file-output" => {
            plate(left, Some(TEAL), 0.);
            symbol(right, "file");
            paint.text(
                right + vec2(0., 5. * s),
                Align2::CENTER_CENTER,
                "3MF",
                skin::bold(15. * s),
                INK,
            );
        }
        _ => {
            symbol(left, icon);
            let block = matches!(icon, "box" | "sparkles").then_some(TEAL);
            plate(right, block, 0.);
        }
    }
}
