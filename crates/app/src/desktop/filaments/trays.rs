//! The user's local record of the printer’s four tray assignments. No device access or project edits.
use super::*;
use anyhow::ensure;
use layerwork_storage::{PrinterRevision, SlotAssignment};

type Trays = [Option<String>; 4];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Plan {
    trays: Trays,
    external: Option<String>,
    confirmed: Option<String>,
    legacy: bool,
}

impl Plan {
    pub(super) fn contains(&self, revision: &str) -> bool {
        self.external.as_deref() == Some(revision)
            || self.trays.iter().flatten().any(|id| id == revision)
    }

    fn read(b: MaterialStore<'_>, name: &str) -> Result<Self> {
        let mut plan = Self::default();
        let slots = if let Some(saved) = b.lib.slot_confirmation(name)? {
            plan.confirmed = Some(saved.confirmed_at);
            saved.slots
        } else if b.lib.slot_plan(name)?.is_some() {
            plan.legacy = true;
            b.legacy_assignments(name)?
        } else {
            return Ok(plan);
        };
        for slot in slots {
            let id = Some(slot.profile_revision_id);
            match slot.slot {
                Some(n @ 1..=4) => plan.trays[usize::from(n - 1)] = id,
                None => plan.external = id,
                _ => anyhow::bail!("Unknown tray on {name}"),
            }
        }
        Ok(plan)
    }

    fn draft(&self) -> Draft {
        Draft {
            base: self.clone(),
            trays: self.trays.clone(),
        }
    }
}

// A broken tray record should affect only this printer in the tray editor.
pub(super) fn read(b: MaterialStore<'_>) -> BTreeMap<&'static str, Result<Plan>> {
    Printer::ALL
        .iter()
        .map(printer_name)
        .map(|name| (name, Plan::read(b, name)))
        .collect()
}

fn fits(f: &Filament, printer: Printer) -> bool {
    // Tray contents are independent of any particular design or wall speed.
    f.settings
        .as_ref()
        .and_then(|s| s.printer)
        .is_none_or(|p| p == printer)
}

#[derive(Clone)]
struct Draft {
    base: Plan,
    trays: Trays,
}

impl Draft {
    fn assignments(&self, stock: &Stock, printer: Printer) -> Result<Vec<SlotAssignment>> {
        let name = printer_name(&printer);
        let prior = stock.trays[name].as_ref().map_err(|e| anyhow!("{e:#}"))?;
        ensure!(
            &self.base == prior,
            "The {name} plan changed. Reload the trays before saving."
        );
        let mut assignments = vec![];
        for (i, tray) in self.trays.iter().enumerate() {
            let Some(id) = tray else { continue };
            let n = i + 1;
            let f = stock.profile(id)
                .filter(|f| f.id == *id && stock.is_available(id) && fits(f, printer))
                .with_context(|| format!("Tray {n} needs an available revision for {name}. Choose another spool or Empty."))?;
            ensure!(
                !self.trays[..i].contains(tray),
                "Tray {n} repeats a spool. Use each revision once."
            );
            assignments.push(SlotAssignment {
                slot: Some(n as u8),
                profile_revision_id: id.clone(),
                color: f.color.clone(),
            });
        }
        Ok(assignments)
    }

    fn save(&self, b: MaterialStore<'_>, printer: Printer, hardware: Hardware) -> Result<Notice> {
        // Re-read on the worker so an old draft cannot revive an out-of-stock
        // spool or overwrite a more recent Studio confirmation.
        let slots = self.assignments(&Stock::load(b)?, printer)?;
        let name = printer_name(&printer);
        let text = if slots.is_empty() {
            b.lib.clear_slot_plan(name)?;
            format!("Cleared the saved plan for {name}")
        } else {
            let configured = PrinterRevision::configured(name, hardware)?;
            b.lib.save_printer_revision(&configured)?;
            b.lib.confirm_slots(&configured.revision_id, &slots)?;
            format!("Saved the trays for {name}")
        };
        Ok(Notice {
            saved: Some(Saved::Trays(printer)),
            ..note(text)
        })
    }
}

#[derive(Default)]
pub(super) struct State {
    printer: Option<Printer>,
    drafts: BTreeMap<&'static str, Draft>,
}

impl State {
    pub(super) fn saved(&mut self, printer: Printer) {
        self.drafts.remove(printer_name(&printer));
    }

    fn show(
        &mut self,
        ui: &mut egui::Ui,
        stock: &Stock,
        active: Printer,
    ) -> Option<(Printer, Draft)> {
        let printer = self.printer.get_or_insert(active);
        ui.horizontal(|ui| {
            ui.strong("Printer");
            printer_picker(ui, printer);
        });
        let printer = *printer;
        if Slicer::for_printer(printer) == Slicer::PrusaSlicer {
            ui.label("PrusaSlicer uses extruder numbers in project order. Review the filament list when exporting.");
            return None;
        }
        let name = printer_name(&printer);
        let plan = match &stock.trays[name] {
            Ok(plan) => plan,
            Err(e) => {
                ui.colored_label(
                    Color32::DARK_RED,
                    format!("Could not read {name} trays · {e:#}"),
                );
                return None;
            }
        };
        if let Some(t) = &plan.confirmed {
            let utc = t
                .split('.')
                .next()
                .unwrap_or(t)
                .trim_end_matches('Z')
                .replace('T', " ");
            ui.label(format!("Last confirmed · {utc} UTC"));
        } else if plan.legacy {
            ui.label(
                "Earlier plan · Only recognized trays are shown. Check each tray before saving.",
            );
        } else {
            ui.label("No saved plan for this printer.");
        }
        if let Some(id) = &plan.external {
            ui.horizontal_wrapped(|ui| {
                ui.strong("External spool");
                if let Some(f) = stock.profile(id) {
                    swatch(ui, f);
                    ui.label(caption(f, stock.stock_label(id)));
                }
            });
            ui.label("Saving trays replaces the external spool plan. Select an external spool in Studio.");
        }
        ui.label("Record the loaded spools manually. Layerwork does not connect to the printer.");
        let mut draft = self.drafts.remove(name).unwrap_or_else(|| plan.draft());
        let columns = if ui.available_width() >= 740. { 2 } else { 1 };
        for (row, group) in draft.trays.chunks_mut(columns).enumerate() {
            ui.columns(columns, |cols| {
                for (col, (ui, selected)) in cols.iter_mut().zip(group).enumerate() {
                    picker(ui, stock, printer, row * columns + col + 1, selected);
                }
            });
        }
        let valid = draft.assignments(stock, printer);
        if let Err(e) = &valid {
            ui.colored_label(Color32::DARK_RED, e.to_string());
        }
        let mut save = None;
        let mut reload = false;
        ui.horizontal_wrapped(|ui| {
            let empty = draft.trays.iter().all(Option::is_none);
            let clearing = empty && (plan.legacy || plan.confirmed.is_some());
            let can_save = valid.is_ok() && (!empty || clearing);
            let label = if clearing {
                "Clear saved plan"
            } else {
                "Confirm trays"
            };
            if ui.add_enabled(can_save, egui::Button::new(label)).clicked() {
                save = Some((printer, draft.clone()));
            }
            if !empty && ui.button("Empty all trays").clicked() {
                draft.trays = Default::default();
            }
            if draft.trays != plan.trays || draft.base != *plan {
                reload = ui.button("Reload trays").clicked();
            }
        });
        if !reload && (draft.trays != plan.trays || draft.base != *plan) {
            ui.weak("Unsaved tray changes");
            self.drafts.insert(name, draft);
        }
        save
    }
}

fn caption(f: &Filament, label: Option<&str>) -> String {
    let mut text = format!("{} · {} · {}", f.name, f.color, short(&f.id));
    if let Some(label) = label {
        text.push_str(&format!(" · {label}"));
    }
    text
}

fn picker(
    ui: &mut egui::Ui,
    stock: &Stock,
    printer: Printer,
    n: usize,
    selected: &mut Option<String>,
) {
    ui.horizontal(|ui| {
        let label = ui.strong(format!("Tray {n}"));
        let caption_text = match selected {
            Some(id) => match stock.profile(id) {
                Some(f) => {
                    swatch(ui, f);
                    caption(f, stock.stock_label(id))
                }
                None => format!("Unknown revision · {}", short(id)),
            },
            None => "Empty".to_owned(),
        };
        egui::ComboBox::from_id_salt(("tray", printer_name(&printer), n))
            .width(ui.available_width().min(350.))
            .wrap()
            .selected_text(caption_text)
            .show_ui(ui, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                ui.selectable_value(selected, None, "Empty");
                for (f, spool) in stock.palette().filter(|(f, _)| fits(f, printer)) {
                    ui.horizontal(|ui| {
                        swatch(ui, f);
                        let label = spool.spool_label.trim();
                        ui.selectable_value(
                            selected,
                            Some(f.id.clone()),
                            caption(f, (!label.is_empty()).then_some(label)),
                        );
                    });
                }
            })
            .response
            .labelled_by(label.id);
    });
}

impl App {
    pub(super) fn tray_editor(&mut self, ui: &mut egui::Ui, v: &LibraryView<'_>) {
        egui::CollapsingHeader::new("Filament trays")
            .default_open(false)
            .show(ui, |ui| {
                if let Some((printer, draft)) = self.filaments.trays.show(ui, v.stock, v.printer) {
                    let hardware = v.hardware.get(printer);
                    self.library_job("Save printer trays", move |b| {
                        draft.save(b, printer, hardware)
                    });
                }
            });
    }
}

#[cfg(test)]
mod tests;
