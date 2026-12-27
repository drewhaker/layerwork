//! A pending review never rewrites the last completed action. All windows
//! reread the same atomic preference when they regain focus.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(in crate::desktop) enum ExportTarget {
    Native,
    Slicer(Slicer),
    Project(Slicer),
}

impl ExportTarget {
    pub(in crate::desktop) fn load() -> Option<Self> {
        let path = preferences::config_dir().ok()?.join("last-export.json");
        serde_json::from_slice(&fs::read(path).ok()?).ok()
    }

    fn remember(self) -> Result<()> {
        preferences::write_config(
            &preferences::config_dir()?.join("last-export.json"),
            &serde_json::to_vec(&self)?,
        )
    }

    pub(in crate::desktop) fn label(self) -> &'static str {
        match self {
            Self::Native => "Export as 3MF",
            Self::Slicer(Slicer::BambuStudio) => "Open in Studio",
            Self::Slicer(Slicer::PrusaSlicer) => "PrusaSlicer",
            Self::Project(Slicer::BambuStudio) => "Save Studio 3MF",
            Self::Project(Slicer::PrusaSlicer) => "Save Prusa 3MF",
            Self::Slicer(slicer) | Self::Project(slicer) => slicer.name(),
        }
    }
}

impl App {
    pub(in crate::desktop) fn exported_to(&mut self, target: ExportTarget) {
        self.last_export = Some(target);
        if target.remember().is_err() {
            self.status
                .push_str(" · Could not remember the export target for other windows");
        }
        if target == ExportTarget::Native {
            if let Some(h) = &mut self.handoff {
                h.dialog = Some(Dialog::History);
            }
        }
    }

    pub(in crate::desktop) fn export_menu(
        &mut self,
        ui: &mut Ui,
        printer: Printer,
        enabled: bool,
    ) -> bool {
        let mut pick = None;
        for slicer in Slicer::ALL {
            let target = ExportTarget::Slicer(slicer);
            let reason = if slicer.capabilities(printer).is_none() {
                Some(format!("No editable preset for {}", printer_name(&printer)))
            } else if layerwork_studio::validate_executable(Path::new(
                &self.locations[&slicer].session,
            ))
            .is_err()
            {
                Some("Executable unavailable · check the configured path".to_owned())
            } else {
                None
            };
            let r = ui.add_enabled(
                enabled && reason.is_none(),
                egui::Button::new(format!("Open in {}", slicer.name())).min_size(vec2(0., 38.)),
            );
            if r.clicked() {
                pick = Some(target);
            }
            if let Some(reason) = reason {
                ui.weak(reason);
            } else if let Some(cap) = slicer.capabilities(printer) {
                ui.weak(format!("{} · {} plate limit", cap.format, cap.max_plates));
            }
        }
        ui.separator();
        if ui
            .add_enabled(
                enabled,
                egui::Button::new("Export as 3MF").min_size(vec2(0., 38.)),
            )
            .clicked()
        {
            pick = Some(ExportTarget::Native);
        }
        if let Some(choice) = pick {
            self.open_export(Some(choice));
        }
        ui.separator();
        ui.button("Configure export targets").clicked()
    }

    pub(super) fn native_review(&mut self, ui: &mut Ui, v: &View, target: Option<Slicer>) {
        let Some(h) = &mut self.handoff else {
            return;
        };
        let mut save = false;
        let height = ui.available_height();
        let launch = target.map(|s| (s, self.locations[&s].session.clone()));
        let mut valid = h.dialog.is_none() && !h.selected.is_empty();
        egui::ScrollArea::vertical().id_salt("portable export").show(ui,|ui|{
            ui.add_space(10.);
            ui.horizontal_wrapped(|ui|{
                ui.label(skin::strong(target.map_or("Export as 3MF",Slicer::name),28.));
                if ui.button("Choose version").clicked(){h.dialog=Some(Dialog::Version);}
                if ui.button("Export history").clicked(){h.dialog=Some(Dialog::History);}
            });
            ui.label(format!("{}  ·  {}  ·  {}",v.name, if h.draft.is_some(){"Draft based on"}else{"Checkpoint"}, h.rev));
            let label=if let Some((slicer,exe))=&launch {
                let capabilities=slicer.capabilities(h.printer).expect("Portable adapters accept all printer families");
                ui.label(format!("{} · {} · {} colors",capabilities.format,printer_name(&h.printer),h.ordered_revisions().len()));
                if h.selected.len()!=capabilities.max_plates || h.ordered_revisions().len()>capabilities.max_materials {
                    ui.colored_label(ui.visuals().warn_fg_color,format!("Choose one plate with up to {} base colors. Use the plate menu to select the active plate.",capabilities.max_materials));
                    valid=false;
                }
                if layerwork_studio::validate_executable(Path::new(exe)).is_err() {
                    ui.colored_label(ui.visuals().warn_fg_color,format!("{} could not be found. Check its executable in Settings.",slicer.name()));
                    valid=false;
                }
                ui.weak("Experimental import. The slicer may ignore colors or rearrange objects. Printer presets, process settings and material assignments must be configured again.");
                ui.checkbox(&mut h.acknowledge_conversion,"I will verify the printer, colors, orientation and settings in the slicer.");
                valid &= h.acknowledge_conversion;
                format!("Save and open in {}",slicer.name())
            } else {
                ui.label("Editable objects, base colors and attribution. Selected plates share one build with reversible offsets. No slicer or printer connection is needed.");
                format!("Save 3MF · {} plates",h.selected.len())
            };
            ui.separator();
            let printer=h.printer;
            let errors=h.selected.iter().flat_map(|&n|h.fit[n-1][printer.index()].errors.iter().map(move |error|format!("Plate {n} · {error}"))).collect::<Vec<_>>();
            for error in &errors {ui.colored_label(ui.visuals().warn_fg_color,error);}
            if !errors.is_empty() {
                ui.checkbox(&mut h.acknowledge_fit,"Export the geometry despite these fit issues. I will check the layout before slicing.");
                valid &= h.acknowledge_fit;
            }
            save=ui.add_enabled(valid,egui::Button::new(label).min_size(vec2(175.,45.))).clicked();
            ui.separator();
            let previous=h.selected.clone();
            h.plate_list(ui,0.85,height);
            if previous!=h.selected {h.acknowledge_fit=false;h.acknowledge_conversion=false;save=false;}
        });
        if let Some(dialog) = h.dialog {
            self.studio_dialog(ui, v, dialog);
        } else if save {
            let (rev, draft, numbers) = (h.rev.clone(), h.draft.clone(), h.numbers());
            let gate = Arc::new(ExportGate::default());
            self.export_gate = Some(gate.clone());
            self.act("Export as 3MF", move |b| {
                let rev = Handoff::export_revision(b, rev, draft)?;
                let result = b.write_native(
                    &rev,
                    &numbers,
                    target,
                    &b.data.join("exports"),
                    ExportMode::Interactive(&gate),
                )?;
                let action = if let Some((slicer, exe)) = launch {
                    b.launch(&result.id, Path::new(&exe)).with_context(|| {
                        format!(
                            "{} launch failed. Retry the saved file from Export history.",
                            slicer.name()
                        )
                    })?;
                    ExportTarget::Slicer(slicer)
                } else {
                    ExportTarget::Native
                };
                Ok(Notice {
                    preserve_handoff: true,
                    completed_export: Some(action),
                    ..note(format!("Saved 3MF · {}", result.path.display()))
                })
            });
        }
    }
}
