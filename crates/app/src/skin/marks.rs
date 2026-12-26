//! Small strokes in the window chrome share a 24-point coordinate system.
//! Use the same paths on the rail, branch picker, and history tree.
use super::*;
use egui::{epaint::CubicBezierShape, Pos2, Shape};

pub(super) fn draw(ui: &Ui, center: Pos2, name: &str, size: f32, color: Color32) -> bool {
    let scale = size / 24.;
    let p = |x: f32, y: f32| center + vec2(x - 12., y - 12.) * scale;
    let paint = ui.painter();
    let weight = if name == "spool" { 1.5 } else { 1.65 };
    let stroke = Stroke::new((scale * weight).max(1.25), color);
    let curve = |points: [Pos2; 4]| {
        paint.add(CubicBezierShape::from_points_stroke(
            points,
            false,
            Color32::TRANSPARENT,
            stroke,
        ));
    };
    match name {
        "layerwork" => {
            // The three courses share the same outline, even at fractional DPI.
            paint.add(Shape::closed_line(
                vec![
                    p(1., 6.5),
                    p(12., 1.),
                    p(23., 6.5),
                    p(23., 17.5),
                    p(12., 23.),
                    p(1., 17.5),
                ],
                stroke,
            ));
            for y in [6.5, 12.] {
                paint.add(Shape::line(
                    vec![p(1., y), p(12., y + 5.5), p(23., y)],
                    stroke,
                ));
            }
            paint.circle_filled(p(18.5, 7.4), scale * 2.3, TOP);
            paint.circle_filled(p(18.5, 7.4), scale * 1.65, AMBER);
        }
        "git-branch" => {
            for pt in [p(6.5, 5.), p(6.5, 18.8), p(17.5, 8.)] {
                paint.circle_stroke(pt, 2.35 * scale, stroke);
            }
            paint.line_segment([p(6.5, 7.35), p(6.5, 16.45)], stroke);
            curve([p(6.5, 16.45), p(7.5, 12.), p(17.5, 15.5), p(17.5, 10.35)]);
        }
        "spool" => {
            paint.add(Shape::ellipse_stroke(
                p(12., 6.),
                vec2(9.3, 3.85) * scale,
                stroke,
            ));
            paint.add(Shape::ellipse_filled(
                p(12., 6.),
                vec2(3.6, 1.45) * scale,
                color,
            ));
            for x in [5.4, 18.6] {
                paint.line_segment([p(x, 8.93), p(x, 16.)], stroke);
            }
            curve([p(5.4, 12.6), p(8.2, 14.6), p(15.8, 14.6), p(18.6, 12.6)]);
            curve([p(5.4, 16.), p(8., 18.3), p(16., 18.3), p(18.6, 16.)]);
            curve([p(5.4, 14.9), p(0., 16.3), p(1.8, 21.5), p(12., 21.5)]);
            curve([p(18.6, 14.9), p(24., 16.3), p(22.2, 21.5), p(12., 21.5)]);
        }
        "orbit" => {
            curve([p(6., 9.), p(-4., 12.), p(3.2, 18.5), p(15., 16.8)]);
            curve([p(16., 8.5), p(24., 9.6), p(25., 15.3), p(15., 16.8)]);
            curve([p(7., 7.), p(9., -0.8), p(14., -0.8), p(16.8, 7.5)]);
            curve([p(7., 17.), p(9., 24.), p(14., 24.), p(16., 19.)]);
            paint.add(Shape::line(
                vec![p(4.5, 6.9), p(7.2, 9.), p(4.6, 11.)],
                stroke,
            ));
            paint.add(Shape::line(
                vec![p(14., 6.8), p(16.8, 8.1), p(18., 5.4)],
                stroke,
            ));
            paint.add(Shape::line(
                vec![p(5.6, 19.9), p(7., 17.), p(9.9, 18.8)],
                stroke,
            ));
        }
        _ => return false,
    }
    true
}
