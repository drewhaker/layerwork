//! Editable defaults are separate from both the open design and account state.
mod memory;
use super::widgets::{hit, item, popup, rect, rule, surface, text, zone};
use super::*;
use crate::skin::{
    action, bold, paint_icon, regular, strong, BORDER, GREEN, LINE, MUTED, SELECTED,
};
use egui::{vec2, Align, Rect, Ui};
use layerwork_domain::{BuildSurface, Nozzle};

fn hardware_picker(ui: &Ui, id: &str, bounds: Rect, label: &str, menu: impl FnOnce(&mut Ui)) {
    let response = hit(ui, id, bounds, label);
    surface(ui, &response, false);
    text(
        ui,
        rect(bounds, 15., 0., bounds.width() - 58., bounds.height()),
        Align::Min,
        label,
        regular(if bounds.width() < 230. { 18. } else { 22. }),
        INK,
    );
    paint_icon(
        ui,
        bounds.right_center() - vec2(24., 0.),
        "chevron-down",
        24.,
        INK,
    );
    popup(ui, &response, (bounds.width() - 16.).max(322.), menu);
}

impl App {
    pub(super) fn account_dialog(&mut self, ctx: &egui::Context) {
        if !self.manage_account || self.assistant.welcome {
            return;
        }
        let response = egui::Modal::new(egui::Id::new("account")).show(ctx, |ui| {
            ui.set_width((ctx.screen_rect().width() - 48.).min(655.));
            ui.set_max_height(ctx.screen_rect().height() - 65.);
            let height = ctx.screen_rect().height() - 135.;
            egui::ScrollArea::vertical()
                .max_height(height.max(120.))
                .show(ui, |ui| {
                    self.assistant.account_controls(ui);
                });
            ui.separator();
            if action(ui, "Done", "check", ui.available_width(), 45., true).clicked() {
                self.manage_account = false;
            }
        });
        if response.should_close() {
            self.manage_account = false;
        }
    }

    fn save_settings(&mut self) -> Result<()> {
        // Ignore an unavailable old installation when changing an unrelated
        // preference. Check a new executable before writing either preference.
        let pending = self
            .locations
            .iter()
            .map(|(&s, loc)| Ok((s, loc.pending()?)))
            .collect::<Result<Vec<_>>>()?;
        self.settings.save(&self.defaults)?;
        for (s, value) in pending {
            if let Some(path) = value {
                self.locations
                    .get_mut(&s)
                    .unwrap()
                    .remember(path)
                    .with_context(|| {
                        format!(
                            "Other settings saved. Could not save the {} location",
                            s.name()
                        )
                    })?;
            }
        }
        Ok(())
    }

    fn commit_preferences(&mut self) {
        let trace = self.log.start("Save settings");
        match self.save_settings() {
            Ok(()) => {
                trace.succeed("Preferences saved");
                let changed = self.defaults.directory != self.settings.directory
                    || self.defaults.previous_locations != self.settings.previous_locations;
                self.defaults = self.settings.clone();
                self.setup.printer = self.defaults.printer;
                self.error = false;
                self.status = "Settings saved".into();
                if changed {
                    self.submit(
                        "Refresh project list after settings change",
                        Box::new(|_| projects::recent("Settings saved")),
                    );
                }
            }
            Err(e) => {
                trace.failed(&e);
                self.error = true;
                self.status = format!("Could not save settings. {e:#}");
            }
        }
    }

    // A second window may change global defaults while this one is in the
    // background. An unfinished form keeps its own base for the merge on save.
    pub(super) fn refresh_preferences(&mut self) {
        if self.settings == self.defaults {
            if let Ok(saved) = preferences::Defaults::load() {
                if self.setup.printer == self.defaults.printer {
                    self.setup.printer = saved.printer;
                }
                self.settings = saved.clone();
                self.defaults = saved;
            }
        }
        for (&slicer, location) in &mut self.locations {
            if matches!(location.pending(), Ok(None)) && self.handoff.is_none() {
                *location = studio::Location::load(slicer);
            }
        }
    }

    fn preference_actions(&mut self, ui: &mut Ui) {
        ui.add_space(17.);
        ui.separator();
        ui.add_space(12.);
        ui.with_layout(
            egui::Layout::right_to_left(Align::Center).with_main_wrap(true),
            |ui| {
                let w = (ui.available_width() - 107.).clamp(135., 226.);
                if action(ui, "Save changes", "", w, 50., true).clicked() {
                    self.commit_preferences();
                }
                if action(ui, "Cancel", "", 95., 50., false).clicked() {
                    self.settings = self.defaults.clone();
                    for (&slicer, loc) in &mut self.locations {
                        *loc = studio::Location::load(slicer);
                    }
                    self.refresh_preferences();
                    self.error = false;
                    self.status = "Settings changes canceled".into();
                }
            },
        );
    }

    pub(super) fn settings_ui(&mut self, ui: &mut Ui) {
        let body = ui.available_rect_before_wrap();
        let mut content = if body.width() >= 850. {
            let width = (body.width() * 0.212).clamp(211., 302.);
            let nav = rect(body, 0., 0., width, body.height());
            let mut rail = zone(ui, "settings rail", nav.shrink2(vec2(14., 10.)));
            egui::ScrollArea::vertical().show(&mut rail, |ui| {
                ui.add_space(12.);
                ui.label(strong("Settings", 34.));
                ui.add_space(18.);
                for (section, label, icon) in SECTIONS {
                    let (bounds, _) = ui
                        .allocate_exact_size(vec2(ui.available_width(), 54.), egui::Sense::hover());
                    let r = hit(ui, section, bounds, label);
                    if r.clicked() {
                        self.settings_section = section;
                    }
                    let active = self.settings_section == section;
                    if active || r.has_focus() || r.hovered() {
                        ui.painter().rect_filled(
                            bounds,
                            9,
                            if active { SELECTED } else { crate::skin::HOVER },
                        );
                    }
                    paint_icon(ui, bounds.left_center() + vec2(25., 0.), icon, 24., INK);
                    text(
                        ui,
                        rect(bounds, 50., 0., bounds.width() - 52., 54.),
                        Align::Min,
                        label,
                        if active { bold(21.) } else { regular(21.) },
                        INK,
                    );
                }
            });
            rule(ui, nav.right_top(), nav.right_bottom());
            let pad = (body.width() * 0.026).min(45.);
            zone(
                ui,
                "settings page",
                body.with_min_x(nav.right()).shrink2(vec2(pad, 20.)),
            )
        } else {
            let mut page = zone(ui, "settings compact", body.shrink2(vec2(12., 10.)));
            page.horizontal_wrapped(|ui| {
                ui.label(strong("Settings", 25.));
                egui::ComboBox::from_id_salt("section")
                    .selected_text(self.settings_section.title())
                    .width(162.)
                    .show_ui(ui, |ui| {
                        for (section, label, _) in SECTIONS {
                            ui.selectable_value(&mut self.settings_section, section, label);
                        }
                    });
            });
            page.separator();
            page
        };
        egui::ScrollArea::vertical()
            .id_salt(("settings", self.settings_section))
            .auto_shrink([false, false])
            .show(&mut content, |ui| {
                ui.add_space(6.);
                ui.label(strong(
                    self.settings_section.title(),
                    if ui.available_width() > 510. {
                        40.
                    } else {
                        29.
                    },
                ));
                ui.add_space(5.);
                self.section_contents(ui);
                self.preference_actions(ui);
            });
    }

    fn section_contents(&mut self, ui: &mut Ui) {
        match self.settings_section {
            Section::General => self.general_preferences(ui),
            Section::Providers => {
                let status = if self.assistant.checking_accounts() {
                    "Checking…"
                } else if self.assistant.connected() {
                    "Connected"
                } else {
                    "Not connected"
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(strong(self.assistant.provider().name(), 24.));
                    ui.colored_label(
                        if self.assistant.connected() {
                            GREEN
                        } else {
                            MUTED
                        },
                        status,
                    );
                    if action(ui, "Manage account", "", 190., 45., false).clicked() {
                        self.manage_account = true;
                    }
                });
                let (row, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 48.), egui::Sense::hover());
                if self.assistant.usage_strip(ui, row) {
                    self.manage_account = true;
                }
            }
            Section::AdvancedAi => {
                self.settings.web.controls(ui);
                ui.checkbox(
                    &mut self.settings.brainstorm,
                    "Brainstorm first when describing a new idea",
                );
                self.assistant.policy_ui(ui);
                ui.label(strong("Message context", 23.));
                ui.label("Sending includes your project, chat and selected attachments.");
                ui.add_space(16.);
                ui.label(strong("Suggested design edits", 23.));
                ui.label("Review changes before applying them to the project.");
            }
            Section::Advanced => memory::controls(ui, &mut self.settings.geometry_memory_bps),
            Section::Export => self.export_preferences(ui),
            Section::Knowledge => {
                self.knowledge.show(ui, self.view.as_deref());
            }
            Section::Validation => {
                ui.label(strong("Printer fit", 23.));
                if let Some(v) = &self.view {
                    if v.fit.is_empty() {
                        ui.label("No fit warnings for the active plate.");
                    }
                    for warning in &v.fit {
                        ui.label(warning);
                    }
                } else {
                    ui.label("Open a project to check the active plate.");
                }
                ui.label("Review all selected plates before export.");
                ui.collapsing("Advanced", |ui| self.verification_ui(ui));
            }
            Section::Diagnostics => {
                ui.collapsing("Slicing verification", |ui| self.verification_ui(ui));
                ui.label(concat!("Layerwork ", env!("CARGO_PKG_VERSION")));
                let label = if self.log.is_enabled() {
                    "Debug logging is on. New chats are recorded locally."
                } else {
                    "Debug logging is off."
                };
                ui.label(label);
                ui.add_space(14.);
                if action(ui, "Debug logs", "", 170., 45., false).clicked() {
                    self.show_debug_logs();
                }
                ui.separator();
                self.support_ui(ui);
                ui.collapsing("Local integrations", |ui| self.integration_preferences(ui));
            }
        }
    }

    fn general_preferences(&mut self, ui: &mut Ui) {
        ui.label("Project storage, draft saving, units and startup behavior for all windows.");
        ui.add_space(23.);
        card(
            ui,
            "folder",
            "Project location",
            "Default folder for new projects. Existing projects stay where they are.",
            425.,
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    let width = (ui.available_width() - 112.).max(135.);
                    ui.add_sized(
                        [width, 44.],
                        egui::TextEdit::singleline(&mut self.settings.directory)
                            .font(regular(19.))
                            .vertical_align(Align::Center),
                    );
                    if action(ui, "Change", "", 97., 44., false).clicked() {
                        self.pick(ui.ctx(), Pick::ProjectLocation);
                    }
                });
            },
        );
        switch(
            ui,
            "save",
            "Save assistant recovery markers",
            "Applied edits always save to the branch draft.",
            &mut self.settings.autosave,
        );
        switch(
            ui,
            "rotate-ccw",
            "Restore last project",
            "Reopen the most recent project at startup when available.",
            &mut self.settings.restore_last_project,
        );
        let detail = "Dimensions and measurements. Printer settings use millimeters.";
        card(ui, "ruler", "Default units", detail, 186., |ui| {
            use preferences::Units;
            let units = &mut self.settings.units;
            egui::ComboBox::from_id_salt("model units")
                .width(172.)
                .selected_text(match units {
                    Units::Millimeters => "Millimeters",
                    Units::Inches => "Inches",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(units, Units::Millimeters, "Millimeters");
                    ui.selectable_value(units, Units::Inches, "Inches");
                });
        });
        switch(
            ui,
            "panel-left",
            "Sidebar collapsed",
            "Start new windows with an icon-only sidebar.",
            &mut self.settings.sidebar_collapsed,
        );
    }

    fn export_preferences(&mut self, ui: &mut Ui) {
        let slicer = self.settings_slicer;
        let (selector, _) = ui.allocate_exact_size(
            vec2(ui.available_width().min(360.), 44.),
            egui::Sense::hover(),
        );
        let label = format!("{} executable", slicer.name());
        let response = hit(ui, "slicer-setting", selector, &label);
        surface(ui, &response, false);
        text(
            ui,
            selector.shrink2(vec2(12., 0.)),
            Align::Min,
            &label,
            regular(19.),
            INK,
        );
        paint_icon(
            ui,
            selector.right_center() - vec2(21., 0.),
            "chevron-down",
            21.,
            INK,
        );
        popup(ui, &response, selector.width() - 16., |ui| {
            for candidate in Slicer::ALL {
                if item(ui, "", candidate.name(), slicer == candidate) {
                    self.settings_slicer = candidate;
                }
            }
        });
        ui.label(
            "Choose the application to launch after export. Leave blank for automatic detection.",
        );
        if self.locations[&slicer].overridden() {
            ui.label(format!(
                "{} overrides this preference for this session.",
                slicer.environment()
            ));
        }
        ui.add_space(12.);
        let hint = self.locations[&slicer].hint().to_owned();
        ui.add_sized(
            [ui.available_width(), 44.],
            egui::TextEdit::singleline(&mut self.locations.get_mut(&slicer).unwrap().draft)
                .hint_text(hint)
                .font(regular(19.))
                .vertical_align(Align::Center),
        );
        ui.horizontal_wrapped(|ui| {
            if action(ui, "Browse", "", 104., 44., false).clicked() {
                self.pick(ui.ctx(), Pick::StudioDefault(slicer));
            }
            if action(ui, "Auto", "", 81., 44., false).clicked() {
                self.locations.get_mut(&slicer).unwrap().draft.clear();
            }
        });
    }

    pub(super) fn printers_ui(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical()
            .id_salt("printer defaults")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let w = (ui.available_width() - 24.).clamp(220., 1288.);
                let tight = w < 535.;
                let one_row = w >= 985.;
                let (outer, _) = ui.allocate_exact_size(
                    vec2(
                        ui.available_width(),
                        if one_row {
                            146.
                        } else if tight {
                            266.
                        } else {
                            206.
                        },
                    ),
                    egui::Sense::hover(),
                );
                let panel =
                    egui::Align2::CENTER_TOP.align_size_within_rect(vec2(w, outer.height()), outer);
                let start = 0.;
                let field = |x, y, width, h| rect(panel, x, y, width, h);
                text(
                    ui,
                    field(0., 10., w, 56.),
                    Align::Min,
                    "Printers",
                    bold(34.),
                    INK,
                );
                let available = w - start;
                let printer_w = if tight {
                    w
                } else {
                    (available * 0.45).clamp(262., 320.)
                };
                super::create::printer_control(
                    ui,
                    field(start, 79., printer_w, 44.),
                    &mut self.settings.printer,
                    false,
                );
                let nozzle_w = if one_row {
                    (available * 0.23).min(260.)
                } else {
                    available - printer_w - 18.
                };
                let nozzle = if tight {
                    field(0., 139., w, 44.)
                } else {
                    field(start + printer_w + 18., 79., nozzle_w, 44.)
                };
                let build_plate = if one_row {
                    let x = start + printer_w + nozzle_w + 36.;
                    field(x, 79., w - x, 44.)
                } else {
                    field(start, if tight { 199. } else { 139. }, available, 44.)
                };
                if w >= 760. {
                    text(
                        ui,
                        field(345., 10., w - 345., 56.),
                        Align::Max,
                        "Saved per printer for new projects",
                        regular(18.),
                        MUTED,
                    );
                }
                let printer = self.settings.printer;
                let hardware = self.settings.hardware.get_mut(printer);
                let nozzle_label = |n: Nozzle| format!("{} mm nozzle", n.mm());
                hardware_picker(ui, "nozzle", nozzle, &nozzle_label(hardware.nozzle), |ui| {
                    for option in Nozzle::ALL
                        .into_iter()
                        .filter(|n| printer.supports_nozzle(*n))
                    {
                        let selected = option == hardware.nozzle;
                        if item(
                            ui,
                            if selected { "check" } else { "" },
                            &nozzle_label(option),
                            selected,
                        ) {
                            hardware.nozzle = option;
                        }
                    }
                });
                hardware_picker(
                    ui,
                    "build-plate",
                    build_plate,
                    hardware.surface.label(),
                    |ui| {
                        for option in BuildSurface::ALL {
                            if !option.supports(printer) {
                                ui.add_enabled(
                                    false,
                                    egui::Button::new(format!("{} · unavailable", option.label()))
                                        .frame(false),
                                );
                                continue;
                            }
                            let selected = option == hardware.surface;
                            if item(
                                ui,
                                if selected { "check" } else { "" },
                                option.label(),
                                selected,
                            ) {
                                hardware.surface = option;
                            }
                        }
                    },
                );
                self.preference_actions(ui);
                self.physical_printers(ui);
            });
    }
}

#[derive(Clone, Copy, Eq, PartialEq, Hash)]
pub(super) enum Section {
    General,
    Providers,
    AdvancedAi,
    Advanced,
    Export,
    Knowledge,
    Validation,
    Diagnostics,
}

const SECTIONS: [(Section, &str, &str); 8] = [
    (Section::General, "General", "settings"),
    (Section::Providers, "AI providers", "sparkles"),
    (Section::AdvancedAi, "Advanced AI", "layers"),
    (Section::Export, "Export", "download"),
    (Section::Knowledge, "Local knowledge", "book-open"),
    (Section::Validation, "Validation", "shield-check"),
    (Section::Diagnostics, "Diagnostics", "activity"),
    (Section::Advanced, "Advanced", "settings"),
];

impl Section {
    fn title(self) -> &'static str {
        SECTIONS.iter().find(|s| s.0 == self).unwrap().1
    }
}

fn switch(ui: &mut Ui, icon: &str, title: &str, detail: &str, value: &mut bool) {
    card(ui, icon, title, detail, 65., |ui| {
        let (bounds, _) = ui.allocate_exact_size(vec2(62., 33.), egui::Sense::hover());
        let mut response = hit(ui, title, bounds, title);
        if response.clicked() {
            *value = !*value;
            response.mark_changed();
        }
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *value, title)
        });
        ui.painter()
            .rect_filled(bounds, 17, if *value { ACTION } else { BORDER });
        ui.painter().circle_filled(
            bounds.center() + vec2(if *value { 14.5 } else { -14.5 }, 0.),
            14.,
            Color32::WHITE,
        );
        if response.has_focus() || response.hovered() {
            ui.painter().rect_stroke(
                bounds.expand(2.),
                18,
                egui::Stroke::new(1., INK),
                egui::StrokeKind::Outside,
            );
        }
    });
}

fn card(
    ui: &mut Ui,
    icon: &str,
    title: &str,
    detail: &str,
    width: f32,
    mut controls: impl FnMut(&mut Ui),
) {
    let wide = ui.available_width() > width + 420.;
    let pad = if wide { 19 } else { 12 };
    egui::Frame::NONE
        .inner_margin(pad)
        .corner_radius(12)
        .stroke(egui::Stroke::new(1., LINE))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let description = |ui: &mut Ui| {
                ui.label(strong(title, if wide { 24. } else { 20. }));
                ui.label(RichText::new(detail).font(regular(17.)).color(MUTED));
            };
            if wide {
                ui.horizontal(|ui| {
                    let (tile, _) = ui.allocate_exact_size(vec2(52., 56.), egui::Sense::hover());
                    paint_icon(ui, tile.center(), icon, 32., INK);
                    let space = ui.available_width() - width - ui.spacing().item_spacing.x;
                    ui.allocate_ui_with_layout(
                        vec2(space, 56.),
                        egui::Layout::top_down(Align::Min),
                        description,
                    );
                    ui.allocate_ui_with_layout(
                        vec2(width, 56.),
                        egui::Layout::left_to_right(Align::Center),
                        &mut controls,
                    );
                });
            } else {
                description(ui);
                ui.add_space(5.);
                controls(ui);
            }
        });
    ui.add_space(13.);
}
