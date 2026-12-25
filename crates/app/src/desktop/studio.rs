use super::*;
use crate::workbench::{printer_name, ExportGate, ExportMode};
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{fs, io::Write, path::PathBuf, process::Command};

fn preference_path() -> Result<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))
        .context("Set HOME or XDG_CONFIG_HOME")?;
    Ok(base.join("layerwork/studio-path"))
}
pub(super) fn preferred_executable() -> String {
    std::env::var("LAYERWORK_STUDIO")
        .ok()
        .or_else(|| fs::read_to_string(preference_path().ok()?).ok())
        .unwrap_or_else(|| "bambu-studio".into())
}
fn save_preference(value: &str) -> Result<()> {
    anyhow::ensure!(
        !value.trim().is_empty() && !value.contains(['\n', '\r']),
        "Enter the executable name or path"
    );
    let path = preference_path()?;
    fs::create_dir_all(path.parent().context("No configuration directory")?)?;
    let temp = path.with_extension(uuid::Uuid::new_v4().to_string());
    let mut file = fs::File::create_new(&temp)?;
    file.write_all(value.as_bytes())?;
    file.sync_all()?;
    fs::rename(temp, path)?;
    Ok(())
}

pub(super) struct Entry {
    id: String,
    path: String,
    state: String,
    label: String,
}

#[derive(serde::Deserialize)]
struct Selection {
    plate: Option<usize>,
    plates: Option<Vec<usize>>,
    printer: Option<Printer>,
}

impl From<layerwork_storage::ExportRecord> for Entry {
    fn from(r: layerwork_storage::ExportRecord) -> Self {
        let mut label = format!("Checkpoint {}", filaments::short(&r.revision));
        if let Ok(meta) = serde_json::from_slice::<Selection>(&r.manifest) {
            let numbers = meta.plates.unwrap_or_else(|| vec![meta.plate.unwrap_or(1)]);
            label.push_str(if numbers.len() == 1 {
                " · Plate "
            } else {
                " · Plates "
            });
            label.push_str(
                &numbers
                    .iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
            );
            if let Some(printer) = meta.printer {
                label.push_str(" · ");
                label.push_str(printer_name(&printer));
            }
        }
        Self {
            id: r.id,
            path: r.path.display().to_string(),
            state: r.state,
            label,
        }
    }
}

#[derive(Default)]
struct Recalled {
    slots: Slots,
    confirmed: Option<(String, String)>,
    legacy: bool,
}

impl Recalled {
    fn read(b: &Bench, printer: Printer) -> Result<Self> {
        let name = printer_name(&printer);
        let (bindings, confirmed, legacy) = match b.lib.slot_confirmation(name)? {
            Some(plan) => (
                plan.slots,
                Some((plan.confirmed_at, plan.printer_revision_id)),
                false,
            ),
            None if b.lib.slot_plan(name)?.is_some() => (b.legacy_assignments(name)?, None, true),
            _ => return Ok(Self::default()),
        };
        Ok(Self {
            slots: bindings
                .into_iter()
                .map(|s| (s.profile_revision_id, s.slot))
                .collect(),
            confirmed,
            legacy,
        })
    }
    fn show(&self, ui: &mut egui::Ui, stock: &filaments::Stock) {
        let Some((stamp, revision)) = &self.confirmed else {
            if self.legacy {
                ui.label("Older tray plan · Only unambiguous known slots were recalled. Check each assignment.");
            } else {
                ui.label("No saved plan for this printer. Choose your current spool or slots.");
            }
            return;
        };
        let when = stamp.split('.').next().unwrap_or(stamp).replace('T', " ");
        ui.collapsing(format!("Local tray plan · {when} UTC"), |ui| {
            ui.label(format!(
                "{revision} · Confirm what is physically loaded in Studio."
            ));
            ui.spacing_mut().interact_size.y = 22.;
            let external = self.slots.values().any(Option::is_none);
            for slot in if external { 0..=0 } else { 1..=4 } {
                let binding = (slot != 0).then_some(slot);
                let id = self
                    .slots
                    .iter()
                    .find_map(|(id, n)| (*n == binding).then_some(id));
                ui.horizontal_wrapped(|ui| {
                    ui.label(slot_label(binding));
                    if let Some(id) = id {
                        if let Some(profile) = stock.profile(id) {
                            filaments::swatch(ui, profile);
                            ui.label(format!("{} · {}", profile.name, profile.color));
                        }
                        ui.weak(filaments::short(id));
                    } else {
                        ui.weak("Empty");
                    }
                });
            }
        });
    }
}

pub(super) struct Handoff {
    rev: String,
    draft: Option<crate::review::Base>,
    previews: Vec<Vec<Object>>,
    design: Design,
    slots: Slots,
    selected: BTreeSet<usize>,
    printer: Printer,
    plans: [Slots; 2],
    saved: [Recalled; 2],
    fit: Vec<[layerwork_domain::Fit; 2]>,
}
impl Handoff {
    // Opening Studio is a read operation, including for unsaved edits. The
    // private Git ref for a draft is created only on explicit confirmation.
    fn current(b: &Bench, cancel: &AtomicBool) -> Result<Self> {
        b.writable()?;
        let rev = b.project.head()?;
        if b.project.draft()?.is_some() {
            let mut review = Self::new(b, rev, b.design.clone(), cancel)?;
            review.draft = Some(b.base()?);
            Ok(review)
        } else {
            // Resolve and read the same pinned checkpoint that will be exported.
            let mut design = Design::read_supported(&b.project.scene(&rev)?)?;
            if b.design.plate() <= design.count() {
                design.select(b.design.plate())?;
            }
            Self::new(b, rev, design, cancel)
        }
    }

    fn export_revision(
        b: &Bench,
        rev: String,
        draft: Option<crate::review::Base>,
    ) -> Result<String> {
        if let Some(base) = draft {
            anyhow::ensure!(
                b.base()? == base,
                "The working draft changed. Open a fresh review before exporting."
            );
            b.project.snapshot(&b.design.bytes()?)
        } else {
            Ok(rev)
        }
    }
    fn new(b: &Bench, rev: String, mut design: Design, cancel: &AtomicBool) -> Result<Self> {
        let saved = [
            Recalled::read(b, Printer::A1)?,
            Recalled::read(b, Printer::A1Mini)?,
        ];
        let mut fit = Vec::new();
        let mut previews = Vec::new();
        let active = design.plate();
        for n in 1..=design.count() {
            anyhow::ensure!(!cancel.load(Ordering::Acquire), "Canceled");
            design.select(n)?;
            previews.push(revisions::checked_objects(&design)?.0);
            let original = design.scene.printer;
            fit.push([Printer::A1, Printer::A1Mini].map(|p| {
                design.scene.printer = p;
                design.fit()
            }));
            design.scene.printer = original;
        }
        design.select(active)?;
        let available = design.nonempty_plates();
        let selected = if available.len() <= 36 {
            available.into_iter().collect()
        } else if available.contains(&active) {
            BTreeSet::from([active])
        } else {
            available.into_iter().take(1).collect()
        };
        let mut h = Self {
            selected,
            previews,
            draft: None,
            rev,
            printer: design.scene.printer,
            design,
            fit,
            slots: Slots::new(),
            plans: saved.each_ref().map(|s| s.slots.clone()),
            saved,
        };
        h.restore_slots();
        Ok(h)
    }
    pub(super) fn printer(&self) -> Printer {
        self.printer
    }

    pub(super) fn set_printer(&mut self, printer: Printer) {
        if self.printer != printer {
            let previous = self.index();
            self.plans[previous].extend(self.slots.clone());
            self.printer = printer;
            self.restore_slots();
        }
    }

    fn index(&self) -> usize {
        usize::from(self.printer == Printer::A1Mini)
    }
    fn numbers(&self) -> Vec<usize> {
        self.selected.iter().copied().collect()
    }

    fn restore_slots(&mut self) {
        let numbers = self.numbers();
        let ids = self.design.selected_materials(&numbers).unwrap_or_default();
        let plan = &self.plans[self.index()];
        self.slots = ids
            .into_iter()
            .map(|id| {
                let slot = plan.get(&id).copied().flatten();
                (id, slot)
            })
            .collect();
    }

    fn review(&mut self, ui: &mut egui::Ui, exe: &str, stock: &filaments::Stock) -> bool {
        let previous = self.index();
        let selection = self.selected.clone();
        ui.horizontal_wrapped(|ui| {
            ui.heading("Review Studio project");
            ui.strong(format!("Checkpoint {}", filaments::short(&self.rev)));
            ui.label("Printer for all selected plates");
            printer_picker(ui, &mut self.printer);
            ui.label("0.4 mm nozzle · Textured PEI");
            ui.label(format!("Open with {exe}"));
        });
        let mut fits = false;
        let mut valid = false;
        filaments::two_cards(ui, |ui, right| {
            if right {
                if previous != self.index() || self.selected != selection {
                    // Keep unsaved assignments while changing the plate subset or printer.
                    self.plans[previous].extend(self.slots.clone());
                    self.restore_slots();
                }
                valid = self.materials_ui(ui, stock);
            } else {
                fits = self.plates_ui(ui);
            }
        });
        ui.horizontal_wrapped(|ui| {
            let count = self.selected.len();
            let unit = if count == 1 { "plate" } else { "plates" };
            ui.strong(format!("{count} {unit} selected · One editable 3MF"));
            ui.label("Confirm tray loading and sliced clearances in Studio. Opening a file never starts a print.");
        });
        fits && valid
    }

    fn plates_ui(&mut self, ui: &mut egui::Ui) -> bool {
        ui.heading("Build plates");
        let available = self.design.nonempty_plates();
        let active = self.design.plate();
        if self.design.count() > 1 {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        available.len() <= 36,
                        egui::Button::new("All nonempty plates"),
                    )
                    .clicked()
                {
                    self.selected = available.iter().copied().collect();
                }
                if ui
                    .add_enabled(
                        available.contains(&active),
                        egui::Button::new(format!("Only plate {active}")),
                    )
                    .clicked()
                {
                    self.selected = BTreeSet::from([active]);
                }
                if ui.button("Clear").clicked() {
                    self.selected.clear();
                }
            });
            ui.label("Select up to 36 plates. Studio numbers them in project order.");
        }
        let mut valid = true;
        let mut warnings: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (index, scene) in self.design.plates().enumerate() {
            let number = index + 1;
            let count = scene.parts.len();
            if count == 0 {
                ui.label(format!("Plate {number} · Empty"));
                continue;
            }
            let fit = &self.fit[index][self.index()];
            let mut include = self.selected.contains(&number);
            let title = if count == 1 {
                format!("Plate {number} · {}", scene.parts[0].name)
            } else {
                format!("Plate {number} · {count} parts")
            };
            let [w, d, h] = std::array::from_fn(|i| fit.max[i] - fit.min[i]);
            ui.horizontal_wrapped(|ui| {
                if ui.checkbox(&mut include, title).changed() {
                    if include {
                        self.selected.insert(number);
                    } else {
                        self.selected.remove(&number);
                    }
                }
                ui.label(format!("{w:.2} × {d:.2} × {h:.2} mm"));
                if include && fit.errors.is_empty() {
                    ui.colored_label(TEAL, "Fits");
                }
            });
            if !include {
                continue;
            }
            if scene.printer != self.printer {
                ui.label(format!(
                    "Plate {number} was saved for {}. This override only applies to the 3MF.",
                    printer_name(&scene.printer)
                ));
            }
            for e in &fit.errors {
                valid = false;
                ui.colored_label(Color32::DARK_RED, format!("Plate {number} · {e}"));
            }
            for w in &fit.warnings {
                warnings.entry(w).or_default().push(number);
            }
        }
        for (w, affected) in warnings {
            if affected.len() == self.selected.len() {
                ui.label(w);
            } else {
                let plates = affected
                    .iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                ui.label(format!("Plates {plates} · {w}"));
            }
        }
        if !valid {
            ui.label("Choose another printer, adjust the selection or rearrange the affected parts in Models.");
        }
        valid
    }

    fn material_parts(&self, material: &str) -> String {
        let mut labels = Vec::new();
        for (i, scene) in self.design.plates().enumerate() {
            let n = i + 1;
            if !self.selected.contains(&n) {
                continue;
            }
            let mut names = Vec::new();
            for p in &scene.parts {
                if let Some(plan) = self.design.colors.get(&p.id) {
                    for (band, key) in plan.profiles.iter().enumerate() {
                        if key == material {
                            names.push(format!("{} · {:?} band {}", p.name, plan.axis, band + 1));
                        }
                    }
                    continue;
                }
                if p.material == material {
                    names.push(p.name.clone());
                }
                if self
                    .design
                    .links
                    .get(&p.id)
                    .is_some_and(|l| l.members[1] == material)
                {
                    names.push(format!("{} inlay", p.name));
                }
            }
            if !names.is_empty() {
                let extra = names.len().saturating_sub(4);
                names.truncate(4);
                let mut summary = format!("Plate {n} · {}", names.join(", "));
                if extra > 0 {
                    summary.push_str(&format!(" and {extra} more"));
                }
                labels.push(summary);
            }
        }
        labels.join("   /   ")
    }

    fn materials_ui(&mut self, ui: &mut egui::Ui, stock: &filaments::Stock) -> bool {
        ui.heading("Material assignments");
        if self.selected.is_empty() {
            ui.label("Choose a nonempty build plate.");
            return false;
        }
        self.saved[self.index()].show(ui, stock);
        let multiple = self.slots.len() > 1;
        if multiple {
            ui.label("Use one distinct AMS Lite slot per filament across the entire project.");
        }
        let mut seen = BTreeSet::new();
        let ids = self
            .design
            .plates()
            .enumerate()
            .filter(|(i, _)| self.selected.contains(&(i + 1)))
            .flat_map(|(_, scene)| self.design.material_order(scene))
            .filter(|id| seen.insert(id.clone()))
            .collect::<Vec<_>>();
        let mut colors = BTreeSet::new();
        if ids
            .iter()
            .filter_map(|id| self.design.profiles.get(id))
            .any(|f| !colors.insert(f.color.to_ascii_lowercase()))
        {
            ui.label("Several profiles share a color. Match them by revision and spool label.");
        }
        for (i, id) in ids.into_iter().enumerate() {
            let Some(f) = self.design.profiles.get(&id) else {
                continue;
            };
            let Some(slot) = self.slots.get_mut(&id) else {
                continue;
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Studio {}", i + 1));
                filaments::swatch(ui, f);
                ui.strong(&f.name);
                if let Some(label) = stock.stock_label(&id) {
                    ui.label(label);
                }
                ui.label(filaments::short(&id));
                let option = |value: Option<u8>| {
                    if multiple && value.is_none() {
                        "Choose slot".to_string()
                    } else {
                        slot_label(value)
                    }
                };
                egui::ComboBox::from_id_salt(&id)
                    .selected_text(option(*slot))
                    .show_ui(ui, |ui| {
                        for n in [None, Some(1), Some(2), Some(3), Some(4)] {
                            ui.selectable_value(slot, n, option(n));
                        }
                    });
            });
            ui.label(self.material_parts(&id));
            if !stock.is_available(&id) {
                ui.colored_label(Color32::from_rgb(139,79,10),"Saved revision outside the current inventory palette. Verify the spool before slicing.");
            }
        }
        let numbers = self.numbers();
        let plans = match self
            .design
            .resolve_plates(&numbers, Some(self.printer), &self.slots)
        {
            Ok(plans) => plans,
            Err(e) => {
                ui.colored_label(Color32::DARK_RED, format!("Assignment error · {e:#}"));
                return false;
            }
        };
        let mut shown = BTreeSet::new();
        let mut warnings = BTreeSet::new();
        ui.separator();
        for plan in &plans {
            if let Some(settings) = &plan.settings {
                for (m, p) in plan.materials.iter().zip(&settings.filaments) {
                    if shown.insert(&m.revision) {
                        ui.label(format!("{} · nozzle {} / {} °C · bed {} / {} °C · {}% cooling · flow {} · {} mm³/s",
                            m.name,p.first_nozzle_c,m.nozzle_c,p.first_bed_c,m.bed_c,p.cooling_percent,p.flow_ratio,p.max_volumetric_mm3_s));
                    }
                }
            }
            warnings.extend(&plan.warnings);
        }
        if let Some(settings) = plans.first().and_then(|p| p.settings.as_ref()) {
            ui.label(format!(
                "{} mm layers · {} mm/s outer wall · {} mm brim",
                settings.process.layer_height_mm, self.design.wall_speed, settings.process.brim_mm
            ));
        }
        for w in warnings {
            ui.label(w);
        }
        ui.label("Studio may round settings to six significant digits.");
        true
    }
}

impl App {
    pub(super) fn start_review(&mut self) {
        if self.busy {
            return;
        }
        self.handoff = None;
        self.studio_revision = "HEAD".into();
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Some(cancel.clone());
        self.act(move |b| {
            Ok(Notice {
                handoff: Some(Handoff::current(b, &cancel)?),
                ..Notice::default()
            })
        });
    }

    pub(super) fn prepare(&mut self, draft: bool) {
        if self.busy {
            return;
        }
        let r = self.studio_revision.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Some(cancel.clone());
        self.act(move |b| {
            b.writable()?;
            let rev = if draft {
                b.project.snapshot(&b.design.bytes()?)?
            } else {
                b.project.resolve(&r)?
            };
            let mut design = Design::read_supported(&b.project.scene(&rev)?)?;
            if (draft || rev == b.project.head()?) && b.design.plate() <= design.count() {
                design.select(b.design.plate())?;
            }
            Ok(Notice {
                handoff: Some(Handoff::new(b, rev, design, &cancel)?),
                ..Notice::default()
            })
        });
    }

    pub(super) fn studio(&mut self, ui: &mut egui::Ui, v: &View) {
        if self.handoff.is_none() {
            ui.heading("Open in Bambu Studio");
        }
        for message in &v.recovery {
            ui.label(message);
        }
        if self.handoff.is_none() {
            ui.horizontal_wrapped(|ui| {
                ui.label("Executable or AppImage");
                ui.add(line(&mut self.exe, 300_f32.min(ui.available_width())));
                if ui.button("Locate Studio").clicked() {
                    self.pick(ui.ctx(), Pick::Studio);
                }
                if ui.button("Remember path").clicked() {
                    let exe = self.exe.clone();
                    self.act(move |_| {
                        save_preference(&exe)?;
                        Ok(note("Saved the Studio path for this user"))
                    });
                }
            });
            let mut choice = None;
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_salt("handoff-project")
                    .selected_text(&v.name)
                    .show_ui(ui, |ui| {
                        for row in self.projects.recent.iter().filter(|r| !r.archived) {
                            if ui
                                .selectable_label(row.id == v.project_id, &row.name)
                                .clicked()
                                && row.id != v.project_id
                            {
                                choice = Some(row.root.clone());
                            }
                        }
                    });
                egui::ComboBox::from_id_salt("handoff-rev")
                    .selected_text("Branch or tag")
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.studio_revision,
                            "HEAD".to_owned(),
                            "Current checkpoint",
                        );
                        for (kind, prefix, names) in
                            [("Branch", "heads", &v.branches), ("Tag", "tags", &v.tags)]
                        {
                            for label in names {
                                ui.selectable_value(
                                    &mut self.studio_revision,
                                    format!("refs/{prefix}/{label}"),
                                    format!("{kind} · {label}"),
                                );
                            }
                        }
                    });
                ui.add(line(&mut self.studio_revision, 300.));
            });
            if let Some(path) = choice {
                self.path = path.display().to_string();
                self.submit(Box::new(move |b| {
                    *b = Some(Bench::open(&path, &data_dir()?)?);
                    Ok(Notice {
                        show_studio: true,
                        ..projects::recent("Project opened")?
                    })
                }));
            }
            if v.dirty {
                ui.label("The working draft differs from the last checkpoint. Commit it or review an immutable draft snapshot to include these edits.");
                field(ui, "Checkpoint message", &mut self.message);
            }
            ui.horizontal_wrapped(|ui| {
                let review = ui.button("Review checkpoint");
                if matches!(self.return_focus, ReturnFocus::Review) {
                    review.request_focus();
                    review.scroll_to_me(None);
                    self.return_focus = ReturnFocus::None;
                }
                if review.clicked() {
                    self.prepare(false);
                }
                if v.dirty {
                    if ui.button("Review draft snapshot").clicked() {
                        self.prepare(true);
                    }
                    if ui.button("Commit and review").clicked() {
                        let msg = self.message.clone();
                        self.act(move |b| {
                            let rev = b.commit(&msg)?;
                            Ok(Notice {
                                handoff: Some(Handoff::new(
                                    b,
                                    rev.clone(),
                                    b.design.clone(),
                                    &AtomicBool::new(false),
                                )?),
                                ..note(format!("Committed {rev}"))
                            })
                        });
                    }
                }
                if ui.button("Cancel").clicked() {
                    self.dismiss_studio();
                }
            });
        }
        let mut export = None;
        if let Some(h) = &mut self.handoff {
            let valid = h.review(ui, &self.exe, &v.stock);
            let cancel = ui
                .horizontal_wrapped(|ui| {
                    for (label, launch) in [("Generate and open", true), ("Save 3MF only", false)] {
                        let button = if launch {
                            egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(TEAL)
                        } else {
                            egui::Button::new(label)
                        };
                        if ui.add_enabled(valid, button).clicked() {
                            export = Some((
                                h.rev.clone(),
                                h.draft.clone(),
                                h.numbers(),
                                h.printer,
                                h.slots.clone(),
                                launch,
                            ));
                        }
                    }
                    ui.button("Cancel review").clicked()
                })
                .inner;
            if cancel {
                self.dismiss_studio();
            }
        }
        if let Some((rev, draft, numbers, printer, slots, launch)) = export {
            let exe = self.exe.clone();
            let gate = Arc::new(ExportGate::default());
            self.export_gate = Some(gate.clone());
            self.act(move |b| {
                let rev = Handoff::export_revision(b, rev, draft)?;
                let e = b.write_export(
                    &rev,
                    &numbers,
                    Some(printer),
                    &slots,
                    &b.data.join("exports"),
                    ExportMode::Interactive(&gate),
                )?;
                if launch {
                    b.launch(&e.id, Path::new(&exe))?;
                }
                Ok(note(format!("Saved {}", e.path.display())))
            });
        }
        if !v.exports.is_empty() {
            ui.separator();
            ui.heading("Export history");
        }
        for Entry {
            id,
            path,
            state,
            label,
        } in &v.exports
        {
            ui.strong(label);
            ui.add(egui::Label::new(path).wrap().selectable(true));
            ui.horizontal_wrapped(|ui| {
                ui.label(state);
                if ui.button("Retry launch").clicked() {
                    let exe = self.exe.clone();
                    let id = id.clone();
                    self.act(move |b| {
                        b.launch(&id, Path::new(&exe))?;
                        Ok(note("Launch requested"))
                    });
                }
                if ui.button("Show file").clicked() {
                    let path = PathBuf::from(path);
                    self.act(move |_| {
                        let folder = path
                            .canonicalize()?
                            .parent()
                            .context("Missing export directory")?
                            .to_owned();
                        anyhow::ensure!(
                            Command::new("gio")
                                .arg("open")
                                .arg(folder)
                                .status()?
                                .success(),
                            "Could not open the export folder"
                        );
                        Ok(note("Opened the export folder"))
                    });
                }
                if ui.button("Reproduce 3MF").clicked() {
                    let id = id.clone();
                    self.act(move |b| {
                        Ok(note(format!(
                            "Saved {}",
                            b.reproduce(&id, &b.data.join("exports"))?.path.display()
                        )))
                    });
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::materials::{example_filaments, Link, Process};

    #[test]
    fn opening_a_working_draft_does_not_export_or_pin_it() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("Pin");
        let mut b = Bench::create(&root, true, dir.path())?;
        let original = b.project.head()?;
        let mut working = b.design.clone();
        working.wall_speed = 30.;
        b.draft(working)?;
        let review = Handoff::current(&b, &AtomicBool::new(false))?;
        assert!(review.draft.is_some());
        assert_eq!(review.design.wall_speed, 30.);
        assert_eq!(b.project.head()?, original);
        assert!(!root.join(".git/refs/layerwork/snapshots").exists());
        assert!(b.lib.exports(b.project.id())?.is_empty());
        let mut changed = b.design.clone();
        changed.wall_speed = 35.;
        b.draft(changed)?;
        assert!(Handoff::export_revision(&b, review.rev, review.draft).is_err());
        assert!(!root.join(".git/refs/layerwork/snapshots").exists());
        let review = Handoff::current(&b, &AtomicBool::new(false))?;
        let pinned = Handoff::export_revision(&b, review.rev, review.draft)?;
        assert_ne!(pinned, original);
        assert_eq!(b.project.head()?, original);
        assert_eq!(Design::read(&b.project.scene(&pinned)?)?.wall_speed, 35.);
        Ok(())
    }

    #[test]
    fn history_preserves_source_order_for_new_and_legacy_receipts() {
        for (manifest, expected) in [
            (
                r#"{"plate":3, "plates":[3,1], "printer":"A1"}"#,
                "Plates 3, 1 · A1",
            ),
            (r#"{"plate":2}"#, "Plate 2"),
            (r#"{}"#, "Plate 1"),
        ] {
            let entry = Entry::from(layerwork_storage::ExportRecord {
                id: "e".into(),
                revision: "123456789".into(),
                path: PathBuf::from("plate.3mf"),
                state: "validated".into(),
                digest: "".into(),
                manifest: manifest.as_bytes().to_vec(),
            });
            assert!(entry.label.ends_with(expected), "{}", entry.label);
        }
    }

    #[test]
    fn saved_trays_match_revisions_and_label_every_occurrence_of_a_color() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut b = Bench::create(&dir.path().join("Pins"), true, dir.path())?;
        let [lagoon, honey] = example_filaments();
        let a = b.save_profile(lagoon)?;
        let c = b.save_profile(honey)?;
        let mut draft = b.design.clone();
        b.set_colors(
            &mut draft,
            "pin-3",
            layerwork_domain::Axis::Z,
            &[4., 8.],
            &[a.clone(), c.clone(), a.clone()],
        )?;
        b.draft(draft)?;
        let rev = b.commit("Three bands")?;
        b.lib
            .save_slot_plan("A1", br#"{"not-an-assignment":"legacy"}"#)?;
        let preview = || Handoff::new(&b, rev.clone(), b.design.clone(), &AtomicBool::new(false));
        let h = preview()?;
        assert!(h.saved[0].legacy && h.saved[0].slots.is_empty());
        let slots = Slots::from([(a.clone(), Some(4)), (c.clone(), Some(2))]);
        b.export(&rev, 1, None, &slots, dir.path())?;
        let mut h = preview()?;
        assert_eq!(h.slots, slots);
        let materials = h.design.resolve_materials(&slots)?.materials;
        assert_eq!(materials[0].revision, a);
        assert_eq!(materials[1].revision, c);
        assert!(h.saved[0].confirmed.as_ref().unwrap().0.ends_with('Z'));
        let bands = h.material_parts(&a);
        assert!(
            bands.contains("Z band 1") && bands.contains("Z band 3") && !bands.contains("Z band 2")
        );
        assert!(h.material_parts(&c).contains("Z band 2"));
        h.set_printer(Printer::A1Mini);
        assert_eq!(h.printer(), Printer::A1Mini);
        assert!(h.slots.values().all(Option::is_none));
        h.set_printer(Printer::A1);
        assert_eq!(h.slots, slots);
        Ok(())
    }

    #[test]
    fn review_shows_all_slots_and_skips_an_empty_active_plate_without_editing_the_design(
    ) -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut b = Bench::create(&dir.path().join("Pin"), true, dir.path())?;
        let [a, c] = example_filaments();
        let body = b.save_profile(a)?;
        let inlay = b.save_profile(c)?;
        let link = b.save_link(Link {
            members: [body.clone(), inlay.clone()],
            process: b.save_process(Process::default())?,
            rationale: "Shoulder ring".into(),
            confirmed: true,
            ..Link::default()
        })?;
        b.assign(0, &body)?;
        b.accept(b.link_preview(&link.id, 0, true, false)?)?;
        let mut design = b.design.clone();
        design.add_plate()?;
        let bytes = design.bytes()?;
        let mut h = Handoff::new(&b, b.project.head()?, design, &AtomicBool::new(false))?;
        assert_eq!(h.numbers(), [1, 2]);
        assert_eq!(h.previews.len(), 3);
        assert_eq!(h.previews[1].len(), 1);
        assert!(h.previews[2].is_empty());
        assert_eq!(h.slots.len(), 2);
        assert!(h.material_parts(&body).contains("Plate 1"));
        assert!(h.material_parts(&body).contains("Plate 2"));
        assert!(h.material_parts(&inlay).contains("inlay"));
        assert!(h
            .design
            .resolve_plates(&h.numbers(), Some(Printer::A1), &h.slots)
            .is_err());
        h.slots = Slots::from([(body, Some(1)), (inlay, Some(3))]);
        assert_eq!(
            h.design
                .resolve_plates(&h.numbers(), Some(Printer::A1), &h.slots)?
                .len(),
            2
        );
        assert_eq!(h.design.bytes()?, bytes);
        Ok(())
    }
}
