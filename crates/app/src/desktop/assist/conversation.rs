//! Keep the model on screen while composing. Enter and the arrow send the
//! message directly. Applying any proposed edits remains a separate action.
use super::*;
use crate::{
    desktop::widgets::{hit, item, popup, preview_action, rect, text, zone},
    skin::{action, bold, paint_icon, regular, strong, MUTED, PAPER},
};
use egui::{vec2, Align, Rect, Sense, Stroke, StrokeKind, Ui};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Dialog {
    Context,
    Attachments,
    Approval,
    Names,
}

const INTENTS: &[(Intent, &str, &str)] = &[
    (Intent::Design, "Model", "box"),
    (Intent::Reference, "From photo", "image"),
    (Intent::Inspect, "Ask", "message-square"),
    (Intent::History, "History", "git-branch"),
    (Intent::Test, "Test result", "clipboard-check"),
    (Intent::Label, "Scan label", "scan-barcode"),
    (Intent::Export, "Handoff", "printer"),
];

const LOG_ROW: f32 = 22.;

fn logging_note(ui: &Ui, bounds: Rect) {
    ui.painter()
        .circle_filled(bounds.left_center() + vec2(12., 0.), 4., crate::skin::AMBER);
    text(
        ui,
        rect(bounds, 26., 0., bounds.width() - 26., bounds.height()),
        Align::Min,
        CHAT_LOG_NOTICE,
        bold(14.),
        INK,
    );
    ui.interact(bounds, ui.id().with("chat-logging"), Sense::hover())
        .on_hover_text("New messages and replies are saved on this computer. Open Debug logs in Settings to stop logging or delete saved logs.");
}

/// Keep the inclusion notice visible at the send control, including when
/// the conversation has scrolled. The tooltip spells out the full scope.
fn send_note(ui: &Ui, bounds: Rect, historical: bool, attached: usize, compact: bool) {
    let scope = if historical { "checkpoint" } else { "project" };
    let mut label = format!("Sends chat and {scope}");
    if !compact {
        label.push_str(" details");
    }
    if attached > 0 {
        let unit = if attached == 1 { "still" } else { "stills" };
        label.push_str(&format!(" · {attached} {unit}"));
    }
    paint_icon(ui, bounds.left_center() + vec2(12., 0.), "info", 16., MUTED);
    text(
        ui,
        rect(bounds, 26., 0., bounds.width() - 26., bounds.height()),
        Align::Min,
        &label,
        regular(if compact { 14. } else { 15. }),
        MUTED,
    );
    let info = ui.interact(bounds, ui.id().with("message-scope"), Sense::hover());
    info.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &label));
    info.on_hover_text(if historical {
        "ChatGPT gets this chat, all saved plates at the selected checkpoint, material assignments, settings, available filaments, history, test notes and every attached still."
    } else {
        "ChatGPT gets this chat, all project plates, material assignments, settings, available filaments, history, test notes and every attached still."
    });
}

fn bubble(ui: &mut Ui, logo: &egui::TextureHandle, user: bool, message: &str) {
    if message.is_empty() {
        return;
    }
    let w = ui.available_width();
    let narrow = w < 326.;
    let margin = if narrow { 41. } else { 55. };
    let pad = if narrow { 11. } else { 15. };
    let body = ui.painter().layout(
        message.into(),
        regular(if narrow {
            17.
        } else if user {
            18.5
        } else {
            19.5
        }),
        INK,
        w - margin - 2. * pad,
    );
    let h = (body.size().y + 30.).max(57.);
    let (row, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    if !ui.is_rect_visible(row) {
        return;
    }
    let card = rect(row, margin, 0., w - margin, h);
    let center = row.left_center() + vec2(if narrow { 17. } else { 22. }, 0.);
    let center = egui::pos2(center.x, row.top() + (h / 2.).min(35.));
    let diameter = if narrow { 29. } else { 35. };
    if user {
        ui.painter()
            .circle_filled(center, diameter * 0.57, Color32::from_rgb(242, 243, 246));
        paint_icon(ui, center, "user-round", diameter * 0.73, INK);
    } else {
        ui.painter().image(
            logo.id(),
            Rect::from_center_size(center, vec2(diameter, diameter)),
            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            PAPER,
        );
    }
    ui.painter().rect_filled(
        card,
        13,
        if user {
            Color32::from_rgb(221, 248, 238)
        } else {
            Color32::from_rgb(244, 244, 247)
        },
    );
    let content = rect(
        card,
        pad,
        (h - body.size().y) / 2.,
        card.width() - 2. * pad,
        body.size().y + 1.,
    );
    let mut message = zone(ui, ("bubble", user), content);
    message.add(egui::Label::new(body).selectable(true));
}

impl Assistant {
    /// Fetching models, signing out and switching accounts can also happen
    /// in Settings. Any unaccepted remote preview belongs to one account.
    pub(in crate::desktop) fn identity(&self) -> Option<&str> {
        if self
            .flight
            .as_ref()
            .is_some_and(|f| f.label == "Signing out")
        {
            return None;
        }
        self.current.as_ref().map(|a| a.id.as_str())
    }
    pub(super) fn change_intent(&mut self, intent: Intent) {
        let dialog = self.dialog;
        let prompt = std::mem::take(&mut self.input.prompt);
        let label = self.input.intent == Intent::Label;
        let attachments = std::mem::take(&mut self.media);
        self.choose_intent(intent);
        self.media = attachments;
        self.dialog = dialog;
        if !label && !prompt.is_empty() && intent != Intent::Label {
            self.input.prompt = prompt;
        }
    }
    /// The active preview, approval or answer has its own presentation below
    /// the transcript. A repeated question still needs its earlier answer.
    fn prior_turns(&self, preview: bool) -> &[(String, String)] {
        if self.local_trace.is_none()
            && (preview || self.approval.is_some() || !self.answer.is_empty())
        {
            if let Some(((question, _), prior)) = self.turns.split_last() {
                if *question == self.question {
                    return prior;
                }
            }
        }
        &self.turns
    }

    pub(super) fn progress(&self, ui: &mut Ui) {
        if let Some(job) = &self.flight {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label(job.label);
                if ui.button("Cancel").clicked() {
                    job.cancel.store(true, Ordering::Release);
                }
            });
        }
        if !self.status.is_empty() {
            ui.colored_label(
                if self.error {
                    ui.visuals().error_fg_color
                } else {
                    TEAL
                },
                &self.status,
            );
            if self.status.contains("Manage usage") {
                usage(ui);
            }
        }
    }
}

impl App {
    pub(in crate::desktop) fn conversation(&mut self, ui: &mut Ui, v: &View) {
        let bounds = ui.max_rect();
        let w = bounds.width();
        let h = bounds.height();
        let compact = w < 326. || h < 530.;
        let head = if compact { 63. } else { 87. };
        let logging = self.assistant.log.is_enabled();
        let footer = if compact { 148. } else { 176. } + if logging { LOG_ROW } else { 0. };
        let area = rect(
            bounds,
            if compact { 0. } else { 10. },
            0.,
            w - if compact { 0. } else { 10. },
            head,
        );
        text(
            ui,
            rect(
                area,
                0.,
                0.,
                area.width() - 42.,
                if compact { 32. } else { 42. },
            ),
            Align::Min,
            "Design assistant",
            bold(if compact { 23. } else { 27. }),
            INK,
        );
        let design = self.model_state.past.as_ref().map_or_else(
            || self.preview.as_ref().map_or(&v.design, Preview::design),
            |past| &past.design,
        );
        let target = design
            .scene
            .parts
            .get(self.selected)
            .map(|p| p.name.strip_suffix(" (control)").unwrap_or(&p.name))
            .map_or_else(
                || format!("Plate {}", design.plate()),
                |name| format!("{name} · Plate {}", design.plate()),
            );
        text(
            ui,
            rect(
                area,
                0.,
                if compact { 30. } else { 39. },
                area.width() - 40.,
                30.,
            ),
            Align::Min,
            &target,
            regular(if compact { 17. } else { 19. }),
            MUTED,
        );
        let account = hit(
            ui,
            "account",
            rect(bounds, w - 41., 0., 41., 43.),
            "ChatGPT account and model",
        );
        paint_icon(
            ui,
            account.rect.center(),
            "circle-user-round",
            24.,
            if account.hovered() || account.has_focus() || self.assistant.connected() {
                TEAL
            } else {
                MUTED
            },
        );
        if account
            .on_hover_text("ChatGPT account, model and usage")
            .clicked()
        {
            self.manage_account = true;
        }

        let log = rect(bounds, 0., head, w, (h - head - footer).max(68.));
        let mut feed = zone(ui, "conversation", log);
        let state = (
            self.preview.is_some(),
            self.assistant.reviewing(),
            self.assistant.turns.len(),
            &self.assistant.question,
        );
        egui::ScrollArea::vertical()
            .stick_to_bottom(!self.assistant.turns.is_empty())
            .auto_shrink([false, false])
            .id_salt(state)
            .show(&mut feed, |ui| {
                ui.spacing_mut().item_spacing.y = 10.;
                ui.add_space(4.);
                self.thread_ui(ui, v);
                if self.model_state.past.is_some() {
                    // Keep the entire tools card above the sticky usage meter
                    // when there is room. The feed still scrolls on short screens.
                    let space = (ui.available_height() - 199.).clamp(12., 48.);
                    ui.add_space(space * 0.5);
                    ui.painter().hline(
                        ui.max_rect().x_range(),
                        ui.cursor().top(),
                        Stroke::new(1., crate::skin::LINE),
                    );
                    ui.add_space(space * 0.5);
                    self.history_tools(ui);
                }
            });
        let mut footer = zone(ui, "composer", rect(bounds, 0., h - footer, w, footer));
        self.composer(&mut footer, compact, logging);
        self.conversation_dialog(ui.ctx(), v);
    }

    fn thread_ui(&mut self, ui: &mut Ui, v: &View) {
        let a = &self.assistant;
        let assisted = self.preview.as_ref().is_some_and(|p| p.assisted);
        for (i, (question, answer)) in a.prior_turns(assisted).iter().enumerate() {
            ui.push_id(("turn", i), |ui| {
                bubble(ui, &self.logo, true, question);
                ui.add_space(10.);
                bubble(ui, &self.logo, false, answer);
            });
            ui.add_space(5.);
        }
        if !a.question.is_empty() {
            bubble(ui, &self.logo, true, &a.question);
            ui.add_space(10.);
        }
        if let Some(preview) = &self.preview {
            if let Some(answer) = preview.explanation() {
                bubble(ui, &self.logo, false, answer);
                ui.add_space(19.);
            }
            self.chat_preview(ui);
            if self.preview.is_none() {
                self.assistant.question.clear();
            }
            return;
        }
        a.progress(ui);
        if a.flight.is_some() {
            return;
        }
        if let Some((reply, branch)) = a
            .away
            .as_ref()
            .zip(a.packet.as_ref().and_then(|p| p.request.branch()))
        {
            bubble(ui, &self.logo, false, reply);
            ui.label(format!("Return to {branch} to review these changes."));
            if !v.dirty && ui.button(format!("Return to {branch}")).clicked() {
                self.switch_to(branch.to_owned(), None);
            } else if ui.link("Dismiss suggestion").clicked() {
                let reply = reply.clone();
                if let Some(packet) = &a.packet {
                    packet.trace.assistant_message(&reply);
                }
                self.assistant.remember(&reply);
                self.assistant.input.prompt.clear();
                self.assistant.invalidate();
            }
            return;
        }
        if let Some(p) = &a.approval {
            if let Some(plan) = p.history_plan() {
                if super::history::plan(ui, &self.logo, plan) {
                    self.assistant.dialog = Some(Dialog::Approval);
                }
                return;
            }
            bubble(ui, &self.logo, false, &p.description);
            ui.add_space(5.);
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 50.), Sense::hover());
            if preview_action(ui, row, "Review changes", "Review").clicked() {
                self.assistant.dialog = Some(Dialog::Approval);
            }
            if ui.link("Discard suggestion").clicked() {
                self.assistant.discard_suggestion();
            }
            return;
        }
        if !a.answer.is_empty() {
            bubble(ui, &self.logo, false, &a.answer);
        }
        if !a.turns.is_empty() || !a.answer.is_empty() {
            if ui.link("Clear conversation")
                .on_hover_text("Clear this conversation from memory. To delete saved debug logs, open Settings.")
                .clicked()
            {
                self.assistant.clear_conversation();
            }
            return;
        }
        if let Some(past) = &self.model_state.past {
            let prompt = if a.input.intent == Intent::History {
                format!(
                    "Create a branch or tag from {}. Every plate and part will be included.",
                    &past.rev[..8]
                )
            } else {
                format!("Ask about the model as it was at {}.", &past.rev[..8])
            };
            bubble(ui, &self.logo, false, &prompt);
            if a.input.intent == Intent::History {
                ui.add_space(6.);
                if action(
                    ui,
                    "Create branch and tag",
                    "git-branch",
                    ui.available_width(),
                    47.,
                    false,
                )
                .clicked()
                {
                    self.assistant.names = Default::default();
                    self.assistant.dialog = Some(Dialog::Names);
                }
                ui.weak("Local preview · No request sent");
            }
            return;
        }
        self.suggestions(ui, v);
    }

    fn suggestions(&mut self, ui: &mut Ui, v: &View) {
        let part = v.design.scene.parts.get(self.selected);
        let pin = part.filter(|p| matches!(p.shape, Shape::Pin(_)));
        let intro=match self.assistant.input.intent {
            Intent::Design if pin.is_some()=>"Describe a change to the pin or try a few sizes side by side.",
            Intent::Design if part.is_some()=>"Describe a change to this part. You can also choose colors from your filament inventory.",
            Intent::Design=>"What would you like to make? Describe a part or tell me what it should do.",
            Intent::Reference=>"Attach a photo and enter one real measurement to set the scale.",
            Intent::Inspect=>"Ask about this plate, its dimensions or a fit issue.",
            Intent::History=>"Ask for a branch or a tag at this checkpoint, or a checkpoint for your draft.",
            Intent::Test=>"Describe your test and the result for this part.",
            Intent::Label=>"Attach a label photo. Check the printed information before saving a profile.",
            Intent::Export=>"Ask to prepare a Studio handoff. You’ll review the file and materials separately.",
        };
        bubble(ui, &self.logo, false, intro);
        ui.add_space(8.);
        let w = ui.available_width();
        if self.assistant.input.intent == Intent::Design {
            if let Some(p) = pin {
                let control = matches!(p.shape,Shape::Pin(r) if (r.shank_mm-8.9).abs()<0.0001);
                let label = if control {
                    "Try two looser and two tighter pins"
                } else {
                    "Preview five pin sizes"
                };
                if action(ui, label, "boxes", w, 45., false)
                    .on_hover_text("Local tool · Preview 8.7 to 9.1 mm on the current plate")
                    .clicked()
                {
                    let id = p.id.clone();
                    self.act("Preview five pin sizes locally", move |b| {
                        let mut d = b.design.clone();
                        d.pin_variants(&id)?;
                        if d.bytes()? == b.design.bytes()? {
                            return Ok(note("This plate already has the five pin sizes."));
                        }
                        let mut review = Review::new(b, "Arrange five shank diameters", d)?;
                        review.warnings.push(
                            "Pin 3 is the 8.9 mm control. The five sizes are 0.1 mm apart.".into(),
                        );
                        Ok(Notice {
                            preview: Some(Preview::from_review(b, review, true)?),
                            assistant: Some(Update::LocalPins(label)),
                            ..Default::default()
                        })
                    });
                }
                ui.weak("Local preview · No request sent");
            }
            if part.is_some()
                && action(ui, "Work with filament colors", "palette", w, 45., false)
                    .on_hover_text("Draft a question about your in-stock colors")
                    .clicked()
            {
                let a = &mut self.assistant;
                if a.input.prompt.trim().is_empty() {
                    a.input.prompt = "Which colors in my inventory can I use for this part?".into();
                }
                a.focus_prompt = true;
            }
        }
        ui.add_space(12.);
        if self.assistant.checking_accounts() {
            ui.weak("Checking saved accounts…");
        } else if !self.assistant.connected() {
            if action(ui, "Connect ChatGPT", "message-circle", w, 48., true).clicked() {
                self.manage_account = true;
            }
            ui.label(
                RichText::new("Sending a message uses your ChatGPT plan or credits.")
                    .font(regular(16.5))
                    .color(MUTED),
            );
        } else if let Some(model) = &self.assistant.model {
            ui.label(RichText::new(format!("ChatGPT · {}", model.display_name)).color(MUTED));
        } else if action(ui, "Choose ChatGPT model", "message-circle", w, 48., true).clicked() {
            self.manage_account = true;
        }
    }

    fn composer(&mut self, ui: &mut Ui, compact: bool, logging: bool) {
        let bounds = ui.max_rect();
        let w = bounds.width();
        let header = if compact { 31. } else { 39. };
        let name_width = if w < 320. { 81. } else { 137. };
        text(
            ui,
            rect(bounds, 3., 0., name_width, header),
            Align::Min,
            if w < 320. { "Weekly" } else { "ChatGPT weekly" },
            bold(16.),
            MUTED,
        );
        if self
            .assistant
            .usage_strip(ui, rect(bounds, name_width, 0., w - name_width, header))
        {
            self.manage_account = true;
        }
        let height = if compact { 53. } else { 68. };
        let input = rect(bounds, 0., header + 1., w, height);
        let side = if compact { 44. } else { 58. };
        let blocked =
            self.preview.is_some() || self.assistant.reviewing() || self.assistant.flight.is_some();
        let field = rect(input, side, 0., w - side * 2. - 8., height);
        let a = &mut self.assistant;
        let hint = if compact {
            "Ask about this part…"
        } else {
            "Ask about this plate…"
        };
        let mut entry = zone(ui, "input", field);
        if a.reviewing() || a.flight.is_some() {
            entry.disable();
        }
        let editor = entry.add(
            egui::TextEdit::singleline(&mut a.input.prompt)
                .desired_width(field.width())
                .min_size(field.size())
                .vertical_align(Align::Center)
                .frame(false)
                .hint_text(hint)
                .font(regular(if compact { 17. } else { 19. }))
                .char_limit(8192),
        );
        if a.dialog.is_none() && !blocked && std::mem::take(&mut a.focus_prompt) {
            editor.request_focus();
            editor.scroll_to_me(None);
        }
        let submit = a.dialog.is_none()
            && editor.lost_focus()
            && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.painter().rect_stroke(
            input,
            12,
            Stroke::new(
                1.3,
                if editor.has_focus() {
                    TEAL
                } else {
                    Color32::from_rgb(188, 197, 208)
                },
            ),
            StrokeKind::Inside,
        );
        let attached = a.media.count();
        let clip = hit(
            ui,
            "attachments",
            rect(input, 1., 0., side - 1., height),
            "Attach photos or video frames",
        );
        paint_icon(
            ui,
            clip.rect.center(),
            "paperclip",
            if compact { 22. } else { 27. },
            if attached > 0 || clip.hovered() || clip.has_focus() {
                TEAL
            } else {
                MUTED
            },
        );
        if clip
            .on_hover_text("Attach photos or video frames to your message")
            .clicked()
            && !blocked
        {
            a.dialog = Some(Dialog::Attachments);
        }
        let size = if compact { 39. } else { 48. };
        let send = hit(
            ui,
            "send",
            rect(input, w - size - 10., (height - size) / 2., size, size),
            "Send message",
        );
        let fill = if blocked {
            MUTED
        } else if send.hovered() || send.has_focus() {
            Color32::from_rgb(0, 118, 102)
        } else {
            TEAL
        };
        ui.painter().rect_filled(send.rect, 9, fill);
        paint_icon(ui, send.rect.center(), "send", 25., PAPER);
        let blocked_reason = if a.flight.is_some() {
            "Finish or cancel the current request first"
        } else {
            "Apply or discard the proposed changes first"
        };
        let next = send
            .on_hover_text(if blocked {
                blocked_reason
            } else {
                "Send to ChatGPT (Enter)"
            })
            .clicked()
            || submit;
        let note = rect(
            bounds,
            0.,
            header + height + 3.,
            w,
            if compact { 23. } else { 26. },
        );
        send_note(ui, note, a.checkpoint.is_some(), attached, compact);

        let mut y = note.bottom() - bounds.top();
        if logging {
            logging_note(ui, rect(bounds, 0., y, w, LOG_ROW));
            y += LOG_ROW;
        }
        let row = bounds.height() - y;
        let left = (w - 164.).max(if compact { 119. } else { 165. });
        let label = if a.approval.is_some() {
            if compact {
                "Review"
            } else {
                "Review changes"
            }
        } else if self.preview.is_some() {
            "Preview"
        } else {
            "Expand"
        };
        let link = hit(ui, "expand", rect(bounds, 2., y, left - 6., row), label);
        let color = if a.flight.is_some() { MUTED } else { TEAL };
        paint_icon(
            ui,
            link.rect.left_center() + vec2(14., 0.),
            "square-arrow-out-up-right",
            19.,
            color,
        );
        let tip = rect(link.rect, 31., 0., link.rect.width() - 31., row);
        let font = bold(17.5);
        let length = ui.fonts(|f| f.layout_no_wrap(label.into(), font.clone(), color).size().x);
        text(ui, tip, Align::Min, label, font, color);
        let base = tip.left_center() + vec2(0., 11.);
        ui.painter().line_segment(
            [base, base + vec2(length.min(tip.width()), 0.)],
            Stroke::new(1., color),
        );
        if link
            .on_hover_text(if blocked {
                label
            } else {
                "Edit a longer message, add a measurement or compare revisions"
            })
            .clicked()
            && a.flight.is_none()
        {
            if a.approval.is_some() {
                a.dialog = Some(Dialog::Approval);
            } else if self.preview.is_some() {
                self.panel = Panel::Model;
            } else {
                a.dialog = Some(Dialog::Context);
                a.focus_prompt = true;
            }
        }
        let label = INTENTS
            .iter()
            .find(|(i, _, _)| *i == a.input.intent)
            .map_or("Model", |(_, label, _)| label);
        let menu = hit(
            ui,
            "intent",
            rect(bounds, left, y, w - left, row),
            "Request type",
        );
        text(
            ui,
            rect(menu.rect, 0., 0., menu.rect.width() - 24., row),
            Align::Max,
            label,
            regular(17.),
            MUTED,
        );
        paint_icon(
            ui,
            menu.rect.right_center() - vec2(11., 0.),
            "chevron-down",
            18.,
            MUTED,
        );
        if !blocked {
            popup(ui, &menu, 219., |ui| {
                for &(intent, label, icon) in INTENTS {
                    if a.checkpoint.is_some()
                        && !matches!(intent, Intent::History | Intent::Inspect)
                    {
                        continue;
                    }
                    if item(ui, icon, label, intent == a.input.intent) && intent != a.input.intent {
                        a.change_intent(intent);
                        if matches!(intent, Intent::Reference | Intent::Label) {
                            a.dialog = Some(Dialog::Attachments);
                        }
                    }
                }
            });
        }
        if next && blocked {
            a.send_trace().blocked(blocked_reason);
            self.status = blocked_reason.into();
            self.error = false;
        } else if next {
            self.submit_request();
        }
    }

    fn conversation_dialog(&mut self, ctx: &egui::Context, v: &View) {
        let Some(dialog) = self.assistant.dialog else {
            return;
        };
        if self.assistant.welcome || self.manage_account || self.model_state.dialog.is_some() {
            return;
        }
        let mut close = false;
        let size = ctx.screen_rect().size();
        let title = match dialog {
            Dialog::Attachments => "Photos and video",
            Dialog::Context => "Message details",
            Dialog::Approval => "Review changes",
            Dialog::Names => "Create branch and tag",
        };
        let wide = dialog == Dialog::Context;
        let id = egui::Id::new(("request", dialog));
        let response = egui::Modal::new(id)
            .area(egui::Modal::default_area(id).default_height(size.y - 30.))
            .frame(egui::Frame::window(&ctx.style()).inner_margin(22))
            .show(ctx, |ui| {
                if self.busy || self.picker.is_some() {
                    ui.disable();
                }
                ui.set_width((size.x - 66.).min(if wide { 900. } else { 674. }));
                ui.set_max_height(size.y - 82.);
                ui.horizontal(|ui| {
                    ui.label(strong(title, 28.));
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(crate::skin::icon("x", 26.)).frame(false))
                            .on_hover_text("Close")
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt(dialog)
                    .max_height((size.y - 172.).max(120.))
                    .show(ui, |ui| match dialog {
                        Dialog::Attachments => {
                            self.attachment_controls(ui);
                            let a = &mut self.assistant;
                            let measure =
                                a.input.intent == Intent::Reference && a.input.reference_mm <= 0.;
                            if a.flight.is_none()
                                && !a.media.phone_active()
                                && action(
                                    ui,
                                    if measure {
                                        "Add reference size"
                                    } else {
                                        "Done"
                                    },
                                    if measure { "ruler" } else { "check" },
                                    ui.available_width(),
                                    48.,
                                    true,
                                )
                                .clicked()
                            {
                                if measure {
                                    a.dialog = Some(Dialog::Context);
                                } else {
                                    a.focus_prompt = true;
                                    close = true;
                                }
                            }
                        }
                        Dialog::Context => {
                            self.assistant.progress(ui);
                            let send = self.assistant.compose(
                                ui,
                                v,
                                self.selected,
                                self.model_state.past.as_ref(),
                            );
                            ui.separator();
                            if action(ui, "Photos and video", "paperclip", 0., 46., false).clicked()
                            {
                                self.assistant.dialog = Some(Dialog::Attachments);
                            }
                            if send {
                                self.submit_request();
                            }
                        }
                        Dialog::Approval => self.approval_ui(ui),
                        Dialog::Names => self.reference_names(ui),
                    });
            });
        if !self.busy && self.picker.is_none() && (close || response.should_close()) {
            self.assistant.media.stop_phone();
            self.assistant.dialog = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_reply_is_rendered_once_even_when_the_question_repeats() {
        let mut a = Assistant::default();
        a.question.push_str("How wide?");
        a.turns.extend([
            ("How wide?".into(), "20 mm".into()),
            ("How wide?".into(), "22 mm".into()),
        ]);
        // A pending repeat keeps both completed replies visible.
        assert_eq!(a.prior_turns(false), a.turns);
        a.answer = "22 mm".into();
        assert_eq!(a.prior_turns(false), &a.turns[..1]);
        a.answer.clear();
        assert_eq!(a.prior_turns(true), &a.turns[..1]);
        a.local_trace = Some(Trace::default());
        assert_eq!(a.prior_turns(true), a.turns);
        a.clear_conversation();
        assert!(a.prior_turns(false).is_empty());
    }

    #[test]
    fn automatic_context_and_attached_stills_fit_the_pinned_composer() {
        let ctx = egui::Context::default();
        crate::skin::install(&ctx);
        for (width, historical, count, expected) in [
            (280., true, 8, "Sends chat and checkpoint · 8 stills"),
            (326., true, 1, "Sends chat and checkpoint details · 1 still"),
            (388., false, 0, "Sends chat and project details"),
        ] {
            let frame = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let bounds = rect(ui.max_rect(), 0., 0., width, 23.);
                    send_note(ui, bounds, historical, count, width < 326.);
                    logging_note(ui, rect(ui.max_rect(), 0., 23., width, LOG_ROW));
                });
            });
            for label in [expected, CHAT_LOG_NOTICE] {
                assert!(
                    frame.shapes.iter().any(|shape| matches!(&shape.shape,
                        egui::Shape::Text(t) if t.galley.text() == label && !t.galley.elided
                    )),
                    "Clipped {label} at {width} points"
                );
            }
        }
    }
}
