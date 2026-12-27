//! Local layout sketches never create geometry. Approval saves the brief on
//! the current draft without starting a provider request.
use super::*;
use crate::document::Concept;
use egui::{pos2, vec2, Align2, FontId, Stroke};

impl Concept {
    fn draw(&self, ui: &mut egui::Ui, exploded: bool) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 178.), egui::Sense::hover());
        let painter = ui.painter_at(r);
        let scale = ((r.width() - 48.) / self.width).min(108. / self.depth);
        let body = egui::Rect::from_center_size(r.center(), vec2(self.width, self.depth) * scale);
        let ink = Color32::from_rgb(94, 42, 58);
        let border = Stroke::new(1.7, ink);
        painter.rect_filled(body, 6., Color32::from_rgb(236, 220, 210));
        painter.rect_stroke(body, 6., border, egui::StrokeKind::Inside);
        let columns = match self.layout {
            0 => 6,
            1 => 3,
            _ => 2,
        };
        let rows = 6 / columns;
        let dx = body.width() / columns as f32;
        let dy = body.height() / rows as f32;
        for index in 0..6 {
            let pos = body.min
                + vec2(
                    (index % columns) as f32 + 0.5,
                    (index / columns) as f32 + 0.5,
                ) * vec2(dx, dy);
            let size = dx.min(dy) * 0.32;
            painter.circle_stroke(pos, size, border);
            if exploded {
                let offset = pos + vec2(8., -20.);
                painter.line_segment([pos, offset], Stroke::new(1., ink));
                painter.circle_filled(offset, size, Color32::from_rgb(168, 203, 197));
                painter.circle_stroke(offset, size, border);
            }
        }
        let y = body.bottom() + 10.;
        painter.line_segment([pos2(body.left(), y), pos2(body.right(), y)], border);
        painter.text(
            pos2(body.center().x, y + 2.),
            Align2::CENTER_TOP,
            format!(
                "{} × {} mm · {}",
                self.width,
                self.depth,
                if self.confirmed {
                    "confirmed"
                } else {
                    "estimate"
                }
            ),
            FontId::proportional(14.),
            ink,
        );
    }
}

impl App {
    pub(super) fn concept_ui(&mut self, ui: &mut egui::Ui, v: &View) {
        if self.concept.is_none() {
            if ui.button("Brainstorm first").clicked() {
                self.concept = Some(v.design.concept.clone().unwrap_or_default());
            }
            return;
        }
        let c = self.concept.as_mut().unwrap();
        ui.heading("Explore a concept");
        ui.label("Discuss requirements in chat. What should fit, how does it mount, and which dimensions are fixed?");
        ui.text_edit_multiline(&mut c.brief);
        ui.label("Compare six-position layouts");
        ui.horizontal_wrapped(|ui| {
            for (idx, label) in ["Rail", "Two rows", "Compact"].into_iter().enumerate() {
                ui.selectable_value(&mut c.layout, idx, label);
            }
        });
        c.draw(ui, self.exploded);
        ui.checkbox(&mut self.exploded, "Exploded view");
        for (label, value) in [
            ("Width", &mut c.width),
            ("Depth", &mut c.depth),
            ("Mount spacing", &mut c.spacing),
        ] {
            ui.horizontal(|ui| {
                ui.label(label);
                if ui
                    .add(
                        egui::DragValue::new(value)
                            .range(0.0..=2000.0)
                            .suffix(" mm"),
                    )
                    .changed()
                {
                    c.confirmed = false;
                }
            });
        }
        if c.spacing == 0. {
            ui.weak("Mount spacing unknown or not required");
        }
        ui.checkbox(&mut c.confirmed, "Confirm the dimensions");
        let ready = c.valid()
            && !v.readonly
            && !self.busy
            && self.preview.is_none()
            && self.model_state.past.is_none();
        let save = ui
            .add_enabled(ready, egui::Button::new("Approve concept"))
            .clicked();
        if ui.button("Exit brainstorming").clicked() {
            self.concept = None;
        } else if save {
            let concept = self.concept.take().unwrap();
            let base = v.base.clone();
            self.act("Approve concept", move |bench| {
                anyhow::ensure!(
                    bench.base()? == base,
                    "Project changed. Review the concept again."
                );
                let mut copy = bench.design.clone();
                copy.concept = Some(concept);
                bench.draft(copy)?;
                Ok(note(
                    "Concept saved. Describe the geometry to model when ready.",
                ))
            });
        }
        ui.separator();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn approved_concept_roundtrips_without_geometry() -> Result<()> {
        let d = tempfile::tempdir()?;
        let mut bench = Bench::create(&d.path().join("model"), false, d.path())?;
        let mut brief = Concept {
            brief: "Six jar rack".into(),
            spacing: 88.,
            ..Default::default()
        };
        assert!(!brief.valid());
        brief.confirmed = true;
        let mut next = bench.design.clone();
        next.concept = Some(brief.clone());
        bench.draft(next)?;
        assert!(bench.design.scene.parts.is_empty());
        let rev = bench.commit("Approve concept")?;
        let restored = Design::read_supported(&bench.project.scene(&rev)?)?;
        assert!(restored.concept == Some(brief));
        assert!(restored.scene.parts.is_empty());
        Ok(())
    }
}
