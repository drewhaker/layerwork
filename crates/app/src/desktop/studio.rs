use super::*;
use crate::workbench::printer_name;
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

pub(super) struct Handoff {
    rev: String,
    design: Design,
    slots: Slots,
    printer: Printer,
    plans: [Slots; 2],
    fit: Vec<[layerwork_domain::Fit; 2]>,
}
impl Handoff {
    fn new(b: &Bench, rev: String, mut design: Design) -> Result<Self> {
        let plan = |printer| -> Result<Slots> {
            Ok(b.lib
                .slot_plan(printer_name(&printer))?
                .map(|s| serde_json::from_slice(&s))
                .transpose()?
                .unwrap_or_default())
        };
        let mut fit = Vec::new();
        let active = design.plate();
        for n in 1..=design.count() {
            design.select(n)?;
            let original = design.scene.printer;
            fit.push([Printer::A1, Printer::A1Mini].map(|p| {
                design.scene.printer = p;
                design.fit()
            }));
            design.scene.printer = original;
        }
        design.select(active)?;
        let mut h = Self {
            rev,
            printer: design.scene.printer,
            design,
            fit,
            slots: Slots::new(),
            plans: [plan(Printer::A1)?, plan(Printer::A1Mini)?],
        };
        h.restore_slots();
        Ok(h)
    }
    fn index(&self) -> usize {
        usize::from(self.printer == Printer::A1Mini)
    }
    fn restore_slots(&mut self) {
        let plan = &self.plans[self.index()];
        self.slots = self
            .design
            .used()
            .into_iter()
            .map(|id| {
                let assignment = plan.get(&id).copied().flatten();
                (id, assignment)
            })
            .collect();
    }
    fn review(&mut self, ui: &mut egui::Ui) -> bool {
        ui.separator();
        ui.label(format!(
            "Checkpoint {} · {} parts · plate {} of {}",
            filaments::short(&self.rev),
            self.design.scene.parts.len(),
            self.design.plate(),
            self.design.count()
        ));
        let original = (self.printer, self.design.plate());
        let mut number = self.design.plate();
        ui.horizontal_wrapped(|ui| {
            plate_picker(ui, &mut number, self.design.count());
            if number != self.design.plate() && self.design.select(number).is_ok() {
                self.printer = self.design.scene.printer;
            }
            printer_picker(ui, &mut self.printer);
            ui.label("0.4 mm nozzle · Textured PEI");
        });
        if original != (self.printer, self.design.plate()) {
            self.restore_slots();
        }
        if self.design.scene.printer != self.printer {
            ui.label("Printer override applies to this handoff. The saved project keeps its original printer.");
        }
        let fit = &self.fit[number - 1][self.index()];
        if !self.design.scene.parts.is_empty() {
            let [w, d, h] = std::array::from_fn(|i| fit.max[i] - fit.min[i]);
            ui.label(format!("Arranged size · {w:.2} × {d:.2} × {h:.2} mm"));
        }
        for error in &fit.errors {
            ui.colored_label(Color32::DARK_RED, error);
        }
        if !fit.errors.is_empty() {
            ui.label(
                "Change printer or return to Models to rotate, rearrange or split your parts.",
            );
        }
        for w in &fit.warnings {
            ui.label(w);
        }
        ui.separator();
        ui.heading("Material assignments");
        for (id, slot) in &mut self.slots {
            let Some(f) = self.design.profiles.get(id) else {
                continue;
            };
            ui.horizontal_wrapped(|ui| {
                filaments::swatch(ui, f);
                ui.strong(&f.name);
                ui.weak(filaments::short(id));
                egui::ComboBox::from_id_salt(id)
                    .selected_text(slot_label(*slot))
                    .show_ui(ui, |ui| {
                        for n in [None, Some(1), Some(2), Some(3), Some(4)] {
                            ui.selectable_value(slot, n, slot_label(n));
                        }
                    });
            });
            let names = self
                .design
                .scene
                .parts
                .iter()
                .filter_map(|p| {
                    if p.material == *id {
                        Some(p.name.clone())
                    } else if self
                        .design
                        .links
                        .get(&p.id)
                        .is_some_and(|l| l.members[1] == *id)
                    {
                        Some(format!("{} inlay", p.name))
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            ui.weak(names.join(", "));
        }
        ui.horizontal_wrapped(|ui| {
            for n in 1..=4 {
                let matches = self
                    .slots
                    .iter()
                    .filter(|(_, s)| **s == Some(n))
                    .map(|(id, _)| self.design.profiles[id].name.as_str())
                    .collect::<Vec<_>>();
                ui.label(format!(
                    "A{n} · {}",
                    if matches.is_empty() {
                        "Empty".into()
                    } else {
                        matches.join(" + ")
                    }
                ));
            }
        });
        let printer = self.design.scene.printer;
        self.design.scene.printer = self.printer;
        let resolved = self.design.resolve_materials(&self.slots);
        self.design.scene.printer = printer;
        let Ok(plan) = resolved else {
            if let Err(e) = resolved {
                ui.colored_label(Color32::DARK_RED, e.to_string());
            }
            return false;
        };
        if let Some(settings) = &plan.settings {
            for (m, p) in plan.materials.iter().zip(&settings.filaments) {
                ui.label(format!(
                    "{} · nozzle {} / {} °C · bed {} / {} °C · {}% cooling · flow {} · {} mm³/s",
                    m.name,
                    p.first_nozzle_c,
                    m.nozzle_c,
                    p.first_bed_c,
                    m.bed_c,
                    p.cooling_percent,
                    p.flow_ratio,
                    p.max_volumetric_mm3_s
                ));
            }
            ui.label(format!(
                "{} mm layers · {} mm/s outer wall · {} mm brim",
                settings.process.layer_height_mm, self.design.wall_speed, settings.process.brim_mm
            ));
        }
        for w in plan.warnings {
            ui.label(w);
        }
        ui.strong("Confirm physical slots, material settings and sliced clearances in Studio. Opening a file never starts a print.");
        fit.errors.is_empty()
    }
}

impl App {
    pub(super) fn prepare(&mut self, draft: bool) {
        let r = self.revision.clone();
        self.act(move |b| {
            let rev = if draft {
                b.project.snapshot(&b.design.bytes()?)?
            } else {
                b.project.resolve(&r)?
            };
            let mut design = Design::read(&b.project.scene(&rev)?)?;
            if (draft || rev == b.project.head()?) && b.design.plate() <= design.count() {
                design.select(b.design.plate())?;
            }
            Ok(Notice {
                handoff: Some(Handoff::new(b, rev, design)?),
                show_studio: true,
                ..note("Review the selected version and material assignments")
            })
        });
    }

    pub(super) fn studio(&mut self, ui: &mut egui::Ui, v: &View) {
        ui.heading("Open in Bambu Studio");
        for message in &v.recovery {
            ui.label(message);
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Executable or AppImage");
            ui.add(
                egui::TextEdit::singleline(&mut self.exe)
                    .desired_width(300_f32.min(ui.available_width())),
            );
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
        if self.handoff.is_none() {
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
                            &mut self.revision,
                            "HEAD".to_owned(),
                            "Current checkpoint",
                        );
                        for label in v.branches.iter().chain(&v.tags) {
                            ui.selectable_value(&mut self.revision, label.clone(), label);
                        }
                    });
                ui.text_edit_singleline(&mut self.revision);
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
                if ui.button("Review checkpoint").clicked() {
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
                                handoff: Some(Handoff::new(b, rev.clone(), b.design.clone())?),
                                ..note(format!("Committed {rev}"))
                            })
                        });
                    }
                }
                if ui.button("Cancel").clicked() {
                    self.panel = Panel::Model;
                }
            });
        }
        let mut export = None;
        if let Some(h) = &mut self.handoff {
            let valid = h.review(ui);
            ui.horizontal_wrapped(|ui| {
                for (label, launch) in [("Generate and open", true), ("Save 3MF only", false)] {
                    if ui.add_enabled(valid, egui::Button::new(label)).clicked() {
                        export = Some((
                            h.rev.clone(),
                            h.design.plate(),
                            h.printer,
                            h.slots.clone(),
                            launch,
                        ));
                    }
                }
            });
            if ui.button("Cancel review").clicked() {
                self.handoff = None;
            }
        }
        if let Some((rev, number, printer, slots, launch)) = export {
            let exe = self.exe.clone();
            self.act(move |b| {
                let e = b.export(&rev, number, Some(printer), &slots, &b.data.join("exports"))?;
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
        for (id, path, state) in &v.exports {
            ui.label(path);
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
