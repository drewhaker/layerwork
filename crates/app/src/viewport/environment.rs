//! The floor, millimetre scales and annotations share the solid camera.
use super::{egui, pos2, vec2, Color32, Object, Pos2, Projection, Rect, Stroke, Vec2};
use crate::skin;
use egui::{Align2, Mesh, Painter};

const INK: Color32 = Color32::from_rgb(39, 48, 61);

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

pub(super) fn draw(painter: &Painter, rect: Rect, view: Projection, bed: f64) {
    let sky = Color32::from_rgb(239, 244, 249);
    gradient(painter, rect, sky, Color32::from_rgb(232, 238, 245));

    // All ticks stay registered to the lower-left print origin. Continue
    // the same grid more faintly outside the plate to avoid a hard cut
    // through the scene, while the printer's actual perimeter stays visible.
    let spacing = interval((38. / view.scale).max(bed as f32 / 500.)) as f64;
    let project = |x, y| rect.min + view.project([x, y, 0.]).0;
    let opacity = (view.pitch.0.abs() * 5.).min(1.);
    let overscan = ((rect.size().max_elem() / view.scale) as f64 / spacing)
        .ceil()
        .clamp(4., 64.) as i32;
    let margin = overscan as f64 * spacing;
    let last = (bed / spacing).floor() as i32;
    for n in -overscan..=last + overscan {
        let p = n as f64 * spacing;
        let outside = (-p).max(p - bed).max(0.);
        let fade = (1. - outside / margin).clamp(0., 1.) as f32;
        let ink = if n % 5 == 0 {
            Color32::from_rgb(188, 201, 216)
        } else {
            Color32::from_rgb(199, 210, 222)
        };
        let line = Stroke::new(0.87, ink.gamma_multiply(opacity * fade));
        painter.line_segment([project(-margin, p), project(bed + margin, p)], line);
        painter.line_segment([project(p, -margin), project(p, bed + margin)], line);
    }
    let perimeter = [
        project(0., 0.),
        project(bed, 0.),
        project(bed, bed),
        project(0., bed),
    ];
    painter.add(egui::Shape::closed_line(
        perimeter.to_vec(),
        Stroke::new(
            0.8,
            Color32::from_rgb(186, 201, 216).gamma_multiply(opacity * 0.65),
        ),
    ));
    // Haze over the far edge leaves room for the controls over the scene.
    let y = |fraction| rect.top() + rect.height() * fraction;
    painter.rect_filled(rect.with_max_y(y(0.16)), 0., sky);
    gradient(
        painter,
        rect.with_min_y(y(0.16)).with_max_y(y(0.51)),
        sky,
        Color32::TRANSPARENT,
    );
    gradient(
        painter,
        rect.with_min_y(y(0.70)).with_max_y(y(0.87)),
        Color32::TRANSPARENT,
        sky,
    );
    painter.rect_filled(rect.with_min_y(y(0.87)), 0., sky);
    if rect.width() >= 320. && rect.height() >= 300. {
        rulers(painter, rect, view);
    }
}

/// Reserve a fixed amount for tick labels in shallow comparison views.
pub(super) fn baseline(size: Vec2, ortho: bool) -> f32 {
    if size.x < 320. || size.y < 300. {
        return size.y;
    }
    if ortho {
        return size.y * 0.88;
    }
    size.y * (0.85 + 0.055 * ((600. - size.y) / 260.).clamp(0., 1.))
}

fn rulers(painter: &Painter, rect: Rect, view: Projection) {
    let size = rect.size();
    let scale = (size.y / 720.).min(size.x / 790.).clamp(0.72, 1.);
    let axis = Stroke::new(1., Color32::from_rgb(114, 124, 138));
    let at = |x, y| rect.min + vec2(x, y) * size;
    let ortho = view.perspective == 0.;
    let compact = (size.x / size.y - 1.3).clamp(0., 1.);
    let origin = rect.min
        + vec2(
            if ortho { 0.068 } else { 0.18 - 0.055 * compact } * size.x,
            baseline(size, ortho),
        );
    let inset = (48. * scale / size.x).max(0.064);
    let corner = if ortho { origin } else { at(inset, 0.605) };
    let x_end = pos2(rect.right() - 69. * scale, origin.y);
    let z_end = if ortho {
        at(0.068, 0.21)
    } else {
        at(inset, 0.265)
    };
    let horizontal = if ortho && view.yaw.0 > 0.99 {
        "Y (mm)"
    } else {
        "X (mm)"
    };
    let vertical = if ortho && view.pitch.0 > 0.99 {
        "Y (mm)"
    } else {
        "Z (mm)"
    };
    let label = |p, align, s| painter.text(p, align, s, skin::regular(15.5 * scale), INK);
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
        let mm = if ortho { view.scale } else { pixels_per_mm(i) };
        if mm < 0.02 * view.scale {
            continue;
        }
        let gap = if i == 0 { 46. } else { 40. };
        let step = interval(gap * scale / mm);
        let direction = (end - start).normalized();
        let length = start.distance(end);
        let count = (length / (step * mm)) as usize;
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
            if i != 1 || (a.y - y_title.y).abs() > 17. * scale || a.x - y_title.x > 40. * scale {
                label(a + normal * 12. * scale, align, text);
            }
        }
        match i {
            0 => label(
                end + vec2(5., 10.) * scale,
                Align2::LEFT_TOP,
                horizontal.to_string(),
            ),
            1 => label(y_title, Align2::RIGHT_CENTER, "Y (mm)".to_string()),
            _ => label(
                end + vec2(10., -13.) * scale,
                Align2::CENTER_BOTTOM,
                vertical.to_string(),
            ),
        };
    }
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
