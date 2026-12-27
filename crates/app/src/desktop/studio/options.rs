//! Keep history, the checkpoint picker and Studio preferences reachable from
//! the review without requiring an extra step before inspecting a project.
use super::*;

#[derive(Clone, Copy, Hash)]
pub(super) enum Dialog {
    Version,
    Executable,
    History,
}

impl Dialog {
    fn heading(self) -> &'static str {
        match self {
            Self::Version => "Choose a version",
            Self::Executable => "Studio settings",
            Self::History => "Export history",
        }
    }
}

fn keep_review(message: impl Into<String>) -> Notice {
    Notice {
        preserve_handoff: true,
        ..note(message)
    }
}

impl App {
    pub(super) fn studio_dialog(&mut self, ui: &Ui, v: &View, dialog: Dialog) {
        let mut close = false;
        let screen = ui.ctx().screen_rect();
        // Each panel owns its measured size and scroll position. Opening
        // Settings after scrolling History must still show the path label.
        let modal = egui::Modal::new(egui::Id::new(("studio-options", dialog)))
            .frame(
                egui::Frame::window(&ui.ctx().style())
                    .inner_margin(18)
                    .corner_radius(14),
            )
            .show(ui.ctx(), |ui| {
                ui.set_width((screen.width() - 60.).clamp(186., 620.));
                ui.set_max_height((screen.height() - 60.).max(116.));
                ui.horizontal(|ui| {
                    ui.label(skin::strong(
                        dialog.heading(),
                        if screen.width() < 430. { 19. } else { 26. },
                    ));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = skin::action(ui, "", "x", 44., 44., false)
                            .on_hover_text("Back to review")
                            .clicked();
                    });
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt("studio-option-content")
                    .max_height((screen.height() - 154.).max(116.))
                    .show(ui, |ui| match dialog {
                        Dialog::Version => self.studio_version(ui, v),
                        Dialog::Executable => self.studio_executable(ui, v.design.scene.printer),
                        Dialog::History => self.studio_history(ui, v),
                    });
            });
        if close || modal.should_close() {
            if let Some(h) = &mut self.handoff {
                h.dialog = None;
            }
        }
    }

    pub(super) fn studio_setup(&mut self, ui: &mut Ui, v: &View) {
        let padding = (ui.available_width() * 0.03).clamp(10., 34.);
        egui::Frame::new()
            .inner_margin(padding)
            .fill(PAPER)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("studio-setup")
                    .show(ui, |ui| {
                        if self.busy {
                            ui.horizontal_wrapped(|ui| {
                                ui.spinner();
                                ui.label("Preparing review…");
                            });
                            return;
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.heading(Slicer::for_printer(v.design.scene.printer).name());
                            if skin::action(ui, "Review project", "layers", 0., 46., true).clicked()
                            {
                                self.start_review();
                            }
                        });
                        for message in &v.recovery {
                            ui.label(message);
                        }
                        ui.add_space(4.);
                        if !v.exports.is_empty() {
                            ui.heading("Export history");
                            self.studio_history(ui, v);
                        }
                        ui.separator();
                        ui.collapsing("Choose a version", |ui| self.studio_version(ui, v));
                        ui.collapsing("Studio settings", |ui| {
                            self.studio_executable(ui, v.design.scene.printer)
                        });
                    });
            });
    }

    fn studio_version(&mut self, ui: &mut Ui, v: &View) {
        let mut choice = None;
        let width = ui.available_width().min(520.);
        ui.label("Project");
        egui::ComboBox::from_id_salt("handoff-project")
            .width(width)
            .selected_text(&v.name)
            .wrap()
            .show_ui(ui, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                for row in self.projects.recent.iter().filter(|r| !r.archived) {
                    let active = row.root == v.root && row.id == v.project_id;
                    if ui.selectable_label(active, &row.name).clicked() && !active {
                        choice = Some(row.clone());
                    }
                }
            });
        if let Some(row) = choice {
            self.open_listed(row, true);
        }
        ui.label("Branch, tag or checkpoint");
        egui::ComboBox::from_id_salt("handoff-rev")
            .width(width)
            .wrap()
            .selected_text(if self.studio_revision == "HEAD" {
                "Current checkpoint"
            } else {
                &self.studio_revision
            })
            .show_ui(ui, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                ui.selectable_value(
                    &mut self.studio_revision,
                    "HEAD".to_owned(),
                    "Current checkpoint",
                );
                for (kind, prefix, names) in
                    [("Branch", "heads", &v.branches), ("Tag", "tags", &v.tags)]
                {
                    for name in names {
                        ui.selectable_value(
                            &mut self.studio_revision,
                            format!("refs/{prefix}/{name}"),
                            format!("{kind} · {name}"),
                        );
                    }
                }
                for layerwork_storage::Checkpoint {
                    id: rev,
                    title: label,
                    ..
                } in &v.history
                {
                    ui.selectable_value(
                        &mut self.studio_revision,
                        rev.clone(),
                        format!("{} · {label}", filaments::short(rev)),
                    );
                }
            });
        ui.add(line(&mut self.studio_revision, width - 12.));
        if skin::action(ui, "Review checkpoint", "", 0., 44., true).clicked() {
            self.prepare(false);
        }
        if v.dirty {
            ui.separator();
            ui.label(skin::strong("Working draft", 21.));
            ui.label(
                "Keep these edits in a private snapshot or commit them to the current branch.",
            );
            if ui.button("Review draft snapshot").clicked() {
                self.prepare(true);
            }
            ui.label("Checkpoint message");
            ui.add(line(&mut self.message, width - 12.));
            if ui.button("Commit and review").clicked() {
                let msg = self.message.clone();
                self.act("Commit draft for export", move |b| {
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
    }

    fn studio_executable(&mut self, ui: &mut Ui, default_printer: Printer) {
        let slicer = self
            .handoff
            .as_ref()
            .map_or_else(|| Slicer::for_printer(default_printer), Handoff::slicer);
        ui.label(format!("{} executable or AppImage", slicer.name()));
        ui.add(line(
            &mut self.locations.get_mut(&slicer).unwrap().session,
            ui.available_width().min(530.) - 12.,
        ));
        ui.horizontal_wrapped(|ui| {
            if ui.button(format!("Locate {}", slicer.name())).clicked() {
                self.pick(ui.ctx(), Pick::Studio(slicer));
            }
            if ui.button("Remember path").clicked() {
                let trace = self.log.start("Save Studio location");
                let location = self.locations.get_mut(&slicer).unwrap();
                match Location::normalize(&location.session)
                    .and_then(|path| location.remember(path))
                {
                    Ok(()) => {
                        trace.succeed("Saved the Studio path for this user");
                        self.error = false;
                        self.status = format!("Saved the {} path for this user", slicer.name());
                    }
                    Err(error) => {
                        trace.failed(&error);
                        self.error = true;
                        self.status =
                            format!("Could not save the {} path. {error:#}", slicer.name());
                    }
                }
            }
        });
        ui.label("Closing this panel keeps the path for this session. Remember it to reuse it next time.");
        ui.label("Generating the file does not start a print. Confirm the material mapping, clearance and purge settings in your slicer before slicing.");
    }

    fn studio_history(&mut self, ui: &mut Ui, v: &View) {
        if v.exports.is_empty() {
            ui.label("No exports yet for this project.");
        }
        for Entry {
            native,
            slicer,
            id,
            path,
            state,
            label,
        } in &v.exports
        {
            ui.add_space(8.);
            ui.label(skin::strong(label, 19.));
            let status = match state.as_str() {
                "validated" => "Saved",
                "launch_requested" => "Launch requested",
                "launch_failed" => "Saved · Launch failed",
                value => value,
            };
            ui.label(format!("{status} · 3MF {}", filaments::short(id)));
            ui.horizontal_wrapped(|ui| {
                if !native
                    && skin::action(
                        ui,
                        if *slicer == Slicer::PrusaSlicer {
                            "Open in PrusaSlicer"
                        } else {
                            "Open in Studio"
                        },
                        "arrow-up-right",
                        0.,
                        44.,
                        true,
                    )
                    .clicked()
                {
                    let exe = self.locations[slicer].session.clone();
                    let target = ExportTarget::Slicer(*slicer);
                    let id = id.clone();
                    self.act("Launch Studio with saved 3MF", move |b| {
                        b.launch(&id, Path::new(&exe))?;
                        Ok(Notice {
                            completed_export: Some(target),
                            ..keep_review("Launch requested")
                        })
                    });
                }
                if skin::action(ui, "Reproduce 3MF", "copy", 0., 44., false).clicked() {
                    let id = id.clone();
                    self.act("Reproduce saved export", move |b| {
                        b.reproduce(&id, &b.data.join("exports"))?;
                        Ok(keep_review("Verified copy saved to export history"))
                    });
                }
            });
            ui.push_id(id, |ui| {
                ui.collapsing("File details", |ui| {
                    ui.add(
                        egui::Label::new(path.display().to_string())
                            .wrap()
                            .selectable(true),
                    );
                    ui.horizontal_wrapped(|ui| {
                        if let Some(location) = path.to_str() {
                            if ui.button("Copy path").clicked() {
                                ui.ctx().copy_text(location.into());
                            }
                        }
                        if ui.button("Show file").clicked() {
                            let path = path.clone();
                            self.act("Show 3MF in folder", move |_| {
                                let folder = path
                                    .canonicalize()?
                                    .parent()
                                    .context("Missing export directory")?
                                    .to_owned();
                                crate::platform::open(
                                    layerwork_fs::command_path(&folder).as_os_str(),
                                )?;
                                Ok(keep_review("Opened the export folder"))
                            });
                        }
                    });
                });
            });
            ui.separator();
        }
    }
}
