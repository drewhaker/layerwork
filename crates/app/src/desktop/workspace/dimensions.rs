//! Stage edits from a named dimension, without changing the source file,
//! historical geometry, or the unmodified axes of an imported mesh.
use super::*;
use layerwork_domain::{Edit, Part};

pub(super) struct EditSize {
    base: crate::review::Base,
    id: String,
    values: [f64; 3],
    original: [f64; 3],
    percent: f64,
}
struct Layout {
    labels: &'static [&'static str],
    original: [f64; 3],
    editable: bool,
}

fn fields(part: &Part, bounds: [[f64; 3]; 2]) -> Layout {
    let shape = &part.shape;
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
        // Primitive dimensions describe their source recipe. Mesh and
        // compound dimensions already come from placed, scaled bounds.
        original: match shape {
            Shape::Mesh(_)
            | Shape::Boolean { .. }
            | Shape::Section { .. }
            | Shape::Oriented { .. } => original,
            _ => original.map(|value| value * part.placement.scale),
        },
        editable: !matches!(
            shape,
            Shape::Boolean { .. } | Shape::Section { .. } | Shape::Oriented { .. }
        ),
    }
}

fn resized(part: &Part, size: [f64; 3]) -> Result<Shape> {
    let mut shape = part.shape.clone();
    let size = if matches!(shape, Shape::Mesh(_)) {
        size
    } else {
        size.map(|mm| mm / part.placement.scale)
    };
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
            ]
            .map(|mm| mm / part.placement.scale);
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

fn stepper(ui: &mut Ui, row: Rect, label: &str, value: &mut f64, editable: bool, unit: &str) {
    let percent = unit == "%";
    let inch = unit == "in";
    let minimum = if inch { 0.01 / 25.4 } else { 0.01 };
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
            &format!("{} {unit}", mm(*value)),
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
            .speed(if percent {
                0.5
            } else if inch {
                0.002
            } else {
                0.05
            })
            .range(
                minimum..=if percent {
                    1_000_000.
                } else if inch {
                    9999. / 25.4
                } else {
                    9999.
                },
            )
            .clamp_existing_to_range(false)
            .suffix(format!(" {unit}"))
            .custom_formatter(|v, _| mm(v)),
    );
    r.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::DragValue, ui.is_enabled(), label)
    });
    let focus = r.has_focus() || r.hovered();
    r.on_hover_text(if percent {
        "Scale all dimensions together. Enter 100% to return to the original scale."
    } else {
        "Type a size or drag left and right"
    });
    let step = if percent {
        1.
    } else if inch {
        0.005
    } else {
        0.1
    };
    for (i, (icon, delta)) in [("chevron-up", step), ("chevron-down", -step)]
        .into_iter()
        .enumerate()
    {
        let h = bounds.height() * 0.5;
        let cell = rect(bounds, bounds.width() - 39., i as f32 * h, 39., h);
        let r = hit(
            ui,
            (label, icon),
            cell,
            &format!("{label} {delta:+} {unit}"),
        );
        if r.hovered() || r.has_focus() {
            ui.painter().rect_filled(cell.shrink(2.), 4, SELECTED);
        }
        paint_icon(
            ui,
            cell.center() + vec2(-2., if i == 0 { 4. } else { -4. }),
            icon,
            17.,
            INK,
        );
        if r.clicked() {
            *value = (((*value + delta) * 1000.).round() / 1000.).max(minimum);
        }
    }
    ui.painter().rect_stroke(
        bounds,
        10,
        Stroke::new(1.25, if focus { ACTION } else { crate::skin::BORDER }),
        StrokeKind::Inside,
    );
}

fn heading(ui: &mut Ui, folded: &mut bool, small: bool) {
    let (heading, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), if small { 42. } else { 46. }),
        Sense::hover(),
    );
    let toggle = hit(ui, "dimensions toggle", heading, "Dimensions");
    if toggle.clicked() {
        *folded = !*folded;
    }
    let ink = if toggle.hovered() || toggle.has_focus() {
        ACTION
    } else {
        INK
    };
    text(
        ui,
        heading.shrink2(vec2(6., 0.)),
        Align::Min,
        "Dimensions",
        bold(25.),
        ink,
    );
    paint_icon(
        ui,
        heading.right_center() - vec2(21., 0.),
        if *folded {
            "chevron-right"
        } else {
            "chevron-down"
        },
        22.,
        ink,
    );
    toggle.on_hover_text(if *folded {
        "Show dimensions"
    } else {
        "Hide dimensions"
    });
}

impl App {
    pub(super) fn dimensions(&mut self, ui: &mut Ui, v: &View, part: &Part, small: bool) -> bool {
        let layout = fields(part, v.objects[self.selected].bounds);
        let form = &mut self.model_state.size;
        if form
            .as_ref()
            .is_none_or(|s| s.base != v.base || s.id != part.id)
        {
            *form = Some(EditSize {
                base: v.base.clone(),
                id: part.id.clone(),
                values: layout.original,
                original: layout.original,
                percent: part.placement.scale * 100.,
            });
        }
        let form = form.as_mut().unwrap();
        let width = ui.available_width();
        let h = if small { 38. } else { 41. };
        ui.add_space(5.);
        let (scale_row, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
        stepper(ui, scale_row, "Scale", &mut form.percent, !v.readonly, "%");
        let factor = form.percent / (part.placement.scale * 100.);
        ui.add_space(4.);
        heading(ui, &mut self.model_state.size_folded, small);
        if !self.model_state.size_folded {
            for (i, label) in layout.labels.iter().enumerate() {
                let (row, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
                // Keep independent dimension edits at the current scale. A
                // percentage change updates all visible rows in this frame.
                let units = self.defaults.units;
                let mut shown = form.values[i] * factor / units.scale();
                let before = shown;
                stepper(
                    ui,
                    row,
                    label,
                    &mut shown,
                    layout.editable && !v.readonly,
                    units.symbol(),
                );
                if shown != before {
                    form.values[i] = shown * units.scale() / factor;
                }
                if i + 1 < layout.labels.len() {
                    ui.add_space(if small { 6. } else { 8. });
                }
            }
        }
        // Keep Preview and Reset available when dimensions are folded.
        factor != 1. || form.values != form.original
    }

    pub(super) fn preview_size(&mut self) {
        let Some(s) = &self.model_state.size else {
            return;
        };
        let id = s.id.clone();
        let values = (s.values != s.original).then_some(s.values);
        let percent = s.percent;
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
            let factor = percent / (part.placement.scale * 100.);
            let mut next = b.design.clone();
            if let Some(values) = values {
                let shape = resized(part, values)?;
                next.apply_edit(Edit::Reshape {
                    id: id.clone(),
                    shape,
                })?;
            }
            if factor != 1. {
                next.scale_part(&id, factor)?;
            }
            let title = if factor != 1. {
                format!("Scale {} to {}%", part.name, mm(percent))
            } else {
                "Update dimensions".into()
            };
            Review::new(b, title, next)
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
        part.placement.scale = 0.65;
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
