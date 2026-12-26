//! A usage lookup must never block composing a request or selecting an account.
//! The local Codex account is an optional, read-only source for this session.
use super::*;
use std::time::Duration;

struct Check {
    trace: Trace,
    receiver: mpsc::Receiver<Result<chat::WeeklyUsage>>,
    cancel: Arc<AtomicBool>,
}
impl Drop for Check {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        self.trace.cancel("Weekly usage check interrupted");
    }
}

#[derive(Default)]
pub(super) struct Meter {
    report: Option<chat::WeeklyUsage>,
    check: Option<Check>,
    refresh: bool,
    error: Option<String>,
}
impl Meter {
    fn start(&mut self, ctx: &egui::Context, active: Option<&Account>, log: &diagnostics::Log) {
        let (tx, receiver) = mpsc::sync_channel(1);
        let cancel = Arc::new(AtomicBool::new(false));
        self.check = Some(Check {
            trace: log.start("Check weekly ChatGPT usage via Codex"),
            receiver,
            cancel: cancel.clone(),
        });
        self.refresh = true;
        self.error = None;
        let ctx = ctx.clone();
        let active = active.cloned();
        thread::spawn(move || {
            let _ = tx.send(chat::weekly_usage(active.as_ref(), &cancel));
            ctx.request_repaint();
        });
    }
    pub(super) fn response(&mut self, usage: chat::WeeklyUsage) {
        self.check = None;
        self.report = Some(usage);
        self.error = None;
    }
    fn poll(&mut self, now: u64) {
        if let Some(check) = &mut self.check {
            let result = match check.receiver.try_recv() {
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err(anyhow!("Usage check stopped. Try again.")))
                }
                Ok(r) => Some(r),
            };
            if let Some(result) = result {
                let trace = std::mem::take(&mut check.trace);
                self.check = None;
                match result {
                    Ok(r) => {
                        trace.succeed("Weekly usage updated");
                        self.response(r);
                    }
                    Err(e) => {
                        trace.failed(&e);
                        self.report = None;
                        self.error = Some(e.to_string());
                        self.refresh = false;
                    }
                }
            }
        }
        if self.report.as_ref().is_some_and(|r| !r.current(now)) {
            self.report = None;
        }
    }
    fn update(&mut self, ui: &egui::Ui, active: Option<&Account>, log: &diagnostics::Log) -> u64 {
        let now = chat::unix_now();
        self.poll(now);
        if self.refresh
            && self.check.is_none()
            && self
                .report
                .as_ref()
                .is_none_or(|r| now.saturating_sub(r.checked_at) >= 300)
        {
            self.start(ui.ctx(), active, log);
        }
        if let Some(report) = &self.report {
            let next = report
                .resets_at
                .map_or(30, |end| end.saturating_sub(now).clamp(1, 30));
            ui.ctx().request_repaint_after(Duration::from_secs(next));
        }
        now
    }

    /// Settings and the conversation footer share one account-scoped reading.
    /// Fetching from the local CLI is opt-in and never sends a chat request.
    pub(super) fn strip(
        &mut self,
        ui: &egui::Ui,
        bounds: egui::Rect,
        active: Option<&Account>,
        log: &diagnostics::Log,
    ) -> bool {
        use crate::{
            desktop::widgets::{hit, rect, text},
            skin::{paint_icon, regular, MUTED},
        };
        use egui::{vec2, Align};
        let now = self.update(ui, active, log);
        let wide = bounds.width() > 650.;
        let h = bounds.height();
        if let Some(report) = &self.report {
            let used = report.used_percent;
            let (used_label, left_label) = percentages(used);
            let r = hit(
                ui,
                "weekly-lookup",
                bounds,
                &format!("Weekly ChatGPT usage, {used_label} used, {left_label} left"),
            );
            let reset_width = if wide && report.resets_at.is_some() {
                234.
            } else {
                0.
            };
            let label_width = if wide { 134. } else { 110. };
            let label_x = bounds.width() - reset_width - label_width;
            let w = (label_x - if wide { 20. } else { 10. }).max(0.);
            let height = if wide { 17. } else { 9. };
            let bar = rect(bounds, 0., (h - height) / 2., w, height);
            ui.painter().rect_filled(bar, 10., crate::skin::SUCCESS_BG);
            let color = if used >= 90. {
                Color32::from_rgb(172, 77, 17)
            } else {
                crate::skin::GREEN
            };
            if used > 0. {
                let fill = rect(bar, 0., 0., w * used as f32 / 100., height);
                ui.painter().rect_filled(fill, 10., color);
            }
            text(
                ui,
                rect(bounds, label_x, 0., label_width, h),
                Align::Min,
                &format!("{used_label} used"),
                regular(if wide { 21. } else { 17. }),
                INK,
            );
            if let Some(end) = report.resets_at {
                let remaining = end.saturating_sub(now);
                ui.ctx()
                    .request_repaint_after(Duration::from_secs(remaining.min(30)));
                if wide {
                    let reset_x = bounds.width() - reset_width;
                    let x = bounds.left() + reset_x + 11.;
                    ui.painter().vline(
                        x,
                        bar.top() - 3. ..=bar.bottom() + 3.,
                        egui::Stroke::new(1., MUTED),
                    );
                    text(
                        ui,
                        rect(bounds, reset_x + 38., 0., 190., h),
                        Align::Min,
                        &format!("Resets in {}", countdown(remaining)),
                        regular(20.),
                        MUTED,
                    );
                }
            }
            let source = if report.account_hint.is_empty() {
                "ChatGPT response".to_owned()
            } else {
                format!("Local Codex · {}", report.account_hint)
            };
            let reset = report
                .resets_at
                .map(|time| format!(" · Resets in {}", countdown(time.saturating_sub(now))))
                .unwrap_or_default();
            return r.on_hover_text(format!("{source} · Weekly Codex allowance{reset}\nClick for refresh and account options")).clicked();
        }
        let (icon, label) = if self.check.is_some() {
            ("clock", "Checking Codex…")
        } else if self.error.is_some() {
            ("circle-alert", "Unavailable · Details")
        } else {
            ("refresh-cw", "Check via Codex")
        };
        let r = hit(
            ui,
            "weekly-lookup",
            bounds,
            &format!("Weekly ChatGPT usage, {label}"),
        );
        let color = if self.error.is_some() {
            ui.visuals().error_fg_color
        } else {
            ACTION
        };
        paint_icon(
            ui,
            bounds.left_center() + vec2(12., 0.),
            icon,
            if wide { 22. } else { 18. },
            color,
        );
        text(
            ui,
            rect(bounds, 30., 0., bounds.width() - 30., h),
            Align::Min,
            label,
            regular(if wide { 21. } else { 16. }),
            color,
        );
        let tip=self.error.as_deref().unwrap_or("Check your ChatGPT plan’s weekly Codex allowance with the local Codex CLI. Refreshes every five minutes while this page is open.");
        if r.on_hover_text(tip).clicked() && self.check.is_none() {
            if self.error.is_some() {
                return true;
            }
            self.start(ui.ctx(), active, log);
        }
        false
    }

    pub(super) fn ui(
        &mut self,
        ui: &mut egui::Ui,
        active: Option<&Account>,
        log: &diagnostics::Log,
    ) {
        let now = self.update(ui, active, log);
        ui.horizontal_wrapped(|ui| {
            ui.heading("Weekly ChatGPT usage");
            if self.check.is_some() {
                ui.spinner();
                ui.label("Checking Codex…");
            } else {
                let button = if self.refresh { "Refresh" } else { "Check via Codex" };
                if ui.button(button).on_hover_text(
                    "Read your weekly allowance using the signed-in Codex CLI. Refresh every five minutes while this pane is open. No prompt is sent."
                ).clicked() {
                    self.start(ui.ctx(), active, log);
                }
            }
            if self.refresh && ui.button("Stop").on_hover_text("Stop checking Codex and clear this reading").clicked() {
                *self = Self::default();
                log.start("Stop checking weekly usage").succeed("Reading cleared");
            }
            if active.is_none_or(|a| !a.plan_enabled || !a.signed_in) {
                usage(ui);
            }
        });
        if let Some(r) = &self.report {
            let (used, left) = percentages(r.used_percent);
            let color = if r.used_percent >= 90. {
                Color32::from_rgb(165, 75, 17)
            } else {
                crate::skin::GREEN
            };
            ui.scope(|ui| {
                // Keep the text and bar together without giving non-interactive
                // labels the height of a touch target.
                ui.spacing_mut().interact_size.y = 20.;
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        color,
                        RichText::new(format!("{used} used · {left} left"))
                            .size(18.)
                            .strong(),
                    );
                    if let Some(end) = r.resets_at {
                        ui.label(format!("Resets in {}", countdown(end - now)));
                    }
                });
                ui.add(
                    egui::ProgressBar::new((r.used_percent / 100.) as f32)
                        .desired_width(ui.available_width().min(580.))
                        .desired_height(8.)
                        .fill(color),
                );
            });
            let until = r.resets_at.map_or(30, |end| (end - now).min(30));
            ui.ctx().request_repaint_after(Duration::from_secs(until));
        }
        if let Some(r) = &self.report {
            let source = if r.account_hint.is_empty() {
                "ChatGPT response".into()
            } else {
                format!("Local Codex · {}", r.account_hint)
            };
            let elapsed = now.saturating_sub(r.checked_at) / 60;
            let age = if elapsed == 0 {
                "just now".into()
            } else {
                format!("{elapsed} min ago")
            };
            ui.label(format!(
                "{source}  ·  Codex weekly allowance  ·  Updated {age}"
            ));
        } else if let Some(error) = &self.error {
            ui.colored_label(
                Color32::DARK_RED,
                format!("Weekly usage unavailable. {error}"),
            );
        } else if self.check.is_none() {
            ui.label("Sign in to the Codex CLI with ChatGPT to check your weekly Codex allowance.");
            ui.label(
                "Checks refresh every five minutes while this pane is open. No prompt is sent.",
            );
        }
    }
}
fn percentages(used: f64) -> (String, String) {
    // Only an exact endpoint should imply an untouched or exhausted allowance.
    if used > 0. && used < 0.1 {
        return ("<0.1%".into(), ">99.9%".into());
    }
    if used > 99.9 && used < 100. {
        return (">99.9%".into(), "<0.1%".into());
    }
    let tenths = (used * 10.).round() as u32;
    let percent = |n: u32| format!("{}%", n as f64 / 10.);
    (percent(tenths), percent(1000 - tenths))
}
fn countdown(seconds: u64) -> String {
    let minutes = seconds.div_ceil(60);
    if minutes >= 1440 {
        format!("{}d {}h", minutes / 1440, minutes % 1440 / 60)
    } else if minutes >= 60 {
        format!("{}h {}m", minutes / 60, minutes % 60)
    } else {
        format!("{minutes}m")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn value() -> chat::WeeklyUsage {
        chat::WeeklyUsage {
            used_percent: 32.5,
            checked_at: 100,
            resets_at: Some(220),
            account_hint: String::new(),
        }
    }
    #[test]
    fn a_reset_or_a_failed_check_clears_old_readings() {
        let mut m = Meter::default();
        m.response(value());
        m.poll(219);
        assert_eq!(
            percentages(m.report.as_ref().unwrap().used_percent),
            ("32.5%".into(), "67.5%".into())
        );
        m.poll(220);
        assert!(m.report.is_none());
        m.response(value());
        let (tx, receiver) = mpsc::sync_channel(1);
        m.check = Some(Check {
            trace: Trace::default(),
            receiver,
            cancel: Default::default(),
        });
        m.refresh = true;
        tx.send(Err(anyhow!("wrong account"))).unwrap();
        m.poll(210);
        assert!(!m.refresh);
        assert!(m.report.is_none() && m.check.is_none() && m.error.is_some());
        assert_eq!(countdown(1), "1m");
        assert_eq!(countdown(90000), "1d 1h");
    }
    #[test]
    fn rounding_preserves_the_last_fraction_of_the_allowance() {
        for (reading, used, left) in [
            (0., "0%", "100%"),
            (0.01, "<0.1%", ">99.9%"),
            (37.25, "37.3%", "62.7%"),
            (99.9, "99.9%", "0.1%"),
            (99.99, ">99.9%", "<0.1%"),
            (100., "100%", "0%"),
        ] {
            assert_eq!(percentages(reading), (used.into(), left.into()));
        }
    }
    #[test]
    fn the_conversation_strip_renders_the_live_value_without_scrolling() {
        let ctx = egui::Context::default();
        crate::skin::install(&ctx);
        for (width, used_percent, label) in [
            (170., 99.99, ">99.9% used"),
            (249., 32.5, "32.5% used"),
            (865., 99.99, ">99.9% used"),
        ] {
            let mut meter = Meter::default();
            let now = chat::unix_now();
            meter.response(chat::WeeklyUsage {
                checked_at: now,
                used_percent,
                resets_at: Some(now + 7500),
                ..value()
            });
            let frame = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let (row, _) =
                        ui.allocate_exact_size(egui::vec2(width, 39.), egui::Sense::hover());
                    assert!(!meter.strip(ui, row, None, &diagnostics::Log::default()));
                });
            });
            assert!(frame.shapes.iter().any(
                |shape| matches!(&shape.shape,egui::Shape::Text(t) if t.galley.text()==label && !t.galley.elided)
            ));
            assert!(meter.check.is_none());
        }
    }

    #[test]
    fn a_change_of_account_stops_the_previous_lookup() {
        let mut a = Assistant::default();
        let cancel = Arc::new(AtomicBool::new(false));
        a.weekly.response(value());
        a.weekly.check = Some(Check {
            trace: Trace::default(),
            receiver: mpsc::channel().1,
            cancel: cancel.clone(),
        });
        a.select(
            &egui::Context::default(),
            Account {
                id: "another".into(),
                label: "B".into(),
                selected: true,
                model: None,
                signed_in: true,
                plan_enabled: false,
                welcome: false,
            },
        );
        assert!(cancel.load(Ordering::Acquire));
        assert!(a.weekly.report.is_none());
    }
}
