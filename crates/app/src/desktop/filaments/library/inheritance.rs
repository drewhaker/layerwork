use super::*;
use crate::materials::inheritance::{manufacturer, material, Field, Group, Inheritance, Print};
use std::collections::BTreeSet;

pub(super) struct Edit {
    selected: String,
    expected: BTreeSet<String>,
    parent: bool,
    values: Print,
    custom: BTreeSet<Field>,
    reviewing: bool,
    guide: Option<usize>,
}

fn control(ui: &mut Ui, values: &mut Print, field: Field) {
    let tuning = &mut values.tuning;
    match field {
        Field::Nozzle => number(ui, "", &mut values.nozzle, " °C"),
        Field::Bed => number(ui, "", &mut values.bed, " °C"),
        Field::FirstNozzle => number(ui, "", &mut tuning.first_nozzle_c, " °C"),
        Field::FirstBed => number(ui, "", &mut tuning.first_bed_c, " °C"),
        Field::Speed => {
            let mut known = values.speed.is_some();
            if ui.checkbox(&mut known, "Set").changed() {
                values.speed = known.then_some(Range { min: 0., max: 80. });
            }
            if let Some(range) = &mut values.speed {
                ui.add(egui::DragValue::new(&mut range.min));
                ui.label("–");
                ui.add(egui::DragValue::new(&mut range.max).suffix(" mm/s"));
            }
        }
        Field::Wall => optional(ui, "Set", &mut values.wall, 40., " mm/s"),
        Field::Flow => number(ui, "", &mut tuning.flow_ratio, ""),
        Field::Volume => number(ui, "", &mut tuning.max_volumetric_mm3_s, " mm³/s"),
        Field::Cooling => number(ui, "", &mut tuning.cooling_percent, "%"),
        Field::K => optional(ui, "Set", &mut tuning.measured_k, 0.02, ""),
    }
}

const TEMPERATURES: [Field; 4] = [
    Field::Nozzle,
    Field::Bed,
    Field::FirstNozzle,
    Field::FirstBed,
];

impl Edit {
    fn fields(&mut self, ui: &mut Ui, group: &Group<'_>) {
        for field in Field::ALL {
            ui.push_id(field, |ui| {
                let row = ui.horizontal_wrapped(|ui| {
                    ui.add_sized(
                        [164., 35.],
                        egui::Label::new(skin::strong(field.label(), 17.)),
                    );
                    if !self.parent && !self.custom.contains(&field) {
                        ui.label(group.defaults.display(field));
                        ui.weak("Inherited");
                        if ui.button("Override").clicked() {
                            self.custom.insert(field);
                        }
                    } else {
                        control(ui, &mut self.values, field);
                        if !self.parent && ui.button("Reset to parent").clicked() {
                            self.custom.remove(&field);
                            self.values.copy_field(&group.defaults, field);
                        }
                    }
                });
                if self.guide.is_some_and(|step| TEMPERATURES[step] == field) {
                    ui.painter().rect_stroke(
                        row.response.rect.expand(3.),
                        4.,
                        Stroke::new(2., skin::ACTION),
                        egui::StrokeKind::Outside,
                    );
                    if !ui.clip_rect().contains_rect(row.response.rect) {
                        row.response.scroll_to_me(Some(Align::Center));
                    }
                }
                ui.separator();
            });
        }
    }

    fn edits(&self, group: &Group<'_>, f: &Filament) -> Vec<Filament> {
        if !self.parent {
            return vec![group.revise(f, &group.defaults, &self.values, self.custom.clone())];
        }
        group
            .colors
            .iter()
            .map(|color| {
                let inherited = group.resolve(color);
                group.revise(
                    color,
                    &self.values,
                    &Print::from_color(color),
                    inherited.custom,
                )
            })
            .collect()
    }

    fn preview(
        &self,
        ui: &mut Ui,
        group: &Group<'_>,
        f: &Filament,
        edits: &[Filament],
    ) -> Result<usize> {
        let previous = if self.parent {
            group.defaults.clone()
        } else {
            Print::from_color(f)
        };
        let changed = previous.changed(&self.values);
        for &field in &changed {
            ui.strong(format!(
                "{}   {} → {}",
                field.label(),
                previous.display(field),
                self.values.display(field)
            ));
        }
        let mut count = 0;
        for next in edits {
            let old = group
                .colors
                .iter()
                .copied()
                .find(|old| old.id == next.id)
                .context("Missing color")?;
            let before = Print::from_color(old);
            let after = Print::from_color(next);
            let changes = after.changed(&before);
            if !changes.is_empty() {
                count += 1;
            }
            ui.horizontal_wrapped(|ui| {
                swatch(ui, old);
                ui.strong(shade(old));
                if changes.is_empty() {
                    ui.weak(if self.parent {
                        "Custom settings retained"
                    } else {
                        "Update inheritance only"
                    });
                }
                for field in changes {
                    ui.label(format!(
                        "{}   {} → {}",
                        field.label(),
                        before.display(field),
                        after.display(field)
                    ));
                }
                if self.parent {
                    for field in group.resolve(old).custom.intersection(&changed) {
                        ui.weak(format!(
                            "{} · {} custom",
                            field.label(),
                            before.display(*field)
                        ));
                    }
                }
            });
            next.check()
                .with_context(|| format!("Check {}", next.name))?;
        }
        ui.weak("Saved projects and linked profiles keep their original revisions.");
        Ok(count)
    }
}

impl App {
    pub(super) fn inheritance_controls(&mut self, ui: &mut Ui, stock: &Stock, f: &Filament) {
        let group = Group::load(f, stock.palette().map(|(f, _)| f));
        let inheritance = group.resolve(f);
        let mut advance = false;
        if self.tutorial.temperature.is_some() && self.filaments.browser.edit.is_none() {
            let guide = ui.group(|ui| {
                ui.strong("Temperature guide · Choose a color");
                ui.label(format!("Selected · {}", f.name));
                ui.label("Select another spool above or choose Next to inspect this color.");
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Back").clicked() {
                        self.navigate(Panel::Assistant);
                    }
                    advance = ui.button("Next").clicked();
                    if ui.button("Exit").clicked() {
                        self.tutorial.temperature = None;
                    }
                });
            });
            if !ui.clip_rect().intersects(guide.response.rect) {
                guide.response.scroll_to_me(Some(Align::Center));
            }
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(skin::strong(
                format!(
                    "{}   ›   {}   ›   {}",
                    material(f),
                    manufacturer(f),
                    shade(f)
                ),
                19.,
            ));
            for (parent, label) in [(false, "Edit color settings"), (true, "Edit parent")] {
                let open = ui.button(label);
                if !parent && self.tutorial.temperature.is_some() {
                    ui.painter().rect_stroke(
                        open.rect.expand(2.),
                        4.,
                        Stroke::new(2., skin::ACTION),
                        egui::StrokeKind::Outside,
                    );
                }
                if open.clicked() || (!parent && advance) {
                    let guide = self.tutorial.temperature.filter(|_| !parent);
                    self.tutorial.temperature = None;
                    self.filaments.browser.edit = Some(Edit {
                        selected: f.id.clone(),
                        expected: stock.shelf.eligible.clone(),
                        parent,
                        values: if parent {
                            group.defaults.clone()
                        } else {
                            Print::from_color(f)
                        },
                        custom: inheritance.custom.clone(),
                        reviewing: false,
                        guide,
                    });
                }
            }
            if f.settings
                .as_ref()
                .is_some_and(|p| !p.claims.manufacturer.trim().is_empty())
                && ui.button("Add color").clicked()
            {
                let mut child = group.revise(f, &group.defaults, &group.defaults, BTreeSet::new());
                child.name.clear();
                child.id = Filament::GENERIC_ID.into();
                if let Some(p) = &mut child.settings {
                    p.labels.clear();
                    p.claims.color.clear();
                    p.claims.product.clear();
                    p.claims.lot.clear();
                }
                self.filaments.edit(child, None);
                self.filaments.wizard = wizard::Wizard::manual();
            }
        });
        if inheritance.custom.is_empty() {
            ui.weak("All print settings inherited");
        } else {
            ui.weak(format!(
                "Custom · {}. All other print settings inherited.",
                inheritance
                    .custom
                    .iter()
                    .map(|field| field.label())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        let Some(mut edit) = self.filaments.browser.edit.take() else {
            return;
        };
        if edit.selected != f.id || edit.expected != stock.shelf.eligible {
            return;
        }
        let mut close = false;
        let ctx = ui.ctx().clone();
        let modal = egui::Modal::new(egui::Id::new("color inheritance")).show(&ctx, |ui| {
            let size = ctx.screen_rect().size();
            ui.set_width((size.x - 60.).clamp(250., 760.));
            ui.heading(if edit.reviewing {
                "Review inherited changes"
            } else if edit.parent {
                "Edit parent profile"
            } else {
                "Edit color settings"
            });
            ui.label(if edit.parent {
                manufacturer(f)
            } else {
                f.name.clone()
            });
            let changed = if edit.parent {
                edit.values != group.defaults
            } else {
                edit.values != Print::from_color(f) || edit.custom != inheritance.custom
            };
            if let Some(step) = edit.guide {
                let target = TEMPERATURES[step].label();
                ui.strong(format!("Temperature guide · {} of 4 · {target}", step + 1));
                ui.label("Override unlocks an inherited value. Exit leaves this editor open.");
                ui.horizontal_wrapped(|ui| {
                    let back = ui.add_enabled(step > 0 || !changed, egui::Button::new("Back"));
                    let tip = "Review or cancel your edits before changing color";
                    if back.on_disabled_hover_text(tip).clicked() {
                        if step == 0 {
                            close = true;
                            self.tutorial.temperature = Some(0);
                        } else {
                            edit.guide = Some(step - 1);
                        }
                    }
                    if ui
                        .button(if step + 1 == TEMPERATURES.len() {
                            "Finish"
                        } else {
                            "Next"
                        })
                        .clicked()
                    {
                        edit.guide = (step + 1 < TEMPERATURES.len()).then_some(step + 1);
                    }
                    if ui.button("Exit").clicked() {
                        edit.guide = None;
                    }
                    if !changed && ui.button("Draft request in chat").clicked() {
                        self.draft_temperature_request(&f.name, target);
                        close = true;
                    }
                });
            }
            ui.separator();
            let mut apply = None;
            egui::ScrollArea::vertical()
                .max_height((size.y - if edit.guide.is_some() { 405. } else { 248. }).max(90.))
                .show(ui, |ui| {
                    if edit.reviewing {
                        let edits = edit.edits(&group, f);
                        match edit.preview(ui, &group, f, &edits) {
                            Ok(count) => apply = Some((count, edits)),
                            Err(e) => {
                                ui.colored_label(ui.visuals().error_fg_color, format!("{e:#}"));
                            }
                        }
                    } else {
                        edit.fields(ui, &group);
                    }
                });
            ui.horizontal_wrapped(|ui| {
                if ui.button("Cancel").clicked() {
                    close = true;
                }
                if edit.reviewing {
                    if ui.button("Back").clicked() {
                        edit.reviewing = false;
                    }
                    if let Some((count, edits)) = apply {
                        let label = if count == 0 {
                            "Save inheritance".to_owned()
                        } else if count == 1 {
                            "Apply to 1 color".to_owned()
                        } else {
                            format!("Apply to {count} colors")
                        };
                        if skin::action(ui, &label, "check", 0., 42., true).clicked() {
                            let expected = edit.expected.clone();
                            let selected = edit.selected.clone();
                            self.library_job("Apply reviewed color settings", move |b| {
                                let id = b.save_colors(&expected, edits, &selected)?;
                                Ok(Notice {
                                    saved: Some(Saved::Profile(id)),
                                    ..note("Color settings saved")
                                })
                            });
                            close = true;
                        }
                    }
                } else {
                    if ui
                        .add_enabled(changed, egui::Button::new("Review changes"))
                        .clicked()
                    {
                        edit.guide = None;
                        edit.reviewing = true;
                    }
                }
            });
        });
        if !close && !modal.should_close() {
            self.filaments.browser.edit = Some(edit);
        }
    }
}

// Capture the original defaults before a legacy color is edited for the
// first time. Never infer a new shared setting from an ordinary color edit.
pub(in crate::desktop::filaments) fn prepare_color(stock: &Stock, f: &mut Filament) {
    let group = Group::load(f, stock.palette().map(|(color, _)| color));
    let Inheritance { defaults, custom } = group.resolve(f);
    if let Some(p) = &mut f.settings {
        if !p.claims.manufacturer.trim().is_empty() || p.inheritance.is_some() {
            p.inheritance = Some(Box::new(Inheritance { defaults, custom }));
        }
    }
}
