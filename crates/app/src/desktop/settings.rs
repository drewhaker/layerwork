//! Editable defaults are separate from both the open design and account state.
use super::widgets::{hit, item, popup, rect, rule, surface, text, zone};
use super::*;
use crate::skin::{action, bold, paint_icon, regular, GREEN, MUTED, SELECTED};
use egui::{vec2, Align, Align2, Rect, Ui};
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

fn heading(ui: &Ui, bounds: Rect, label: &str, symbol: &str, narrow: bool) {
    let w = if narrow { 44. } else { 62. };
    let tile = Align2::LEFT_CENTER.align_size_within_rect(vec2(w, w * 0.9), bounds);
    ui.painter().rect_filled(tile, 13, SELECTED);
    if symbol == "chatgpt" {
        let id = egui::Id::new("chatgpt-mark");
        let handle = ui
            .ctx()
            .data(|d| d.get_temp::<egui::TextureHandle>(id))
            .unwrap_or_else(|| {
                let icon =
                    eframe::icon_data::from_png_bytes(include_bytes!("../../assets/chatgpt.png"))
                        .expect("ChatGPT mark");
                // The supplied mark has an opaque tile. Use its dark strokes as
                // a mask so all three headings share the same background.
                let mask = egui::ColorImage {
                    size: [icon.width as usize, icon.height as usize],
                    pixels: icon
                        .rgba
                        .chunks_exact(4)
                        .map(|px| {
                            let coverage = 236_u8.saturating_sub(px[1]) as f32 / 226.;
                            Color32::from_white_alpha((coverage * 255.) as u8)
                        })
                        .collect(),
                };
                let h = ui.ctx().load_texture("ChatGPT", mask, Default::default());
                ui.ctx().data_mut(|d| d.insert_temp(id, h.clone()));
                h
            });
        ui.painter().image(
            handle.id(),
            tile,
            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            INK,
        );
    } else {
        paint_icon(ui, tile.center(), symbol, w * 0.54, INK);
    }
    let x = w + if narrow { 12. } else { 18. };
    text(
        ui,
        rect(bounds, x, 0., bounds.width() - x, bounds.height()),
        Align::Min,
        label,
        bold(if narrow { 24. } else { 31. }),
        INK,
    );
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

    pub(super) fn settings_ui(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical()
            .id_salt("preferences")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.physical_printers(ui);
                let w = (ui.available_width()
                    - if ui.available_width() > 980. {
                        90.
                    } else {
                        36.
                    })
                .clamp(240., 1288.);
                let narrow = w < 825.;
                let tight = w < 535.;
                let one_row = w >= 985.;
                let extra = if tight {
                    105.
                } else if narrow {
                    51.
                } else {
                    0.
                };
                let divider_y = if one_row {
                    826.
                } else if tight {
                    940.
                } else {
                    880.
                };
                let (outer, _) = ui.allocate_exact_size(
                    vec2(ui.available_width(), divider_y + 95. + extra),
                    egui::Sense::hover(),
                );
                let panel =
                    Align2::CENTER_TOP.align_size_within_rect(vec2(w, outer.height()), outer);
                let field = |x, y, width, h| {
                    rect(panel, x, if y >= 299. { y + extra } else { y }, width, h)
                };
                let start = if narrow { 0. } else { 80. };
                let input = if narrow { 0. } else { 390. };
                let text_size = if narrow { 18. } else { 22. };
                let title = |ui: &Ui, top, label, symbol| {
                    heading(ui, field(0., top, w, 56.), label, symbol, narrow)
                };
                let line = |ui: &Ui, y, x| {
                    let r = field(x, y, w - x, 0.);
                    rule(ui, r.min, r.max);
                };
                text(
                    ui,
                    field(0., if narrow { 12. } else { 27. }, w, 62.),
                    Align::Min,
                    "Settings",
                    bold(if narrow { 36. } else { 45. }),
                    INK,
                );
                let logging = self.log.is_enabled();
                text(
                    ui,
                    field(0., if narrow { 63. } else { 86. }, w, 23.),
                    Align::Min,
                    concat!("Layerwork ", env!("CARGO_PKG_VERSION")),
                    regular(16.),
                    MUTED,
                );
                let width = if w < 348. {
                    94.
                } else if tight {
                    156.
                } else {
                    220.
                };
                let log_button = field(w - width, if narrow { 19. } else { 34. }, width, 46.);
                let r = hit(ui, "debug logs", log_button, "Debug logs");
                surface(ui, &r, logging);
                let left = if tight { 16. } else { 42. };
                if !tight {
                    paint_icon(
                        ui,
                        log_button.left_center() + vec2(23., 0.),
                        "scroll-text",
                        23.,
                        ACTION,
                    );
                }
                text(
                    ui,
                    rect(log_button, left, 0., width - left - 8., 46.),
                    Align::Min,
                    if w < 348. { "Logs" } else { "Debug logs" },
                    regular(if tight { 17. } else { 21. }),
                    INK,
                );
                text(
                    ui,
                    rect(log_button, width - 47., 0., 35., 46.),
                    Align::Max,
                    if logging { "On" } else { "Off" },
                    bold(16.),
                    if logging { ACTION } else { MUTED },
                );
                if r.on_hover_text("Review local events and chat logging")
                    .clicked()
                {
                    self.show_debug_logs();
                }
                title(ui, if narrow { 87. } else { 123. }, "Locations", "folder");
                let y = if narrow { 145. } else { 191. };
                text(
                    ui,
                    field(start, y, w - start, 44.),
                    Align::Min,
                    "Default project location",
                    regular(text_size),
                    INK,
                );
                let box_y = if narrow { 190. } else { 192. };
                let width = (w - input).min(677.);
                let loc = field(input + 1., box_y, width - 2., 44.);
                let mut input_ui = zone(ui, "storage", loc.expand(1.));
                input_ui.put(
                    loc,
                    egui::TextEdit::singleline(&mut self.settings.directory)
                        .font(regular(text_size))
                        .margin(egui::Margin::symmetric(18, 0))
                        .vertical_align(Align::Center),
                );
                let y = box_y + 54.;
                let selector = field(start, y, if narrow { w } else { input - start - 16. }, 42.);
                let response = hit(ui, "slicer-setting", selector, "Slicer executable");
                surface(ui, &response, false);
                text(
                    ui,
                    selector.shrink2(vec2(12., 0.)),
                    Align::Min,
                    &format!("{} executable", self.settings_slicer.name()),
                    regular(text_size.min(19.)),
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
                        if item(ui, "", candidate.name(), self.settings_slicer == candidate) {
                            self.settings_slicer = candidate;
                        }
                    }
                });
                let slicer = self.settings_slicer;
                let location = self.locations.get_mut(&slicer).unwrap();
                let y = if narrow { y + 43. } else { y };
                let button_space = if tight { 0. } else { 205. };
                let box_width = (w - input - button_space).min(677.);
                let loc = field(input + 1., y, box_width - 2., 44.);
                let hint = location.hint().to_owned();
                let mut path_ui = zone(ui, "studio path", loc.expand(1.));
                path_ui
                    .put(
                        loc,
                        egui::TextEdit::singleline(&mut location.draft)
                            .hint_text(&hint)
                            .font(regular(text_size))
                            .margin(egui::Margin::symmetric(14, 0))
                            .vertical_align(Align::Center),
                    )
                    .on_hover_text(if location.overridden() {
                        format!(
                            "{} overrides this preference for this session.",
                            slicer.environment()
                        )
                    } else {
                        format!("Leave blank for automatic detection ({hint}).")
                    });
                let x = if tight { 0. } else { input + box_width + 10. };
                let y = if tight { y + 53. } else { y };
                let mut browse = zone(ui, "browse studio", field(x, y, 104., 44.));
                if action(&mut browse, "Browse", "", 104., 44., false)
                    .on_hover_text(format!("Locate {} on this computer", slicer.name()))
                    .clicked()
                {
                    self.pick(ui.ctx(), Pick::StudioDefault(slicer));
                }
                let mut reset = zone(ui, "reset studio", field(x + 114., y, 81., 44.));
                if action(&mut reset, "Auto", "", 81., 44., false)
                    .on_hover_text(format!(
                        "Clear the saved path and detect {} automatically",
                        slicer.name()
                    ))
                    .clicked()
                {
                    self.locations.get_mut(&slicer).unwrap().draft.clear();
                }
                line(ui, 299., 0.);
                title(ui, 323., "ChatGPT", "chatgpt");
                let title_text = if tight { "Account" } else { "Personal account" };
                let account = if tight { 119. } else { 196. };
                let left = if narrow {
                    if tight {
                        93.
                    } else {
                        198.
                    }
                } else {
                    input
                };
                text(
                    ui,
                    field(start, 387., left - start, 44.),
                    Align::Min,
                    title_text,
                    regular(text_size),
                    INK,
                );
                let connected = self.assistant.connected();
                let status = if self.assistant.checking_accounts() {
                    "Checking…"
                } else if connected {
                    "Connected"
                } else if tight {
                    "Offline"
                } else {
                    "Not connected"
                };
                let pin = field(left, 387., w - left - account - 8., 44.);
                ui.painter().circle_filled(
                    pin.left_center() + vec2(9., 0.),
                    if tight { 6. } else { 8. },
                    if connected {
                        GREEN
                    } else {
                        Color32::from_gray(155)
                    },
                );
                text(
                    ui,
                    rect(
                        pin,
                        if tight { 21. } else { 29. },
                        0.,
                        pin.width() - 23.,
                        44.,
                    ),
                    Align::Min,
                    status,
                    regular(if tight { 16. } else { 21. }),
                    INK,
                );
                let manage = field(w - account, 386., account, 45.);
                let r = hit(ui, "account settings", manage, "Manage account");
                surface(ui, &r, false);
                text(
                    ui,
                    manage,
                    Align::Center,
                    if tight { "Manage" } else { "Manage account" },
                    regular(if tight { 17. } else { 21. }),
                    INK,
                );
                if r.clicked() {
                    self.manage_account = true;
                }
                line(ui, 445., start);
                text(
                    ui,
                    field(start, 451., left - start, 48.),
                    Align::Min,
                    if tight { "Weekly" } else { "Weekly usage" },
                    regular(text_size),
                    INK,
                );
                if self
                    .assistant
                    .usage_strip(ui, field(left, 451., w - left, 48.))
                {
                    self.manage_account = true;
                }
                line(ui, 510., start);
                for (y, label, value) in [
                    (
                        512.,
                        if tight { "On send" } else { "Message context" },
                        if tight {
                            "Project + chat"
                        } else {
                            "Project, chat and attachments"
                        },
                    ),
                    (
                        572.,
                        if tight {
                            "Design edits"
                        } else {
                            "Suggested design edits"
                        },
                        if tight {
                            "Preview first"
                        } else {
                            "Preview before applying"
                        },
                    ),
                ] {
                    text(
                        ui,
                        field(start, y, w - start, 55.),
                        Align::Min,
                        label,
                        regular(text_size),
                        INK,
                    );
                    text(
                        ui,
                        field(start, y, w - start, 55.),
                        Align::Max,
                        value,
                        regular(if tight { 15. } else { 19. }),
                        MUTED,
                    );
                    if y == 512. {
                        line(ui, 570., start);
                    }
                }
                line(ui, 650., 0.);
                title(ui, 676., "Printer defaults", "printer");
                let available = w - start;
                let printer_w = if tight {
                    w
                } else {
                    (available * 0.45).clamp(262., 320.)
                };
                super::create::printer_control(
                    ui,
                    field(start, 745., printer_w, 44.),
                    &mut self.settings.printer,
                    false,
                );
                let nozzle_w = if one_row {
                    (available * 0.23).min(260.)
                } else {
                    available - printer_w - 18.
                };
                let nozzle = if tight {
                    field(0., 805., w, 44.)
                } else {
                    field(start + printer_w + 18., 745., nozzle_w, 44.)
                };
                let build_plate = if one_row {
                    let x = start + printer_w + nozzle_w + 36.;
                    field(x, 745., w - x, 44.)
                } else {
                    field(start, if tight { 865. } else { 805. }, available, 44.)
                };
                if w >= 760. {
                    text(
                        ui,
                        field(345., 676., w - 345., 56.),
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
                let y = divider_y;
                line(ui, y, 0.);
                let width = if tight { w } else { 226. };
                let mut controls = zone(
                    ui,
                    "save preferences",
                    field(w - width, y + 22., width, 58.),
                );
                if action(&mut controls, "Save changes", "", width, 55., true).clicked() {
                    let trace = self.log.start("Save settings");
                    match self.save_settings() {
                        Ok(()) => {
                            trace.succeed("Preferences saved");
                            let changed = self.defaults.directory != self.settings.directory
                                || self.defaults.previous_locations
                                    != self.settings.previous_locations;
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
            });
    }
}
