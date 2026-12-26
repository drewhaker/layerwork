//! On-device log controls. Opening this dialog never enables recording.
//! Keep the snapshot only for the lifetime of the dialog.
use super::{
    diagnostics::{Log, Record},
    App,
};
use crate::skin::{action, bold, regular, strong, ACTION, INK, LINE, MUTED};
use eframe::egui::{self, RichText, Ui};
use std::{
    collections::{HashMap, HashSet},
    time::Instant,
};

#[derive(Default, PartialEq, Eq, Clone, Copy, Hash)]
enum Filter {
    #[default]
    All,
    Problems,
    Chats,
}

#[derive(Default)]
pub(super) struct Viewer {
    rows: Vec<Record>,
    revision: Option<String>,
    filter: Filter,
    page: usize,
    confirming: bool,
    notice: &'static str,
    error: &'static str,
}

impl Viewer {
    fn refresh(&mut self, log: &Log) {
        self.page = 0;
        self.confirming = false;
        self.error = "";
        self.notice = "";
        log.refresh();
        self.revision = None;
        self.sync(log);
    }

    // Also watch the actual files while recording is off. Another window
    // can clear a stopped log without changing the opt-in marker.
    fn sync(&mut self, log: &Log) -> bool {
        let Ok(lines) = log.read() else {
            self.rows.clear();
            self.revision = None;
            self.notice = "";
            self.error = "Could not read the local logs. Check access and try Refresh.";
            return true;
        };
        let revision = layerwork_storage::digest(lines.as_bytes());
        if self.revision.as_ref() == Some(&revision) {
            return false;
        }
        self.revision = Some(revision);
        self.rows.clear();
        self.notice = "";
        self.error = "";
        for line in lines.lines() {
            match serde_json::from_str(line) {
                Ok(row) => self.rows.push(row),
                Err(_) => self.error = "An unreadable entry was skipped.",
            }
        }
        if self.rows.is_empty() {
            self.page = 0;
            self.confirming = false;
        }
        true
    }

    fn toggle(&mut self, log: &Log) {
        let enable = !log.is_enabled();
        if log.set_enabled(enable).is_err() {
            self.error = "The debug setting could not be saved. Check folder access and retry.";
            log.refresh();
            return;
        }
        if enable {
            log.start("Enable debug logs")
                .succeed("Recording new actions and chat text");
        }
        self.refresh(log);
        if !enable {
            self.notice = "Logging stopped. Existing entries are still available.";
        }
    }

    fn clear(&mut self, log: &Log) {
        self.confirming = false;
        self.notice = "";
        if log.clear().is_err() {
            self.error = "The logs could not be cleared. Check folder access and try again.";
            return;
        }
        self.refresh(log);
        self.notice = "Debug logs cleared.";
    }

    // Include each related step so a failed operation keeps the action that
    // triggered it, even across worker replies, approvals and restarts.
    fn selected(&self) -> Vec<&Record> {
        if self.filter == Filter::All {
            return self.rows.iter().collect();
        }
        let ids: HashSet<_> = self
            .rows
            .iter()
            .filter(|row| match self.filter {
                Filter::Chats => row.chat.is_some(),
                Filter::Problems => row.reason.is_some(),
                Filter::All => true,
            })
            .map(|row| (&row.session, &row.id))
            .collect();
        self.rows
            .iter()
            .filter(|row| ids.contains(&(&row.session, &row.id)))
            .collect()
    }

    fn copy(&mut self, ui: &Ui, log: &Log, text: String, notice: &'static str) {
        // Refuse a stale copy, including the short interval between a clear in
        // another instance and the next refresh of this window.
        if self.sync(log) {
            if self.error.is_empty() {
                self.notice = "The logs changed. Review the updated entries before copying.";
            }
            ui.ctx().request_repaint();
            return;
        }
        if text.is_empty() {
            self.notice = "No matching events to copy.";
            return;
        }
        ui.ctx().copy_text(text);
        self.notice = notice;
    }

    fn contents(&mut self, ui: &mut Ui, log: &Log) {
        let on = log.is_enabled();
        ui.horizontal_wrapped(|ui| {
            ui.label(strong("Debug logs", 28.));
            ui.colored_label(
                if on { ACTION } else { MUTED },
                strong(if on { "On" } else { "Off" }, 18.),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if action(
                    ui,
                    if on { "Stop logging" } else { "Start logging" },
                    "",
                    0.,
                    42.,
                    true,
                )
                .clicked()
                {
                    self.toggle(log);
                }
            });
        });
        ui.add_space(6.);
        ui.label("Records actions, results, errors and both sides of new chats in plain text on this computer. Chat may contain private details.");
        ui.weak("Up to 2 MiB across two files. Logs stay local and are never added to ChatGPT requests.");
        if log.missed_events() {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "Some events may be missing. Check that the log folder is writable and has space.",
            );
        }
        if !self.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, self.error);
        }
        ui.add_space(10.);
        ui.horizontal_wrapped(|ui| {
            for (filter, label) in [
                (Filter::All, "All activity"),
                (Filter::Problems, "Problems"),
                (Filter::Chats, "Chats"),
            ] {
                if ui
                    .selectable_value(&mut self.filter, filter, label)
                    .changed()
                {
                    self.page = 0;
                    self.notice = "";
                }
            }
            if ui.button("Refresh").clicked() {
                self.refresh(log);
            }
        });
        ui.add_space(4.);
        self.timeline(ui, log);
        ui.add_space(6.);
        if self.confirming {
            ui.label("Delete both debug files, including saved chat text? This cannot be undone.");
            ui.horizontal_wrapped(|ui| {
                if ui.button("Keep logs").clicked() {
                    self.confirming = false;
                }
                if ui
                    .button(RichText::new("Delete logs").color(ui.visuals().error_fg_color))
                    .clicked()
                {
                    self.clear(log);
                }
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                let selected = self.selected();
                let can_copy = !selected.is_empty();
                let has_chat = selected.iter().any(|r| r.chat.is_some());
                let without_chat = ui
                    .add_enabled(can_copy, egui::Button::new("Copy without chat"))
                    .clicked();
                let with_chat = ui
                    .add_enabled(has_chat, egui::Button::new("Copy with chat"))
                    .clicked();
                if without_chat || with_chat {
                    let notice = if with_chat {
                        "Copied matching events and chat text. Check for private details before sharing."
                    } else {
                        "Copied matching events without chat text."
                    };
                    self.copy(ui, log, clipboard_text(&selected, with_chat), notice);
                }
                if ui
                    .add_enabled(
                        !self.rows.is_empty() || !self.error.is_empty() || log.has_logs(),
                        egui::Button::new("Clear logs"),
                    )
                    .clicked()
                {
                    self.confirming = true;
                    self.notice = "";
                }
            });
        }
        if !self.notice.is_empty() {
            ui.colored_label(ACTION, self.notice);
        }
        if let Some(folder) = log.folder() {
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                if ui.small_button("Copy log location").clicked() {
                    ui.ctx().copy_text(folder.to_string_lossy().into_owned());
                    self.notice = "Copied the local folder location.";
                }
                ui.weak("debug.log  ·  debug.1.log");
            });
        }
    }

    fn timeline(&mut self, ui: &mut Ui, log: &Log) {
        let rows = self.selected();
        // Paginate whole exchanges so a message, reply and decision stay
        // together even when other actions are logged in the meantime.
        let chats = (self.filter == Filter::Chats).then(|| group_exchanges(&rows));
        let (count, per_page) = match &chats {
            Some(exchanges) => (exchanges.len(), 8),
            None => (rows.len(), 40),
        };
        let pages = count.div_ceil(per_page).max(1);
        let mut page = self.page.min(pages - 1);
        let mut copy = None;
        if pages > 1 {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(page + 1 < pages, egui::Button::new("Older"))
                    .clicked()
                {
                    page += 1;
                }
                ui.label(format!("Page {} of {pages}", pages - page));
                if ui
                    .add_enabled(page > 0, egui::Button::new("Newer"))
                    .clicked()
                {
                    page -= 1;
                }
            });
        }
        let end = count.saturating_sub(page * per_page);
        let range = end.saturating_sub(per_page)..end;
        let height = (ui.ctx().screen_rect().height() * 0.36).clamp(160., 380.);
        egui::Frame::new()
            .stroke((1., LINE))
            .corner_radius(10)
            .inner_margin(12)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("debug events", self.filter, page))
                    .auto_shrink([false, false])
                    .max_height(height)
                    .stick_to_bottom(chats.is_none())
                    .show(ui, |ui| {
                        if rows.is_empty() {
                            ui.vertical_centered(|ui| {
                                ui.add_space((height * 0.5 - 50.).max(4.));
                                ui.label(strong(
                                    match self.filter {
                                        Filter::All => "No entries yet",
                                        Filter::Problems => "No problems recorded",
                                        Filter::Chats => "No chats recorded",
                                    },
                                    20.,
                                ));
                                ui.weak(if log.is_enabled() {
                                    "Repeat the action, then choose Refresh."
                                } else {
                                    "Start logging, repeat the action, then check here."
                                });
                            });
                        }
                        if let Some(chats) = chats {
                            // Show the latest prompt and its mode first, even
                            // when the reply is taller than the viewport.
                            for exchange in chats[range].iter().rev() {
                                let first = exchange[0];
                                let button = ui.push_id((&first.session, &first.id), |ui| {
                                    show_exchange(ui, exchange)
                                });
                                if button.inner {
                                    copy = Some(clipboard_text(exchange, true));
                                }
                                ui.separator();
                            }
                        } else {
                            for row in &rows[range] {
                                show_record(ui, row);
                                ui.add_space(9.);
                            }
                        }
                    });
            });
        self.page = page;
        if let Some(text) = copy {
            self.copy(
                ui,
                log,
                text,
                "Copied one exchange with chat text and related steps. Review before sharing.",
            );
        }
    }
}

fn group_exchanges<'a>(rows: &[&'a Record]) -> Vec<Vec<&'a Record>> {
    let mut indexes = HashMap::new();
    let mut groups = Vec::new();
    for &row in rows {
        let index = indexes.entry((&row.session, &row.id)).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[*index].push(row);
    }
    groups
}

fn show_exchange(ui: &mut Ui, rows: &[&Record]) -> bool {
    let first = rows[0];
    let mode = first
        .action
        .strip_prefix("Prepare ChatGPT message · ")
        .unwrap_or(&first.action);
    let id = first.id.get(..8).unwrap_or("—");
    let mut copied = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(strong(mode, 17.));
        ui.weak(format!("{}  ·  #{id}", first.time));
        if ui
            .small_button("Copy this chat")
            .on_hover_text("Copy this exchange, including messages and related steps.")
            .clicked()
        {
            copied = true;
        }
    });
    for message in rows.iter().filter_map(|r| r.chat.as_ref()) {
        let name = if message.role == "user" {
            "You"
        } else {
            "Assistant"
        };
        ui.horizontal_top(|ui| {
            ui.add_sized(
                [88., 20.],
                egui::Label::new(RichText::new(name).font(bold(16.)).color(ACTION)),
            );
            ui.add(egui::Label::new(&message.text).wrap().selectable(true));
        });
    }
    if let Some(last) = rows.last() {
        if let Some(reason) = &last.reason {
            ui.colored_label(ui.visuals().error_fg_color, reason);
        } else if last.status == "succeeded" {
            match last.detail.as_deref() {
                Some(detail) if detail != "Completed" => {
                    ui.label(format!("{}  ·  {detail}", last.action))
                }
                _ => ui.label(format!("{} succeeded", last.action)),
            };
        } else {
            ui.weak("No final result recorded yet.");
        }
    }
    egui::CollapsingHeader::new("Steps")
        .id_salt(("chat steps", &first.session, &first.id))
        .show(ui, |ui| {
            for step in rows.iter().filter(|r| r.chat.is_none()) {
                show_record(ui, step);
                ui.add_space(6.);
            }
        });
    copied
}

fn show_record(ui: &mut Ui, row: &Record) {
    let id = row.id.get(..8).unwrap_or("—");
    let heading = row
        .chat
        .as_ref()
        .map_or(row.action.as_str(), |m| match m.role.as_str() {
            "user" => "You",
            _ => "Assistant",
        });
    let color = match row.status.as_str() {
        "failed" | "blocked" => ui.visuals().error_fg_color,
        "succeeded" => crate::skin::GREEN,
        "message" => INK,
        _ => MUTED,
    };
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(heading).font(bold(17.)).color(INK));
        if row.chat.is_none() {
            ui.colored_label(color, &row.status);
        }
        let stamp = RichText::new(format!("{}  ·  #{id}  ·  {} ms", row.time, row.elapsed_ms))
            .font(regular(14.))
            .color(MUTED);
        let label = egui::Label::new(stamp);
        if ui.max_rect().width() > 340. {
            ui.add(label.extend());
        } else {
            ui.add(label.wrap());
        }
    });
    if let Some(chat) = &row.chat {
        ui.add(egui::Label::new(&chat.text).wrap().selectable(true));
    } else if let Some(reason) = &row.reason {
        ui.colored_label(color, reason);
    } else if let Some(detail) = row.detail.as_deref().filter(|s| *s != "Completed") {
        ui.label(detail);
    }
}

// Preserve JSON escaping and event IDs for issue reports. Omitting message
// records removes chat text entirely, including multiline replies.
fn clipboard_text(rows: &[&Record], with_chat: bool) -> String {
    let mut text = String::new();
    for row in rows.iter().filter(|r| with_chat || r.chat.is_none()) {
        if let Ok(line) = serde_json::to_string(row) {
            text.push_str(&line);
            text.push('\n');
        }
    }
    text
}

impl App {
    pub(super) fn show_debug_logs(&mut self) {
        let mut viewer = Viewer::default();
        viewer.refresh(&self.log);
        self.logs = Some(viewer);
    }

    pub(super) fn log_dialog(&mut self, ctx: &egui::Context) {
        let Some(viewer) = &mut self.logs else { return };
        let mut close = false;
        let response = egui::Modal::new(egui::Id::new("debug dialog"))
            .frame(egui::Frame::window(&ctx.style()).inner_margin(20))
            .show(ctx, |ui| {
                let screen = ctx.screen_rect();
                ui.set_width((screen.width() - 68.).clamp(230., 820.));
                egui::ScrollArea::vertical()
                    .id_salt("debug controls")
                    .max_height((screen.height() - 140.).max(150.))
                    .show(ui, |ui| viewer.contents(ui, &self.log));
                ui.add_space(8.);
                close = action(ui, "Done", "check", ui.available_width(), 42., true).clicked();
            });
        if close || response.should_close() {
            self.logs = None;
        }
    }

    pub(super) fn refresh_log_status(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::WindowFocused(true)))
        });
        if self.logs.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_secs(2));
        }
        if focused || self.log_check.elapsed().as_secs() >= 2 {
            self.log_check = Instant::now();
            self.log.refresh();
            if let Some(viewer) = &mut self.logs {
                viewer.sync(&self.log);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Result;

    #[test]
    fn stopped_logs_cleared_in_another_window_cannot_be_copied() -> Result<()> {
        let home = tempfile::tempdir()?;
        let first = Log::new(home.path().join("logs"));
        first.set_enabled(true)?;
        first.start("Submit").user_message("Old chat");
        first.set_enabled(false)?;
        let mut viewer = Viewer::default();
        viewer.refresh(&first);
        viewer.filter = Filter::Chats;
        viewer.confirming = true;
        assert!(!viewer.sync(&first));
        assert!(viewer.confirming);
        let text = clipboard_text(&viewer.selected(), true);
        assert!(text.contains("Old chat"));
        Log::new(home.path().join("logs")).clear()?;
        let ctx = egui::Context::default();
        let result = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                viewer.copy(ui, &first, text.clone(), "Copied");
            });
        });
        assert!(!result
            .platform_output
            .commands
            .iter()
            .any(|cmd| matches!(cmd, egui::OutputCommand::CopyText(_))));
        assert!(viewer.rows.is_empty());
        assert!(!viewer.confirming);
        assert!(viewer.filter == Filter::Chats);
        Ok(())
    }

    #[test]
    fn one_exchange_preserves_late_results_and_excludes_other_conversations() -> Result<()> {
        let home = tempfile::tempdir()?;
        let log = Log::new(home.path().join("logs"));
        log.set_enabled(true)?;
        let a = log.start("First action");
        a.user_message("First question");
        let b = log.start("Other action");
        b.user_message("Other question");
        for _ in 0..42 {
            b.progress("Other step");
        }
        b.assistant_message("Other answer");
        b.succeed("Other outcome");
        a.assistant_message("First answer");
        a.step("Apply preview").blocked("Model changed");
        let mut viewer = Viewer {
            filter: Filter::Chats,
            ..Default::default()
        };
        viewer.refresh(&log);
        let groups = group_exchanges(&viewer.selected());
        assert_eq!(groups.len(), 2);
        let text = clipboard_text(&groups[0], true);
        assert!(text.contains("First question") && text.contains("First answer"));
        assert!(text.contains("Model changed"));
        assert!(!text.contains("Other"));
        assert_eq!(groups[1].len(), 46);
        Ok(())
    }

    #[test]
    fn filtering_keeps_related_actions_and_copy_can_omit_both_sides() -> Result<()> {
        let home = tempfile::tempdir()?;
        let log = Log::new(home.path().join("logs"));
        log.set_enabled(true)?;
        log.start("Save preferences").succeed("Saved");
        let request = log.start("Send message");
        request.user_message("Private question\nSecond line");
        request.assistant_message("Private reply");
        request.succeed("Sent");
        let apply = request.step("Apply preview");
        apply.blocked("Project changed");
        log.start("Import")
            .failed(&anyhow::anyhow!("malformed file"));

        let mut viewer = Viewer::default();
        viewer.refresh(&log);
        assert_eq!(viewer.selected().len(), 10);
        viewer.filter = Filter::Problems;
        assert_eq!(viewer.selected().len(), 8);
        let share = clipboard_text(&viewer.selected(), false);
        assert!(!share.contains("Private"));
        assert!(!share.contains("Second line"));
        assert!(!share.contains("Save preferences"));
        assert!(share.contains("Project changed"));
        assert!(share.contains("Import"));
        assert_eq!(share.lines().count(), 6);
        viewer.filter = Filter::Chats;
        let share = clipboard_text(&viewer.selected(), true);
        assert_eq!(share.lines().count(), 6);
        assert!(share.contains("Private question"));
        assert!(share.contains("Private reply"));
        assert!(share.contains("Apply preview"));
        assert!(!share.contains("Import"));
        viewer.clear(&log);
        assert!(viewer.selected().is_empty());
        assert!(log.read()?.is_empty());
        Ok(())
    }
}
