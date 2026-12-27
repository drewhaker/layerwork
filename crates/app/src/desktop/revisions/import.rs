//! Edits affect a disposable preview. Source names and settings are immutable.
use super::*;
use crate::materials::Process;
use std::collections::BTreeSet;

impl Preview {
    pub(super) fn import_ui(&mut self, ui: &mut egui::Ui, view: &View) -> Result<()> {
        let Some(mapping) = self.review.import.as_ref() else {
            return Ok(());
        };
        let design = self.design();
        let source = &mapping.source;
        let mut plate = design.plate();
        if design.count() > 1 {
            egui::ComboBox::from_id_salt("Review plate")
                .selected_text(format!("Plate {plate}"))
                .show_ui(ui, |ui| {
                    for (i, scene) in design.plates().enumerate() {
                        let count = scene
                            .parts
                            .iter()
                            .filter(|part| mapping.parts.contains(&part.id))
                            .count();
                        ui.selectable_value(
                            &mut plate,
                            i + 1,
                            format!("Plate {} · {count} incoming", i + 1),
                        );
                    }
                });
            if plate != design.plate() {
                return self.show_plate(plate);
            }
        }
        let profiles = design
            .scene
            .parts
            .iter()
            .filter(|p| mapping.parts.contains(&p.id))
            .map(|p| p.material.clone())
            .collect::<BTreeSet<_>>();
        if profiles.is_empty() {
            ui.weak("Existing plate · choose a plate with incoming parts to edit mappings.");
            return Ok(());
        }
        let mut printer = design.scene.printer;
        let mut process = design.effective_process();
        let mut swap = None;
        ui.strong("Source → Proposed mapping");
        let materials = profiles
            .iter()
            .map(|id| design.profiles[id].name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        for (label, old, new) in [
            ("Printer", source.printer.as_str(), printer_name(&printer)),
            ("Filament", source.filament.as_str(), materials.as_str()),
            ("Process", source.process.as_str(), process.name.as_str()),
        ] {
            let old = if old.is_empty() { "Unspecified" } else { old };
            ui.label(format!("{label} · {old} → {new}"));
        }
        ui.collapsing("Edit settings", |ui| {
            ui.label("Printer applies to this plate. Process applies to every plate.");
            egui::ComboBox::from_id_salt("import printer")
                .selected_text(printer_name(&printer))
                .show_ui(ui, |ui| {
                    for value in Printer::ALL {
                        ui.selectable_value(&mut printer, value, printer_name(&value));
                    }
                });
            let hardware = design.hardware.get(printer);
            if process.validate_for(hardware).is_err() && printer != design.scene.printer {
                process = Process::template(hardware);
            }
            egui::ComboBox::from_id_salt("import process")
                .selected_text(&process.name)
                .show_ui(ui, |ui| {
                    let template = Process::template(hardware);
                    for value in std::iter::once(&template)
                        .chain(&view.stock.processes)
                        .chain(view.design.process.iter())
                    {
                        if value.validate_for(hardware).is_ok() {
                            ui.selectable_value(&mut process, value.clone(), &value.name);
                        }
                    }
                });
            ui.label("Filament applies only to incoming parts of this color on this plate.");
            for id in &profiles {
                let current = &design.profiles[id];
                egui::ComboBox::from_id_salt(("incoming material", id))
                    .selected_text(format!("{} · {}", current.name, current.color))
                    .show_ui(ui, |ui| {
                        let mut seen = BTreeSet::new();
                        for choice in design
                            .profiles
                            .values()
                            .chain(view.stock.palette().map(|(profile, _)| profile))
                        {
                            if !seen.insert(&choice.id) {
                                continue;
                            }
                            if ui
                                .selectable_label(
                                    choice.id == *id,
                                    format!("{} · {}", choice.name, choice.color),
                                )
                                .clicked()
                            {
                                swap = Some((id.clone(), choice.clone()));
                            }
                        }
                    });
            }
        });
        if printer != design.scene.printer
            || process != design.effective_process()
            || swap.is_some()
        {
            let mut candidate = design.clone();
            candidate.scene.printer = printer;
            if let Some((old, profile)) = &swap {
                profile.check()?;
                profile.compatible(printer, &process)?;
                for part in &mut candidate.scene.parts {
                    if part.material == *old && mapping.parts.contains(&part.id) {
                        part.material.clone_from(&profile.id);
                    }
                }
                candidate
                    .profiles
                    .insert(profile.id.clone(), profile.clone());
            }
            if process != design.effective_process() {
                candidate.use_process(process)?;
            }
            candidate.validate()?;
            let (objects, errors) = checked_objects(&candidate)?;
            let mut issues = Vec::new();
            for (i, scene) in candidate.plates().enumerate() {
                if scene.parts.iter().any(|p| mapping.parts.contains(&p.id)) {
                    issues.extend(
                        candidate
                            .check_plate(scene)
                            .errors
                            .into_iter()
                            .map(|e| format!("Plate {} · {e}", i + 1)),
                    );
                }
            }
            if let Some((_, profile)) = swap {
                if !self.review.next.profiles.contains_key(&profile.id) {
                    self.review.require_stock([profile.id]);
                }
            }
            self.objects = objects;
            self.errors = errors;
            self.all_errors = issues;
            self.changes = compare::revisions(&view.design, &candidate);
            self.review.next = candidate;
        }
        Ok(())
    }
}
