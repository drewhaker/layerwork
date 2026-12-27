//! Brainstorming is read-only. Saving records the brief, while a separate
//! action can open a local CAD template based on the approved dimensions.
use super::*;
use crate::{assistant::Intent, document::Concept};
use egui::{pos2, vec2, Align2, FontId, Rect, Stroke, StrokeKind, Ui};

const LAYOUTS: [&str; 6] = [
    "Rail",
    "Two rows",
    "Compact",
    "Mounting plate",
    "Enclosure",
    "Knob",
];

impl preferences::Defaults {
    pub(super) fn new_concept(&self, intent: Intent) -> Option<Concept> {
        (self.brainstorm && intent == Intent::Design).then(Concept::default)
    }
}

impl Concept {
    fn select_layout(&mut self, layout: usize) {
        if layout == self.layout {
            return;
        }
        self.layout = layout;
        self.confirmed = false;
        if layout == Self::KNOB {
            self.depth = self.width;
            self.spacing = 0.;
            self.bore = Some(0.);
        } else {
            self.bore = None;
        }
    }

    fn invalidate_changes(&mut self, before: &Self) {
        if self != before {
            self.confirmed = false;
        }
    }

    fn question(&self) -> &'static str {
        if self.brief.trim().is_empty() {
            return "What are you making, and what needs to fit?";
        }
        match self.layout {
            Self::PLATE if self.spacing==0. => "How far apart are the mounting holes, center to center?",
            Self::KNOB if self.bore.unwrap_or_default()<0.1 => "What diameter is the shaft opening? Measure the bore before approving.",
            Self::KNOB => "Will a round through bore fit the shaft? Include any clearance in the diameter.",
            Self::ENCLOSURE => "What needs to fit inside? Add wall thickness, lid clearance and cable openings to your brief.",
            Self::PLATE => "Which fasteners and hole diameters should the plate accept?",
            _ => "What diameter are the six items? Specify their clearance and how the rack attaches.",
        }
    }

    fn dimensions(&self) -> String {
        let mm = |v: Option<f32>| {
            v.filter(|n| *n > 0.)
                .map_or_else(|| "unknown".to_owned(), |n| format!("{n} mm"))
        };
        if self.layout == Self::KNOB {
            return format!(
                "Diameter {} · height {} · bore {}",
                mm(Some(self.width)),
                mm(self.height),
                mm(self.bore)
            );
        }
        let mut line = format!(
            "{} × {} mm · height {}",
            self.width,
            self.depth,
            mm(self.height)
        );
        if self.spacing > 0. || self.layout == Self::PLATE {
            line.push_str(&format!(" · mounting centers {}", mm(Some(self.spacing))));
        }
        line
    }

    fn copy_button(&self, ui: &mut Ui) {
        if ui.button("Copy design notes").on_hover_text("Copy the brief and dimensions to your clipboard. Paste into chat if you want to discuss them.").clicked(){
            let status=if self.confirmed {"Confirmed"} else {"Estimates"};
            ui.ctx().copy_text(format!("{} · {status}\n{}\n{}",LAYOUTS[self.layout],self.dimensions(),self.brief));
        }
    }

    fn ready(&self) -> bool {
        self.valid() && self.height.is_some() && self.spacing < self.width
    }

    fn cad_editor(&self) -> Option<cad::Editor> {
        if !self.ready() || self.width > 1500. || self.depth > 1500. {
            return None;
        }
        // Preserve displayed decimal measurements in the editable source.
        let decimal = |n: f32| {
            n.to_string()
                .parse::<f64>()
                .unwrap_or_else(|_| f64::from(n))
        };
        let height = self.height?;
        Some(if self.layout == Self::KNOB {
            cad::Editor::knob([self.width, height, self.bore?].map(decimal))
        } else {
            cad::Editor::block([self.width, self.depth, height].map(decimal))
        })
    }

    fn draw(&self, ui: &mut Ui, exploded: bool) {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 178.), egui::Sense::hover());
        let painter = ui.painter_at(r);
        let scale = ((r.width() - 48.).max(1.) / self.width.max(1.)).min(94. / self.depth.max(1.));
        let body = Rect::from_center_size(r.center(), vec2(self.width, self.depth) * scale);
        let ink = ui.visuals().text_color();
        let edge = Color32::from_rgb(94, 42, 58);
        let border = Stroke::new(1.7, edge);
        let shell = Color32::from_rgb(236, 220, 210);
        let insert = Color32::from_rgb(168, 203, 197);
        let offset = vec2(9., -22.);
        if self.layout == Self::KNOB {
            let radius = body.width() * 0.5;
            painter.circle_filled(body.center(), radius, shell);
            painter.circle_stroke(body.center(), radius, border);
            if let Some(b) = self.bore.filter(|b| *b > 0. && *b < self.width) {
                let bore = b * scale * 0.5;
                painter.circle_stroke(body.center(), bore, border);
                if exploded {
                    painter.line_segment([body.center(), body.center() + offset], border);
                    painter.circle_filled(body.center() + offset, bore, insert);
                    painter.circle_stroke(body.center() + offset, bore, border);
                }
            }
            ui.label(self.dimensions());
            return;
        }
        painter.rect_filled(body, 6., shell);
        painter.rect_stroke(body, 6., border, StrokeKind::Inside);
        if self.layout < Self::PLATE {
            let columns = [6, 3, 2][self.layout];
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
                    painter.line_segment([pos, pos + offset], border);
                    painter.circle_filled(pos + offset, size, insert);
                    painter.circle_stroke(pos + offset, size, border);
                }
            }
        } else if self.layout == Self::ENCLOSURE {
            let inset = body.shrink((body.size().min_elem() * 0.08).min(7.));
            painter.rect_stroke(inset, 4., border, StrokeKind::Inside);
            if exploded {
                let lid = body.translate(offset);
                painter.rect_filled(lid, 6., insert.gamma_multiply(0.55));
                painter.rect_stroke(lid, 6., border, StrokeKind::Inside);
                for p in [body.left_bottom(), body.right_bottom()] {
                    painter.line_segment([p, p + offset], border);
                }
            }
        }
        if self.spacing > 0. && self.spacing < self.width {
            let span = self.spacing * scale / 2.;
            let y = body.top() - 18.;
            let x = body.center().x;
            let stroke = Stroke::new(1.5, ink);
            painter.hline((x - span)..=(x + span), y, stroke);
            for x in [x - span, x + span] {
                let hole = pos2(x, body.top() + body.height() * 0.12);
                painter.vline(x, y..=hole.y, stroke);
                painter.circle_filled(hole, 3.5, edge);
                if exploded && self.layout == Self::PLATE {
                    painter.line_segment([hole, hole + offset], border);
                    painter.circle_filled(hole + offset, 4., insert);
                    painter.circle_stroke(hole + offset, 4., border);
                }
            }
            painter.text(
                pos2(x, y - 1.),
                Align2::CENTER_BOTTOM,
                format!("{} mm centers", self.spacing),
                FontId::proportional(14.),
                ink,
            );
        }
        let y = body.bottom() + 8.;
        painter.hline(body.x_range(), y, Stroke::new(1.5, ink));
        painter.text(
            pos2(body.center().x, y + 2.),
            Align2::CENTER_TOP,
            format!("{} × {} mm", self.width, self.depth),
            FontId::proportional(14.),
            ink,
        );
    }
}

fn dimension(ui: &mut Ui, label: &str, value: &mut f32) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(
            egui::DragValue::new(value)
                .range(0.0..=2000.0)
                .speed(0.1)
                .suffix(" mm"),
        );
    });
}

impl App {
    pub(super) fn concept_ui(&mut self, ui: &mut Ui, v: &View) {
        let writable = !v.readonly
            && !self.busy
            && self.preview.is_none()
            && self.model_state.past.is_none()
            && !self.assistant.reviewing();
        if self.concept.is_none() {
            if let Some(c) = &v.design.concept {
                ui.heading(format!("Approved · {}", LAYOUTS[c.layout]));
                ui.label(&c.brief);
                ui.label(c.dimensions());
                c.copy_button(ui);
                if c.ready() && c.width <= 1500. && c.depth <= 1500. {
                    let label = if c.layout == Concept::KNOB {
                        "Open knob in CAD"
                    } else {
                        ui.weak("CAD starts with a solid blank. Add holes, pockets and walls separately.");
                        "Open blank in CAD"
                    };
                    if ui
                        .add_enabled(writable && self.cad.is_none(), egui::Button::new(label))
                        .clicked()
                    {
                        self.cad = c.cad_editor();
                    }
                } else {
                    ui.weak("Review missing dimensions or CAD limits before modeling.");
                }
            }
            if ui
                .add_enabled(writable, egui::Button::new("Brainstorm first"))
                .clicked()
            {
                let mut c = v.design.concept.clone().unwrap_or_default();
                c.confirmed = false;
                self.concept = Some(c);
            }
            return;
        }
        let c = self.concept.as_mut().unwrap();
        ui.heading("Explore a concept");
        ui.label("Ask in chat to discuss options. Your notes and sketches stay local. Chat is read-only during brainstorming.");
        let before = c.clone();
        ui.add(
            egui::TextEdit::multiline(&mut c.brief)
                .hint_text("Requirements, materials and fit")
                .desired_rows(3)
                .desired_width(ui.available_width())
                .char_limit(4096),
        );
        for (title, choices) in [
            ("Compare six-position racks", 0..3),
            ("Other designs", 3..6),
        ] {
            ui.label(title);
            ui.horizontal_wrapped(|ui| {
                for index in choices {
                    if ui
                        .selectable_label(c.layout == index, LAYOUTS[index])
                        .clicked()
                    {
                        c.select_layout(index);
                    }
                }
            });
        }
        ui.label(c.question());
        c.draw(ui, self.exploded);
        ui.checkbox(&mut self.exploded, "Exploded view");
        if c.layout == Concept::KNOB {
            dimension(ui, "Outside diameter", &mut c.width);
            c.depth = c.width;
            dimension(ui, "Shaft opening", c.bore.get_or_insert(0.));
        } else {
            dimension(ui, "Width", &mut c.width);
            dimension(ui, "Depth", &mut c.depth);
            dimension(ui, "Mount spacing", &mut c.spacing);
            if c.spacing == 0. {
                if c.layout == Concept::PLATE {
                    ui.weak("Mount spacing missing");
                } else {
                    ui.weak("No mounting points specified");
                }
            } else if c.spacing >= c.width {
                ui.weak("Mounting centers must fit within the width.");
            }
        }
        dimension(ui, "Height", c.height.get_or_insert(0.));
        c.invalidate_changes(&before);
        ui.weak(if c.confirmed {
            "Dimensions confirmed"
        } else {
            "Estimates · verify before approving"
        });
        ui.checkbox(&mut c.confirmed, "Confirm the dimensions");
        c.copy_button(ui);
        let save = ui
            .add_enabled(c.ready() && writable, egui::Button::new("Approve concept"))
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
                Ok(note("Concept saved. Open CAD when ready to model."))
            });
        }
        ui.separator();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn advanced_opt_out_skips_the_wizard_and_persists() -> Result<()> {
        let mut prefs = preferences::Defaults::default();
        assert!(prefs.new_concept(Intent::Design).is_some());
        assert!(prefs.new_concept(Intent::Reference).is_none());
        prefs.brainstorm = false;
        let restored: preferences::Defaults = serde_json::from_slice(&serde_json::to_vec(&prefs)?)?;
        assert!(restored.new_concept(Intent::Design).is_none());
        Ok(())
    }

    #[test]
    fn edited_layout_spacing_and_text_need_new_confirmation() {
        let mut c = Concept {
            brief: "Shelf".into(),
            spacing: 96.,
            confirmed: true,
            ..Default::default()
        };
        assert!(c.ready());
        for i in [0, 1, 2] {
            c.select_layout(i);
            assert!(!c.ready());
            c.confirmed = true;
        }
        let original = c.clone();
        c.spacing = 112.;
        c.invalidate_changes(&original);
        assert!(c.dimensions().contains("112 mm"));
        assert!(!c.ready());
        c.confirmed = true;
        let original = c.clone();
        c.brief.push_str(" with pull-out tray");
        c.invalidate_changes(&original);
        assert!(!c.ready());
        c.select_layout(Concept::PLATE);
        c.confirmed = true;
        c.spacing = c.width;
        assert!(!c.ready());
    }

    #[test]
    fn knob_needs_bore_before_opening_cad() {
        let mut c = Concept {
            brief: "Knob".into(),
            width: 34.,
            height: Some(28.),
            ..Default::default()
        };
        c.select_layout(Concept::KNOB);
        c.confirmed = true;
        assert!(c.question().contains("shaft opening"));
        assert!(c.cad_editor().is_none());
        c.bore = Some(6.35);
        assert!(c.cad_editor().is_some());
    }

    #[test]
    fn existing_rack_does_not_assume_an_approved_height() -> Result<()> {
        let c: Concept = serde_json::from_str(
            r#"{"layout":1,"width":120,"depth":65,"spacing":95,"confirmed":true,"brief":"Spice jars"}"#,
        )?;
        assert!(c.valid());
        assert!(c.height.is_none());
        assert!(c.cad_editor().is_none());
        Ok(())
    }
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
