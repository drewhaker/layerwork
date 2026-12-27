//! The composer and review share one draft. Back keeps edits and never sends.
use super::*;
use crate::skin::{forward, icon, SELECTED};

impl App {
    pub(super) fn photo_dialog(&mut self, ctx: &egui::Context) {
        let size = ctx.screen_rect().size();
        let id = egui::Id::new(("request", Dialog::Attachments));
        let reviewing = self.assistant.media.reviewing();
        let compact = size.x < 800.;
        let mut close = false;
        let mut send = false;
        let mut approved = None;
        let response = egui::Modal::new(id)
            .area(egui::Modal::default_area(id).default_height(size.y - 30.))
            .frame(egui::Frame::window(&ctx.style()).inner_margin(if compact { 15 } else { 28 }))
            .show(ctx, |ui| {
                if self.busy || self.picker.is_some() {
                    ui.disable();
                }
                let width = (size.x - if compact { 48. } else { 84. }).min(if reviewing {
                    948.
                } else {
                    1060.
                });
                ui.set_width(width);
                ui.horizontal(|ui| {
                    if !compact {
                        let (tile, _) = ui.allocate_exact_size(vec2(62., 62.), Sense::hover());
                        ui.painter().rect_filled(tile, 10, SELECTED);
                        paint_icon(ui, tile.center(), "box", 36., INK);
                    }
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - 58.).max(0.));
                        ui.spacing_mut().item_spacing.y = 3.;
                        let heading = if reviewing {
                            "Review photos"
                        } else {
                            "Add photos"
                        };
                        ui.label(strong(heading, if compact { 25. } else { 34. }));
                        let context = self.view.as_ref().map_or_else(
                            || "Assistant".to_owned(),
                            |v| {
                                format!(
                                    "Assistant   /   {}   /   {}",
                                    self.projects.header_name(v),
                                    v.branch
                                )
                            },
                        );
                        ui.add(egui::Label::new(context).truncate());
                    });
                    close = ui
                        .add(egui::Button::new(icon("x", 26.)).frame(false))
                        .on_hover_text("Close photos")
                        .clicked();
                });
                ui.separator();

                let logging = self.assistant.log.is_enabled();
                let footer = if reviewing {
                    let line = if compact { 36. } else { 0. };
                    172. + line + if logging { 32. } else { 0. }
                } else {
                    0.
                };
                egui::ScrollArea::vertical()
                    .id_salt((id, reviewing))
                    .max_height((size.y - 184. - footer).max(90.))
                    .show(ui, |ui| {
                        self.attachment_controls(ui);
                        let a = &mut self.assistant;
                        if a.media.reviewing() && a.checkpoint.is_none() {
                            let ready = a.flight.is_none()
                                && !a.reviewing()
                                && self.preview.is_none()
                                && self.concept.is_none()
                                && self.model_state.past.is_none()
                                && self.view.as_ref().is_some_and(|v| !v.readonly)
                                && !self.busy;
                            let provider = a.provider().name().to_owned();
                            approved = a.media.measurements_ui(ui, &provider, ready);
                        }
                    });
                if !reviewing || !self.assistant.media.reviewing() {
                    return;
                }
                let a = &mut self.assistant;
                let ready = a.flight.is_none() && !a.reviewing() && self.preview.is_none();
                ui.add_enabled_ui(ready, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("photo-message")
                        .max_height(94.)
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut a.input.prompt)
                                    .hint_text("Ask about these photos…")
                                    .desired_width(ui.available_width())
                                    .desired_rows(3)
                                    .font(regular(if compact { 17. } else { 20. }))
                                    .margin(egui::Margin::same(10))
                                    .char_limit(8192),
                            );
                        });
                });
                ui.separator();
                if logging {
                    let (row, _) = ui.allocate_exact_size(vec2(width, LOG_ROW), Sense::hover());
                    logging_note(ui, row);
                }
                let notice = format!(
                    "Send shares {} photo(s), chat and project context with {}.",
                    a.media.shared_count(),
                    a.provider().name()
                );
                let note = if a.media.measuring() {
                    notice.as_str()
                } else if a.checkpoint.is_some() {
                    "Includes photos, your message and checkpoint context."
                } else {
                    "Includes photos, your message and project context."
                };
                let mut buttons = |ui: &mut Ui| {
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let tiny = width < 345.;
                        send = ui
                            .add_enabled_ui(ready && !a.input.prompt.trim().is_empty(), |ui| {
                                forward(
                                    ui,
                                    if tiny {
                                        "Send"
                                    } else {
                                        a.provider().send_label()
                                    },
                                    if tiny { 120. } else { 242. },
                                    48.,
                                )
                                .clicked()
                            })
                            .inner;
                        close |=
                            action(ui, "Back", "", if compact { 85. } else { 112. }, 48., false)
                                .clicked();
                    });
                };
                if compact {
                    ui.small(note);
                    buttons(ui);
                } else {
                    ui.horizontal(|ui| {
                        ui.label(icon("info", 21.));
                        let notice =
                            ui.painter()
                                .layout(note.into(), regular(18.), INK, width - 424.);
                        ui.label(notice);
                        buttons(ui);
                    });
                }
            });
        if let Some(dimensions) = approved {
            self.cad = Some(crate::desktop::cad::Editor::knob(dimensions));
            self.assistant.media.clear();
            self.assistant.dialog = None;
            let [diameter, height, bore] = dimensions;
            self.status=format!("Approved knob · diameter {diameter} mm · height {height} mm · shaft opening {bore} mm");
            self.error = false;
            return;
        }
        if !self.busy && self.picker.is_none() && (send || close || response.should_close()) {
            self.assistant.media.back_to_review();
            self.assistant.dialog = None;
            if send {
                self.submit_request();
            } else {
                self.assistant.focus_prompt = true;
            }
        }
    }
}
