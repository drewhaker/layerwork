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
    let sky = Color32::from_rgb(252, 242, 233);
    gradient(painter, rect, sky, Color32::from_rgb(247, 233, 220));
    let project = |x, y| rect.min + view.project([x, y, 0.]).0;
    let bed @ [width, depth] = plate.printer.bed_mm();
    let edges = |lo: [f64; 2], hi: [f64; 2]| {
        [
            project(lo[0], lo[1]),
            project(hi[0], lo[1]),
            project(hi[0], hi[1]),
            project(lo[0], hi[1]),
        ]
    };
    let corners = edges([0.; 2], bed);
    let tilt = view.pitch.0.abs();
    let rim = Color32::from_rgb(159, 117, 99);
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
        (thickness, Color32::from_rgb(195, 156, 132)),
        (0., skin::PAPER),
    ] {
        painter.add(Shape::convex_polygon(
            corners.map(|p| p + vec2(0., dy)).to_vec(),
            color,
            Stroke::NONE,
        ));
    }
    let longest = width.max(depth);
    let spacing = f64::from(interval((36. / view.scale).max(longest as f32 / 400.)));
    for n in 1..(longest / spacing).ceil() as i32 {
        let mm = f64::from(n) * spacing;
        let ink = if n % 5 == 0 {
            Color32::from_rgb(218, 189, 173)
        } else {
            Color32::from_rgb(235, 216, 201)
        };
        let line = Stroke::new(0.95, ink.gamma_multiply((tilt * 5.).min(1.)));
        if mm < depth {
            painter.line_segment([project(0., mm), project(width, mm)], line);
        }
        if mm < width {
            painter.line_segment([project(mm, 0.), project(mm, depth)], line);
        }
    }

    // Soften distant grid lines behind the tools when a close view extends
    // off the top of the canvas. Never obscure the rim or safety markings.
    if view.perspective > 0. && corners.iter().any(|p| p.y < rect.top()) {
        let start = rect.top() + rect.height() * 0.13;
        let end = rect.top() + rect.height() * 0.49;
        painter.rect_filled(rect.with_max_y(start), 0., sky);
        gradient(
            painter,
            rect.with_min_y(start).with_max_y(end),
            sky,
            Color32::TRANSPARENT,
        );
    }
    let warning = Color32::from_rgb(197, 118, 27);
    let margin = plate.clearance.brim_mm;
    if margin > 0. && margin * 2. < width.min(depth) {
        painter.add(Shape::closed_line(
            edges([margin; 2], [width - margin, depth - margin]).to_vec(),
            Stroke::new(1., warning),
        ));
    }
    for (lo, hi) in plate.reserved_areas() {
        let lo = lo.map(|v| v.max(0.));
        let hi = [hi[0].min(width), hi[1].min(depth)];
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
    // This is the actual (0,0) print origin, distinct from the scale bars.
    if rect.shrink(5.).contains(corners[0]) {
        painter.circle_filled(corners[0], 3., skin::INK);
    }
}

/// Show millimetre scales for the plane in focus. These measure apparent
/// lengths, independent of panning. The outline and placement tool show
/// actual coordinates on the printer bed.
pub(super) fn rulers(painter: &Painter, rect: Rect, view: Projection, limits: [f64; 3]) {
    let size = rect.size();
    if size.x < 385. || size.y < 340. {
        return;
    }
    let scale = (size.y / 720.).min(size.x / 790.).clamp(0.72, 1.);
    let axis = Stroke::new(1., skin::MUTED);
    let at = |x, y| rect.min + vec2(x, y) * size;
    let ortho = view.perspective == 0.;
    let compact = (size.x / size.y - 1.3).clamp(0., 1.);
    let inset = (48. * scale / size.x).max(0.064);
    let origin = rect.min
        + vec2(
            if ortho { inset } else { 0.18 - 0.055 * compact } * size.x,
            baseline(size, ortho),
        );
    let corner = if ortho { origin } else { at(inset, 0.605) };
    let x_end = pos2(rect.right() - 69. * scale, origin.y);
    let mut z_end = at(inset, if ortho { 0.21 } else { 0.265 });
    z_end.y = z_end.y.max(
        rect.top()
            + if size.x < 607. || size.y < 560. {
                135.
            } else {
                99.
            },
    );
    // Side and top views put Y on different rulers. Use the physical axis
    // for both the caption and the last tick, including non-cubic printers.
    let axes = [
        usize::from(ortho && view.yaw.0 > 0.99),
        1,
        if ortho && view.pitch.0 > 0.99 { 1 } else { 2 },
    ];
    let label = |p, align, s| painter.text(p, align, s, skin::regular(16.5 * scale), skin::INK);
    let home = view.project(view.center).0;
    let y_title = at((61. * scale / size.x).max(0.083 - 0.03 * compact), 0.765);
    // These are scale rulers, so a millimetre on a receding axis is
    // measured at the target plane, where the camera is focused.
    let pixels_per_mm = |i: usize| {
        let mut point = view.center;
        point[i] += 1.;
        (view.project(point).0 - home).length()
    };

    for (i, start, end, normal, align) in [
        (0, origin, x_end, vec2(0., 1.), Align2::CENTER_TOP),
        (1, origin, corner, vec2(-1., 0.), Align2::RIGHT_CENTER),
        (2, corner, z_end, vec2(-1., 0.), Align2::RIGHT_CENTER),
    ] {
        if ortho && i == 1 {
            continue;
        }
        let dimension = axes[i];
        let caption = ["X (mm)", "Y (mm)", "Z (mm)"][dimension].to_owned();
        let mm = if ortho {
            view.scale
        } else {
            pixels_per_mm(dimension)
        };
        if mm < 0.02 * view.scale {
            continue;
        }
        let gap = if i == 0 { 46. } else { 40. };
        let step = interval(gap * scale / mm);
        let direction = (end - start).normalized();
        let length = start.distance(end);
        let count = ((length / mm).min(limits[dimension] as f32) / step) as usize;
        painter.line_segment([start, end], axis);
        for n in 0..=count {
            let value = step * n as f32;
            if (n == 0 && (i == 1 || (ortho && i == 2)))
                || (i == 0 && length - mm * value < 17. * scale)
                || (i == 1 && length - mm * value < 22. * scale)
            {
                continue;
            }
            let a = start + direction * mm * value;
            painter.line_segment([a, a + normal * 7. * scale], axis);
            let text = format!("{value:.3}")
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string();
            if i != 1 || (a.y - y_title.y).abs() > 21. * scale || a.x - y_title.x > 55. * scale {
                label(a + normal * 12. * scale, align, text);
            }
        }
        match i {
            0 => label(end + vec2(5., 10.) * scale, Align2::LEFT_TOP, caption),
            1 => label(y_title, Align2::RIGHT_CENTER, caption),
            _ => label(
                end + vec2(10., -13.) * scale,
                Align2::CENTER_BOTTOM,
                caption,
            ),
        };
    }
}

/// Leave room for labels below the front edge.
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
    accent: Color32,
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
    let stroke = Stroke::new(3. * scale, accent);
    painter.line_segment([anchor, foot], stroke);
    painter.circle_filled(anchor, 6. * scale, accent);
    painter.rect(
        callout,
        8. * scale,
        skin::PAPER,
        stroke,
        egui::StrokeKind::Middle,
    );
    painter.galley(callout.center() - label.size() * 0.5, label, skin::INK);
}

#[cfg(test)]
mod tests {
    use super::*;
    use layerwork_domain::Printer;

    #[test]
    fn rectangular_grid_stops_at_the_bed_and_marks_both_kinds_of_exclusions() {
        let ctx = egui::Context::default();
        let area = Rect::from_min_size(Pos2::ZERO, vec2(800., 760.));
        let view = Projection {
            center: [0.; 3],
            offset: vec2(20., 720.),
            scale: 2.,
            perspective: 0.,
            yaw: (0., 1.),
            pitch: (1., 0.),
        };
        let render = |plate: &Plate| {
            let frame = ctx.run(Default::default(), |ctx| {
                draw(&ctx.debug_painter(), area, view, plate);
            });
            let mut grid = vec![];
            let mut excluded = vec![];
            for shape in frame.shapes {
                match shape.shape {
                    Shape::LineSegment { points, stroke } if stroke.width < 1. => grid.push(points),
                    Shape::Path(path) if path.fill.a() == 70 => {
                        excluded.push(Rect::from_points(&path.points));
                    }
                    _ => {}
                }
            }
            (grid, excluded)
        };
        let mut plate = Plate {
            printer: Printer::H2D,
            clearance: Default::default(),
        };
        plate.clearance.reserved.push(([330., 310.], [400., 400.]));
        let (grid, excluded) = render(&plate);
        let bed = Rect::from_min_max(pos2(20., 80.), pos2(720., 720.));
        assert_eq!(grid.len(), 17 + 15);
        assert!(grid.iter().flatten().all(|p| bed.contains(*p)));
        assert!(grid.contains(&[pos2(700., 720.), pos2(700., 80.)]));
        assert_eq!(
            excluded,
            [Rect::from_min_max(pos2(680., 80.), pos2(720., 100.))]
        );
        plate.printer = Printer::P1S;
        assert_eq!(
            render(&plate).1,
            [Rect::from_min_max(pos2(20., 664.), pos2(56., 720.))]
        );
        plate.printer = Printer::A1;
        assert!(render(&plate).1.is_empty());
    }

    #[test]
    fn ortho_ticks_stop_at_the_limit_of_each_visible_axis() {
        use crate::viewport::{cube::Axis, Camera};
        let ctx = egui::Context::default();
        skin::install(&ctx);
        let area = Rect::from_min_size(Pos2::ZERO, vec2(814., 732.));
        // Distinct caps on a 50 mm grid catch swapped or reused axes.
        for (axis, expected) in [
            (Axis::X, [200., 100.]),
            (Axis::Y, [350., 100.]),
            (Axis::Z, [350., 200.]),
        ] {
            let mut camera = Camera::default();
            camera.align(axis);
            let mut view = camera.projection(area.size(), &[], [350., 220.]);
            view.scale = 1.;
            let frame = ctx.run(Default::default(), |ctx| {
                rulers(&ctx.debug_painter(), area, view, [350., 220., 135.]);
            });
            let mut caps = vec![];
            let mut last = 0.;
            for drawing in frame.shapes {
                if let Shape::Text(t) = drawing.shape {
                    if let Ok(value) = t.galley.text().parse::<f32>() {
                        last = value;
                    } else {
                        caps.push(last);
                    }
                }
            }
            assert_eq!(caps, expected);
        }
    }

    #[test]
    fn scale_labels_follow_the_camera_and_stay_within_the_build_volume() {
        use crate::viewport::{cube::Axis, Camera};
        let ctx = egui::Context::default();
        skin::install(&ctx);
        for (axis, labels) in [
            (None, vec!["X (mm)", "Y (mm)", "Z (mm)"]),
            (Some(Axis::X), vec!["Y (mm)", "Z (mm)"]),
            (Some(Axis::Y), vec!["X (mm)", "Z (mm)"]),
            (Some(Axis::Z), vec!["X (mm)", "Y (mm)"]),
        ] {
            let mut camera = Camera::default();
            if let Some(axis) = axis {
                camera.align(axis);
            }
            let size = vec2(814., 732.);
            let bounds = Rect::from_min_size(Pos2::ZERO, size);
            let view = camera.projection(size, &[], [180.; 2]);
            let out = ctx.run(Default::default(), |ctx| {
                rulers(&ctx.debug_painter(), bounds, view, [180.; 3]);
            });
            let mut seen = Vec::new();
            for shape in out.shapes {
                if let Shape::Text(t) = shape.shape {
                    let value = t.galley.text();
                    if value.ends_with("(mm)") {
                        seen.push(value.to_owned());
                    } else {
                        assert!(value.parse::<f32>().unwrap() <= 180.);
                    }
                }
            }
            assert_eq!(seen, labels);
        }
    }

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
