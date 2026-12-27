//! The machine library can be edited even without an open project. Selecting an
//! instance for an existing project is a separate, undoable draft edit.
use super::*;
use crate::document::printers::{Feed, Instance, Library};
use crate::skin::{action, strong};
use egui::Ui;
use layerwork_domain::{Brand, BuildSurface, Nozzle};

#[derive(Default)]
pub(super) struct Editor {
    query: String,
    draft: Option<Instance>,
    retiring: Option<String>,
    adding: bool,
}

enum Change {
    Save(Instance),
    Default(String),
    Retire(String),
    Reload,
    Use(Instance),
}

fn description(m: &Instance) -> String {
    format!(
        "{} {} · {} mm nozzle · {} · {}",
        m.model.brand().label(),
        m.model.studio_name(),
        m.hardware.nozzle.mm(),
        m.hardware.surface.label(),
        m.feed.label()
    )
}

fn edit(ui: &mut Ui, m: &mut Instance) {
    ui.label(strong(
        format!("{} {}", m.model.brand().label(), m.model.studio_name()),
        22.,
    ));
    ui.horizontal_wrapped(|ui| {
        ui.label("Name");
        ui.add(
            egui::TextEdit::singleline(&mut m.name)
                .char_limit(80)
                .desired_width(300.),
        );
    });
    ui.horizontal_wrapped(|ui| {
        egui::ComboBox::from_id_salt("machine nozzle")
            .selected_text(format!("{} mm nozzle", m.hardware.nozzle.mm()))
            .show_ui(ui, |ui| {
                for n in Nozzle::ALL {
                    if m.model.supports_nozzle(n) {
                        ui.selectable_value(
                            &mut m.hardware.nozzle,
                            n,
                            format!("{} mm nozzle", n.mm()),
                        );
                    }
                }
            });
        egui::ComboBox::from_id_salt("machine surface")
            .selected_text(m.hardware.surface.label())
            .show_ui(ui, |ui| {
                for s in BuildSurface::ALL {
                    if s.supports(m.model) {
                        ui.selectable_value(&mut m.hardware.surface, s, s.label());
                    }
                }
            });
        egui::ComboBox::from_id_salt("machine material system")
            .selected_text(m.feed.label())
            .show_ui(ui, |ui| {
                for &feed in Feed::options(m.model) {
                    ui.selectable_value(&mut m.feed, feed, feed.label());
                }
            });
    });
    ui.collapsing("Advanced", |ui| {
        let [w, d, h] = m.rectangular_volume_mm;
        ui.label(format!(
            "Rectangular plate · {w} × {d} mm · {h} mm printable height"
        ));
        if let Some([x, y]) = m.excluded_corner_mm {
            ui.label(format!("Lower left exclusion · {x} × {y} mm"));
        } else {
            ui.weak("No corner exclusions");
        }
        ui.label(format!("Compatible slicers · {}", m.slicers.join(", ")));
        ui.weak(format!("Printer ID · {}", m.id));
    });
}

impl Editor {
    fn draw(
        &mut self,
        ui: &mut Ui,
        defaults: &preferences::Defaults,
        view: Option<&View>,
    ) -> Option<Change> {
        let library = &defaults.machines;
        let mut change = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(strong("Physical printers", 26.));
            if action(ui, "Add printer", "plus", 170., 44., true).clicked() {
                self.adding = true;
                self.draft = None;
                self.query.clear();
            }
            if ui.button("Reload library").clicked() {
                change = Some(Change::Reload);
            }
        });
        if self.adding {
            ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text("Search manufacturers and models…")
                    .desired_width(390.),
            );
            let query = self.query.trim().to_lowercase();
            for brand in Brand::ALL {
                let models: Vec<_> = Printer::ALL
                    .into_iter()
                    .filter(|m| {
                        m.brand() == brand
                            && format!("{} {}", brand.label(), m.studio_name())
                                .to_lowercase()
                                .contains(&query)
                    })
                    .collect();
                if !models.is_empty() {
                    egui::CollapsingHeader::new(brand.label())
                        .open((!query.is_empty()).then_some(true))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                for model in models {
                                    if ui.button(model.studio_name()).clicked() {
                                        self.draft = Some(Instance::new(
                                            model,
                                            defaults.hardware.get(model),
                                        ));
                                        self.adding = false;
                                    }
                                }
                            });
                        });
                }
            }
            if ui.button("Cancel").clicked() {
                self.adding = false;
            }
        } else if let Some(draft) = &mut self.draft {
            edit(ui, draft);
            let mut cancel = false;
            ui.horizontal_wrapped(|ui| {
                if action(ui, "Save printer", "check", 180., 44., true).clicked() {
                    draft.name = draft.name.trim().to_owned();
                    change = Some(Change::Save(draft.clone()));
                }
                cancel = ui.button("Cancel").clicked();
            });
            if cancel {
                self.draft = None;
            }
        } else {
            if library.entries.len() == library.retired.len() {
                ui.weak(
                    "Add a printer to save its nozzle, surface and material system separately.",
                );
            }
            for instance in library
                .entries
                .values()
                .filter(|m| library.active(&m.id).is_some())
            {
                ui.push_id(&instance.id, |ui| {
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(strong(&instance.name, 21.));
                        if library.preferred.as_ref() == Some(&instance.id) {
                            ui.colored_label(ACTION, "Default");
                        }
                        if view.is_some_and(|v| {
                            v.design.scene.printer == instance.model
                                && v.design.instances.get(&instance.model) == Some(instance)
                        }) {
                            ui.colored_label(ACTION, "In use");
                        }
                    });
                    ui.label(description(instance));
                    ui.horizontal_wrapped(|ui| {
                        if view.is_some_and(|v| !v.readonly)
                            && ui.button("Use on all plates").clicked()
                        {
                            change = Some(Change::Use(instance.clone()));
                        }
                        if library.preferred.as_ref() != Some(&instance.id)
                            && ui.button("Make default").clicked()
                        {
                            change = Some(Change::Default(instance.id.clone()));
                        }
                        if ui.button("Edit").clicked() {
                            self.draft = Some(instance.clone());
                        }
                        if ui.button("Duplicate").clicked() {
                            self.draft = Some(instance.duplicate());
                        }
                        if ui.button("Retire").clicked() {
                            self.retiring = Some(instance.id.clone());
                        }
                    });
                    if self.retiring.as_ref() == Some(&instance.id) {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                "Remove from active printers? Saved projects keep their settings.",
                            );
                            if ui.button("Confirm retirement").clicked() {
                                change = Some(Change::Retire(instance.id.clone()));
                            }
                            if ui.button("Keep printer").clicked() {
                                self.retiring = None;
                            }
                        });
                    }
                });
            }
        }
        ui.separator();
        change
    }
}

impl App {
    pub(super) fn physical_printers(&mut self, ui: &mut Ui) {
        let Some(change) = self
            .printer_editor
            .draw(ui, &self.defaults, self.view.as_deref())
        else {
            return;
        };
        if let Err(e) = self.machine_change(change) {
            self.status = e.to_string();
            self.error = true;
        } else {
            self.printer_editor = Editor::default();
        }
    }

    fn machine_change(&mut self, change: Change) -> Result<()> {
        let reload = matches!(change, Change::Reload);
        let mut next = self.defaults.clone();
        let machines: &mut Library = &mut next.machines;
        match change {
            Change::Save(instance) => machines.put(instance)?,
            Change::Default(id) => machines.preferred = Some(id),
            Change::Retire(id) => machines.retire(&id),
            Change::Reload => next = preferences::Defaults::load()?,
            Change::Use(instance) => {
                anyhow::ensure!(
                    self.preview.is_none() && self.model_state.past.is_none(),
                    "Return to the current draft before changing printers"
                );
                self.act("Change printer",move|b|{
                    let latest=preferences::Defaults::load()?;
                    anyhow::ensure!(latest.machines.active(&instance.id)==Some(&instance),
                        "Printer settings changed. Reload the library and choose the printer again.");
                    let mut design=b.design.clone();
                    design.select_instance(instance)?;
                    b.draft(design)?;
                    Ok(Notice{destination:Some(Panel::Model),..note("Printer applied to all plates")})
                });
                return Ok(());
            }
        }
        if !reload {
            next.save(&self.defaults)?;
        }
        self.setup.printer = next.printer;
        self.settings.printer = next.printer;
        self.settings.hardware = next.hardware;
        self.settings.machines.clone_from(&next.machines);
        self.defaults = next;
        self.status = "Printer library updated".into();
        self.error = false;
        Ok(())
    }
}
