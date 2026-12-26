//! The build surface and annotations share the solid camera.
use super::{egui, pos2, vec2, Color32, Object, Pos2, Projection, Rect, Stroke, Vec2};
use crate::skin;
use egui::{Align2, Mesh, Painter, Shape};

use super::Plate;

/// Choose the smallest 1-2-5 interval at least as big as the requested span.
fn interval(minimum: f32) -> f32 {
    let decade = 10_f32.powf(minimum.log10().floor());
    [decade, 2. * decade, 5. * decade]
        .into_iter()
        .find(|&v| v >= minimum)
        .unwrap_or(10. * decade)
}

fn gradient(painter: &Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(mesh);
}

pub(super) fn draw(painter: &Painter, rect: Rect, view: Projection, plate: &Plate) {
    gradient(
        painter,
        rect,
        Color32::from_rgb(239, 244, 249),
        Color32::from_rgb(226, 234, 243),
    );
    let project = |x, y| rect.min + view.project([x, y, 0.]).0;
    let bed = plate.size_mm;
    let edges = |lo: [f64; 2], hi: [f64; 2]| {
        [
            project(lo[0], lo[1]),
            project(hi[0], lo[1]),
            project(hi[0], hi[1]),
            project(lo[0], hi[1]),
        ]
    };
    let corners = edges([0.; 2], [bed; 2]);
    let tilt = view.pitch.0.abs();
    let rim = Color32::from_rgb(95, 119, 130);
    if tilt < 0.01 {
        painter.add(Shape::closed_line(corners.to_vec(), Stroke::new(2., rim)));
        return;
    }
    // The plate is an opaque sheet with a visible lip. There is deliberately
    // no grid outside its bounds. Keep the shape in printer coordinates so
    // panning, zooming and switching printers all use the same scale.
    let thickness = (view.scale * 2.5).clamp(2., 6.) * view.pitch.1.abs();
    for (dy, color) in [
        (thickness + 5., Color32::from_black_alpha(10)),
        (thickness + 2., Color32::from_black_alpha(16)),
        (thickness, Color32::from_rgb(123, 143, 153)),
        (0., Color32::from_rgb(248, 251, 252)),
    ] {
        painter.add(Shape::convex_polygon(
            corners.map(|p| p + vec2(0., dy)).to_vec(),
            color,
            Stroke::NONE,
        ));
    }
    let spacing = f64::from(interval((11. / view.scale).max(bed as f32 / 400.)));
    for n in 1..(bed / spacing).ceil() as i32 {
        let mm = f64::from(n) * spacing;
        let ink = if n % 5 == 0 {
            Color32::from_rgb(175, 194, 203)
        } else {
            Color32::from_rgb(213, 225, 232)
        };
        let line = Stroke::new(0.95, ink.gamma_multiply((tilt * 5.).min(1.)));
        painter.line_segment([project(0., mm), project(bed, mm)], line);
        painter.line_segment([project(mm, 0.), project(mm, bed)], line);
    }

    let warning = Color32::from_rgb(197, 118, 27);
    let margin = plate.clearance.brim_mm;
    if margin > 0. && margin * 2. < bed {
        painter.add(Shape::closed_line(
            edges([margin; 2], [bed - margin; 2]).to_vec(),
            Stroke::new(1., warning),
        ));
    }
    for &(lo, hi) in &plate.clearance.reserved {
        let lo = lo.map(|v| v.max(0.));
        let hi = hi.map(|v| v.min(bed));
        if lo[0] < hi[0] && lo[1] < hi[1] {
            let area = edges(lo, hi);
            painter.add(Shape::convex_polygon(
                area.to_vec(),
                Color32::from_rgba_unmultiplied(240, 164, 55, 70),
                Stroke::new(1.3, warning),
            ));
            for i in 0..2 {
                painter.line_segment([area[i], area[i + 2]], Stroke::new(1., warning));
            }
        }
    }
    painter.add(Shape::closed_line(corners.to_vec(), Stroke::new(1.65, rim)));
    // Mark the actual (0,0) corner with short X/Y guides.
    let origin = corners[0];
    if rect.shrink(20.).contains(origin) && tilt > 0.25 {
        for (point, label, color) in [
            (corners[1], "X", Color32::from_rgb(181, 66, 56)),
            (corners[3], "Y", skin::ACTION),
        ] {
            let edge = point - origin;
            if edge.length() < 70. {
                continue;
            }
            let axis = edge.normalized();
            let tip = origin + axis * 32.;
            painter.line_segment([origin, tip], Stroke::new(3., color));
            let mut normal = axis.rot90();
            if normal.dot(corners[2] - origin) > 0. {
                normal = -normal;
            }
            painter.text(
                tip + normal * 12.,
                Align2::CENTER_CENTER,
                label,
                skin::bold(15.),
                color,
            );
        }
        painter.circle_filled(origin, 3., skin::INK);
    }
}

/// Leave room for the front edge and its XY guides.
pub(super) fn baseline(size: Vec2, ortho: bool) -> f32 {
    if size.x < 320. || size.y < 300. {
        return size.y;
    }
    if ortho {
        return size.y * 0.88;
    }
    size.y * (0.85 + 0.055 * ((600. - size.y) / 260.).clamp(0., 1.))
}

/// Pick a point on the upper platform rather than the void in its slot.
/// Rotation about Z is implicit in the already placed mesh.
pub(super) fn anchor(
    view: Projection,
    object: &Object,
    mm: f64,
    visible: impl Fn(Vec2) -> bool,
) -> Option<Vec2> {
    let [low, high] = object.bounds;
    let target = view
        .project([(low[0] + high[0]) * 0.5, (low[1] + high[1]) * 0.5, high[2]])
        .0
        + vec2(
            mm as f32 * view.scale * 0.25,
            -(mm as f32 * view.scale * 0.08).min(5.),
        );
    object
        .mesh
        .triangles
        .iter()
        .filter_map(|tri| {
            let vertices = tri.map(|i| object.mesh.vertices[i as usize]);
            // A cap fan's averaged centre may differ from its rim by a
            // few ulps even for an exactly upright parametric part.
            if vertices
                .iter()
                .any(|p| (p[2] - high[2]).abs() > layerwork_domain::FIT_EPSILON)
            {
                return None;
            }
            let center =
                std::array::from_fn(|i| (vertices[0][i] + vertices[1][i] + vertices[2][i]) / 3.);
            Some(view.project(center).0)
        })
        .filter(|&p| visible(p))
        .min_by(|a, b| {
            (*a - target)
                .length_sq()
                .total_cmp(&(*b - target).length_sq())
        })
}

fn callout_top(rect: Rect, x: f32, anchor_y: f32, scale: f32) -> f32 {
    // The toolbar keeps its logical button height even when the diameter
    // label gets smaller. Its second row occupies only the left corner.
    let clearance = if x < rect.left() + 180. && rect.height() >= 265. {
        118.
    } else {
        86.
    };
    (anchor_y - 115. * scale).max(rect.top() + clearance)
}

pub(super) fn diameter(
    painter: &Painter,
    rect: Rect,
    anchor: Pos2,
    mm: f64,
    raster: &super::raster::Cache,
) {
    if rect.width() < 250. || rect.height() < 235. {
        return;
    }
    if !rect.shrink(9.).contains(anchor) {
        return;
    }
    let scale = (rect.height() / 720.)
        .min(rect.width() / 800.)
        .clamp(0.72, 1.);
    let value = format!("{mm:.4}");
    let value = value.trim_end_matches('0');
    let text = format!(
        "Ø {value}{} mm",
        if value.ends_with('.') { "0" } else { "" }
    );
    let label = painter.layout_no_wrap(text, skin::bold(21.5 * scale), skin::INK);
    let size = label.size() + vec2(24., 10.) * scale;
    let bounds = rect.shrink(12. * scale);
    let cube = super::cube::Cube::new(rect).rect;
    if size.x > bounds.width() {
        return;
    }
    // Prefer the upper right. A rotated row can put the next pin directly
    // behind the label, in which case try the other side before hiding it.
    let positions = [
        4. * scale,
        -size.x - 4. * scale,
        35. * scale,
        -size.x - 35. * scale,
    ];
    let Some(callout) = positions
        .into_iter()
        .map(|dx| {
            let x = (anchor.x + dx).clamp(bounds.left(), bounds.right() - size.x);
            let y = callout_top(rect, x, anchor.y, scale);
            Rect::from_min_size(pos2(x, y), size)
        })
        .find(|area| {
            area.bottom() + 9. * scale <= anchor.y
                && !area.intersects(cube)
                && !(0..=4).any(|j| {
                    (0..=10).any(|i| {
                        let local =
                            area.min - rect.min + size * vec2(i as f32 / 10., j as f32 / 4.);
                        raster.owner_at(local).is_some()
                    })
                })
        })
    else {
        return;
    };
    let foot = pos2(
        anchor
            .x
            .clamp(callout.left() + 14. * scale, callout.right() - 14. * scale),
        callout.bottom(),
    );
    let stroke = Stroke::new(3. * scale, skin::AMBER);
    painter.line_segment([anchor, foot], stroke);
    painter.circle_filled(anchor, 6. * scale, skin::AMBER);
    painter.rect(
        callout,
        8. * scale,
        Color32::from_white_alpha(249),
        stroke,
        egui::StrokeKind::Middle,
    );
    painter.galley(callout.center() - label.size() * 0.5, label, skin::INK);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_clear_the_toolbar_shadow_even_when_the_text_shrinks() {
        let rect = Rect::from_min_size(pos2(456., 132.), vec2(706., 666.));
        for scale in [0.72, 0.88, 1.] {
            let top = callout_top(rect, 859., 300., scale);
            assert!(top - 1.5 * scale >= rect.top() + 70. + 10.);
            let compact = callout_top(rect, rect.left() + 55., 289., scale);
            assert!(compact - 1.5 * scale >= rect.top() + 102. + 10.);
        }
        assert_eq!(callout_top(rect, 840., 480., 1.), 365.);
    }
}
