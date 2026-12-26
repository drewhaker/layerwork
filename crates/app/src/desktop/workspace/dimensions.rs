//! Stage edits from a named dimension, without changing the source file,
//! historical geometry, or the unmodified axes of an imported mesh.
use super::*;
use layerwork_domain::{Edit, Part};

pub(super) struct EditSize {
    base: crate::review::Base,
    id: String,
    values: [f64; 3],
}
struct Layout {
    labels: &'static [&'static str],
    original: [f64; 3],
    editable: bool,
}

fn fields(shape: &Shape, bounds: [[f64; 3]; 2]) -> Layout {
    let (labels, original): (&[&str], [f64; 3]) = match shape {
        Shape::Pin(pin) => (
            &["Shank", "Head", "Slot"],
            [pin.shank_mm, pin.head_mm, pin.slot_mm],
        ),
        Shape::Box { size } => (&["Width", "Depth", "Height"], *size),
        Shape::Cylinder {
            diameter_mm,
            height_mm,
        } => (&["Diameter", "Height"], [*diameter_mm, *height_mm, 0.]),
        Shape::Sphere { diameter_mm } => (&["Diameter"], [*diameter_mm, 0., 0.]),
        Shape::Clip { tongue_mm, peg_mm } => (&["Tongue", "Peg"], [*tongue_mm, *peg_mm, 0.]),
        Shape::Extrude { height_mm, .. } => (&["Height"], [*height_mm, 0., 0.]),
        _ => (
            &["Width", "Depth", "Height"],
            std::array::from_fn(|i| bounds[1][i] - bounds[0][i]),
        ),
    };
    Layout {
        labels,
        original,
        editable: !matches!(
            shape,
            Shape::Boolean { .. } | Shape::Section { .. } | Shape::Oriented { .. }
        ),
    }
}

fn resized(part: &Part, size: [f64; 3]) -> Result<Shape> {
    let mut shape = part.shape.clone();
    match &mut shape {
        Shape::Pin(pin) => {
            pin.shank_mm = size[0];
            pin.head_mm = size[1];
            pin.slot_mm = size[2];
        }
        Shape::Box { size: s } => *s = size,
        Shape::Cylinder {
            diameter_mm,
            height_mm,
        } => {
            *diameter_mm = size[0];
            *height_mm = size[1];
        }
        Shape::Sphere { diameter_mm } => *diameter_mm = size[0],
        Shape::Clip { tongue_mm, peg_mm } => {
            *tongue_mm = size[0];
            *peg_mm = size[1];
        }
        Shape::Extrude { height_mm, .. } => *height_mm = size[0],
        Shape::Mesh(mesh) => {
            let bounds = part.bounds().map_err(anyhow::Error::msg)?;
            let old = bounds.size();
            anyhow::ensure!(
                old.into_iter().chain(size).all(|n| n.is_finite() && n > 0.),
                "Dimensions must be positive"
            );
            // Keep the XY centre and the seated Z face fixed in printer space,
            // then map back to local coordinates so the placement stays editable.
            let [dx, dy, dz] = part.placement.xyz;
            let (s, c) = part.placement.rotation_deg.to_radians().sin_cos();
            let pivot = [
                bounds.min[0] + old[0] * 0.5 - dx,
                bounds.min[1] + old[1] * 0.5 - dy,
                bounds.min[2] - dz,
            ];
            let scale = |v: f64, i: usize| pivot[i] + (v - pivot[i]) * size[i] / old[i];
            for p in &mut mesh.vertices {
                let [x, y, z] = *p;
                let (u, v) = (scale(c * x - s * y, 0), scale(s * x + c * y, 1));
                *p = [c * u + s * v, c * v - s * u, scale(z, 2)];
            }
        }
        _ => {
            return Err(anyhow!(
                "Edit the original feature to change its dimensions"
            ))
        }
    }
    Ok(shape)
}

fn mm(value: f64) -> String {
    let label = format!("{value:.3}");
    label.trim_end_matches('0').trim_end_matches('.').to_owned()
}

fn stepper(ui: &mut Ui, row: Rect, label: &str, value: &mut f64, editable: bool) {
    let offset = (row.width() * 0.392).min(137.);
    text(
        ui,
        rect(row, 7., 0., offset - 8., row.height()),
        Align::Min,
        label,
        regular(21.),
        INK,
    );
    let bounds = rect(row, offset, 0., row.width() - offset - 2., row.height());
    if !editable {
        text(
            ui,
            bounds,
            Align::Min,
            &format!("{} mm", mm(*value)),
            regular(22.),
            INK,
        );
        return;
    }
    ui.painter().rect_filled(
        bounds.translate(vec2(0., 2.)),
        10,
        Color32::from_black_alpha(9),
    );
    ui.painter().rect_filled(bounds, 10, PAPER);
    let edit = rect(bounds, 12., 3., bounds.width() - 52., bounds.height() - 6.);
    let mut slider = zone(ui, ("dimension", label), edit);
    slider.style_mut().override_font_id = Some(regular(22.));
    slider.spacing_mut().interact_size = vec2(10., edit.height());
    slider.spacing_mut().button_padding = vec2(6., 1.);
    slider.visuals_mut().button_frame = false;
    let r = slider.add(
        egui::DragValue::new(value)
            .speed(0.05)
            .range(0.01..=9999.)
            .clamp_existing_to_range(false)
            .suffix(" mm")
            .custom_formatter(|v, _| mm(v)),
    );
    r.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::DragValue, ui.is_enabled(), label)
    });
    let focus = r.has_focus() || r.hovered();
    r.on_hover_text("Type a size or drag left and right");
    for (i, (icon, delta)) in [("chevron-up", 0.1), ("chevron-down", -0.1)]
        .into_iter()
        .enumerate()
    {
        let h = bounds.height() * 0.5;
        let cell = rect(bounds, bounds.width() - 39., i as f32 * h, 39., h);
        let r = hit(ui, (label, icon), cell, &format!("{label} {delta:+} mm"));
        if r.hovered() || r.has_focus() {
            ui.painter().rect_filled(cell.shrink(2.), 4, MINT);
        }
        paint_icon(
            ui,
            cell.center() + vec2(-2., if i == 0 { 4. } else { -4. }),
            icon,
            17.,
            INK,
        );
        if r.clicked() {
            *value = (((*value + delta) * 1000.).round() / 1000.).max(0.01);
        }
    }
    ui.painter().rect_stroke(
        bounds,
        10,
        Stroke::new(
            1.25,
            if focus {
                TEAL
            } else {
                Color32::from_rgb(198, 205, 215)
            },
        ),
        StrokeKind::Inside,
    );
}

impl App {
    pub(super) fn dimensions(&mut self, ui: &mut Ui, v: &View, part: &Part, small: bool) -> bool {
        let layout = fields(&part.shape, v.objects[self.selected].bounds);
        let form = &mut self.model_state.size;
        if form
            .as_ref()
            .is_none_or(|s| s.base != v.base || s.id != part.id)
        {
            *form = Some(EditSize {
                base: v.base.clone(),
                id: part.id.clone(),
                values: layout.original,
            });
        }
        let values = &mut form.as_mut().unwrap().values;
        if self.model_state.size_folded {
            // A collapsed section still owns unapplied input. Keep the
            // Preview and Reset buttons available until the user resolves it.
            return *values != layout.original;
        }
        ui.add_space(if small { 6. } else { 7. });
        let width = ui.available_width();
        let h = if small { 41. } else { 46. };
        for (i, label) in layout.labels.iter().enumerate() {
            let (row, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
            stepper(ui, row, label, &mut values[i], layout.editable);
            if i + 1 < layout.labels.len() {
                ui.add_space(if small { 8. } else { 12. });
            }
        }
        *values != layout.original
    }

    pub(super) fn preview_size(&mut self) {
        let Some(s) = &self.model_state.size else {
            return;
        };
        let id = s.id.clone();
        let values = s.values;
        let base = s.base.clone();
        self.stage("Preview part dimensions", move |b| {
            anyhow::ensure!(
                base == b.base()?,
                "The design changed. Recheck the dimensions."
            );
            let part = b
                .design
                .scene
                .parts
                .iter()
                .find(|p| p.id == id)
                .context("Select a part")?;
            let shape = resized(part, values)?;
            b.edit_preview(Edit::Reshape { id, shape })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resizing_a_rotated_import_keeps_the_center_and_bottom_face() -> Result<()> {
        let mut part = layerwork_domain::Scene::rack().parts.remove(0);
        part.shape = Shape::Mesh(part.mesh().map_err(anyhow::Error::msg)?);
        part.placement.rotation_deg = 24.;
        let before = part.bounds().map_err(anyhow::Error::msg)?;
        let sizes = [48., 46., 16.];
        assert!(resized(&part, [0., 2., 3.]).is_err());
        part.shape = resized(&part, sizes)?;
        let after = part.bounds().map_err(anyhow::Error::msg)?;
        for (actual, want) in after.size().into_iter().zip(sizes) {
            assert!((actual - want).abs() < 1e-6);
        }
        for i in 0..2 {
            assert!((after.min[i] + after.max[i] - before.min[i] - before.max[i]).abs() < 1e-6);
        }
        assert!((before.min[2] - after.min[2]).abs() < 1e-6);
        Ok(())
    }
}
