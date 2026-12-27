//! Keep the model on screen while composing. Enter and the arrow send the
//! message directly. Applying any proposed edits remains a separate action.
use super::*;
use crate::{
    desktop::widgets::{hit, preview_action, rect, text, zone},
    skin::{action, bold, paint_icon, regular, strong, MUTED, PAPER},
};
use egui::{vec2, Align, Rect, Sense, Stroke, StrokeKind, Ui};
mod photos;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Dialog {
    Attachments,
    Approval,
    Names,
}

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
        "Your selected provider gets this chat, all saved plates at the selected checkpoint, material assignments, settings, available filaments, history, test notes and only the photos selected for sharing."
    } else {
        "Your selected provider gets this chat, all project plates, material assignments, settings, available filaments, history, test notes and only the photos selected for sharing."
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
            .circle_filled(center, diameter * 0.57, crate::skin::INSET);
        paint_icon(ui, center, "user-round", diameter * 0.73, INK);
    } else {
        ui.painter().image(
            logo.id(),
            Rect::from_center_size(center, vec2(diameter, diameter)),
            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            Color32::WHITE,
        );
    }
    ui.painter().rect_filled(
        card,
        13,
        if user {
            crate::skin::SELECTED
        } else {
            crate::skin::INSET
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
        if self.provider().endpoint() {
            return self.endpoint_identity();
        }
        if self.provider() != Provider::ChatGPT {
            return Some(self.provider().name());
        }
        self.current.as_ref().map(|a| a.id.as_str())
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
                    crate::skin::GREEN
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
        let footer = if compact { 116. } else { 143. } + if logging { LOG_ROW } else { 0. };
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
            "Assistant provider and model",
        );
        paint_icon(
            ui,
            account.rect.center(),
            "circle-user-round",
            24.,
            if account.hovered() || account.has_focus() {
                ACTION
            } else if self.assistant.connected() {
                crate::skin::GREEN
            } else {
                MUTED
            },
        );
        if account
            .on_hover_text("Assistant provider, account, model and usage")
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
                self.research_ui(ui);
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
        self.conversation_dialog(ui.ctx());
        self.reuse_window(ui.ctx(), v);
    }

    fn thread_ui(&mut self, ui: &mut Ui, v: &View) {
        ui.label(format!("{} · {}", v.name, v.branch));
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.direct_edit, false, "Review changes");
            ui.add_enabled_ui(
                policy::Policy::direct_allowed(Intent::Design).unwrap_or(false),
                |ui| {
                    ui.selectable_value(&mut self.direct_edit, true, "Direct edit")
                        .on_disabled_hover_text("Choose Execute for Model edits in Advanced AI.");
                },
            );
        });
        self.concept_ui(ui, v);
        let a = &mut self.assistant;
        let assisted = self.preview.as_ref().is_some_and(|p| p.assisted);
        for (i, (question, answer)) in a.prior_turns(assisted).iter().enumerate() {
            ui.push_id(("turn", i), |ui| {
                bubble(ui, &self.logo, true, question);
                ui.add_space(10.);
                bubble(ui, &self.logo, false, answer);
            });
            ui.add_space(5.);
        }
        if !a.input.compare.is_empty() {
            ui.horizontal_wrapped(|ui| {
                let rev = a.input.compare.get(..8).unwrap_or(&a.input.compare);
                ui.label(format!("Compare · {rev}"))
                    .on_hover_text("Include this checkpoint with your next message only");
                if ui.button("Remove comparison").clicked() {
                    a.input.compare.clear();
                }
            });
        }
        let a = &self.assistant;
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
                self.assistant.answer.clear();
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
            if p.is_profile() {
                bubble(ui, &self.logo, false, &p.description);
                self.filament_approval(ui);
                return;
            }
            if let Some(plan) = p.history_plan() {
                if super::history::plan(ui, &self.logo, plan, p.saves_checkpoint()) {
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
            if !a.question.is_empty()
                && help::topic(&a.question).is_some()
                && self.guide_buttons(ui)
            {
                return;
            }
        }
        let a = &self.assistant;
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
        if self.concept.is_none() {
            self.suggestions(ui, v);
        }
    }

    fn suggestions(&mut self, ui: &mut Ui, v: &View) {
        let part = v.design.scene.parts.get(self.selected);
        let pin = part.filter(|p| matches!(p.shape, Shape::Pin(_)));
        let intro = if pin.is_some() {
            "Describe a change to the pin or try a few sizes side by side."
        } else if part.is_some() {
            "What would you like to change? You can also ask about a different plate."
        } else {
            "What would you like to make? Describe it or attach a photo."
        };
        bubble(ui, &self.logo, false, intro);
        ui.add_space(8.);
        let w = ui.available_width();
        if matches!(self.assistant.input.intent, Intent::Auto | Intent::Design) {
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
                    .on_hover_text("Draft a question about the colors on your shelf")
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
        if self.assistant.provider() != Provider::ChatGPT {
            if action(
                ui,
                self.assistant.provider().name(),
                "message-circle",
                w,
                48.,
                false,
            )
            .clicked()
            {
                self.manage_account = true;
            }
            ui.label(self.assistant.billing());
        } else if self.assistant.checking_accounts() {
            ui.weak("Checking saved accounts…");
        } else if !self.assistant.connected() {
            if action(ui, "Choose provider", "message-circle", w, 48., true).clicked() {
                self.manage_account = true;
            }
            ui.label(
                RichText::new("Choose a provider and check the account and billing.")
                    .font(regular(16.5))
                    .color(MUTED),
            );
        } else if let Some(model) = &self.assistant.model {
            ui.label(
                RichText::new(format!(
                    "{} · {}",
                    self.assistant.billing(),
                    model.display_name
                ))
                .color(MUTED),
            );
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
            if self.assistant.provider() != Provider::ChatGPT {
                "Model"
            } else if w < 320. {
                "Weekly"
            } else {
                "ChatGPT weekly"
            },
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
        let editor = egui::ScrollArea::vertical()
            .max_height(field.height())
            .auto_shrink([false, false])
            .show(&mut entry, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut a.input.prompt)
                        .desired_width(field.width())
                        .desired_rows(1)
                        .min_size(field.size())
                        .vertical_align(Align::Center)
                        .return_key(egui::KeyboardShortcut::new(
                            egui::Modifiers::SHIFT,
                            egui::Key::Enter,
                        ))
                        .frame(false)
                        .hint_text(hint)
                        .font(regular(if compact { 17. } else { 19. }))
                        .char_limit(8192),
                )
            })
            .inner
            .on_hover_text("Enter to send · Shift+Enter for a new line");
        if a.dialog.is_none() && !blocked && std::mem::take(&mut a.focus_prompt) {
            editor.request_focus();
            editor.scroll_to_me(None);
        }
        // egui's consume_key(NONE, Enter) also matches Shift+Enter. Only
        // submit an unmodified, non-repeating key press in this editor.
        let submit = a.dialog.is_none()
            && editor.has_focus()
            && ui.input_mut(|i| {
                let mut submit = false;
                i.events.retain(|e| {
                    let plain_enter = matches!(e, egui::Event::Key {
                        key:egui::Key::Enter, pressed:true, repeat:false, modifiers, ..
                    } if modifiers.is_none());
                    submit |= plain_enter;
                    !plain_enter
                });
                submit
            });
        ui.painter().rect_stroke(
            input,
            12,
            Stroke::new(
                1.3,
                if editor.has_focus() {
                    ACTION
                } else {
                    crate::skin::BORDER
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
                ACTION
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
            crate::skin::ACTION_HOVER
        } else {
            ACTION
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
                blocked_reason.to_owned()
            } else {
                format!("{} · {}", a.provider().send_label(), a.billing())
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
        send_note(
            ui,
            note,
            a.checkpoint.is_some(),
            a.media.shared_count(),
            compact,
        );

        if logging {
            logging_note(
                ui,
                rect(bounds, 0., note.bottom() - bounds.top(), w, LOG_ROW),
            );
        }
        if next && blocked {
            a.send_trace().blocked(blocked_reason);
            self.status = blocked_reason.into();
            self.error = false;
        } else if next {
            self.submit_request();
        }
    }

    fn conversation_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.assistant.dialog else {
            return;
        };
        if self.assistant.welcome || self.manage_account || self.model_state.dialog.is_some() {
            return;
        }
        let mut close = false;
        let size = ctx.screen_rect().size();
        let (title, contents): (&str, fn(&mut Self, &mut Ui)) = match dialog {
            Dialog::Attachments => return self.photo_dialog(ctx),
            Dialog::Approval => ("Review changes", Self::approval_ui),
            Dialog::Names => ("Create branch and tag", Self::reference_names),
        };
        let id = egui::Id::new(("request", dialog));
        let response = egui::Modal::new(id)
            .area(egui::Modal::default_area(id).default_height(size.y - 30.))
            .frame(egui::Frame::window(&ctx.style()).inner_margin(22))
            .show(ctx, |ui| {
                if self.busy || self.picker.is_some() {
                    ui.disable();
                }
                ui.set_width((size.x - 66.).min(674.));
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
                    .show(ui, |ui| contents(self, ui));
            });
        if !self.busy && self.picker.is_none() && (close || response.should_close()) {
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
