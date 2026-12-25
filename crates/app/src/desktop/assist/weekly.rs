//! A usage lookup must never block composing a request or selecting an account.
//! The local Codex account is an optional, read-only source for this session.
use super::*;
use std::time::Duration;

struct Check {
    receiver: mpsc::Receiver<Result<chat::WeeklyUsage>>,
    cancel: Arc<AtomicBool>,
}
impl Drop for Check {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

#[derive(Default)]
pub(super) struct Meter {
    report: Option<chat::WeeklyUsage>,
    check: Option<Check>,
    refresh: bool,
    error: Option<String>,
    scrolled: bool,
}
impl Meter {
    fn start(&mut self, ctx: &egui::Context, active: Option<&Account>) {
        let (tx, receiver) = mpsc::sync_channel(1);
        let cancel = Arc::new(AtomicBool::new(false));
        self.check = Some(Check {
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
    pub(super) fn compact(&self, now: u64) -> Option<String> {
        let report = self
            .report
            .as_ref()
            .filter(|r| self.scrolled && r.current(now))?;
        Some(format!("{} used", percent(report.used_percent)))
    }
    fn poll(&mut self, now: u64) {
        if let Some(check) = &self.check {
            let result = match check.receiver.try_recv() {
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err(anyhow!("Usage check stopped. Try again.")))
                }
                Ok(r) => Some(r),
            };
            if let Some(result) = result {
                self.check = None;
                match result {
                    Ok(r) => self.response(r),
                    Err(e) => {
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
    pub(super) fn ui(&mut self, ui: &mut egui::Ui, active: Option<&Account>) {
        let now = chat::unix_now();
        self.poll(now);
        if self.refresh
            && self.check.is_none()
            && self
                .report
                .as_ref()
                .is_none_or(|r| now.saturating_sub(r.checked_at) >= 300)
        {
            self.start(ui.ctx(), active);
        }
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
                    self.start(ui.ctx(), active);
                }
            }
            if self.refresh && ui.button("Stop").on_hover_text("Stop checking Codex and clear this reading").clicked() {
                *self = Self::default();
            }
            if active.is_none_or(|a| !a.plan_enabled || !a.signed_in) {
                usage(ui);
            }
        });
        let mut scrolled = false;
        if let Some(r) = &self.report {
            let color = if r.used_percent >= 90. {
                Color32::from_rgb(165, 75, 17)
            } else {
                TEAL
            };
            ui.scope(|ui| {
                // Keep the text and bar together without giving non-interactive
                // labels the height of a touch target.
                ui.spacing_mut().interact_size.y = 20.;
                ui.horizontal_wrapped(|ui| {
                    let reading = ui.colored_label(
                        color,
                        RichText::new(percentages(r.used_percent))
                            .size(18.)
                            .strong(),
                    );
                    scrolled = !ui.clip_rect().contains_rect(reading.rect);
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
        if scrolled != self.scrolled {
            self.scrolled = scrolled;
            ui.ctx().request_repaint();
        }
        if let Some(r) = &self.report {
            let source = if r.account_hint.is_empty() {
                "ChatGPT response".into()
            } else {
                format!("Local Codex · {}", r.account_hint)
            };
            let elapsed = (now - r.checked_at) / 60;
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
fn percent(p: f64) -> String {
    if p.fract() == 0. {
        format!("{p:.0}%")
    } else {
        format!("{p:.1}%")
    }
}
fn percentages(p: f64) -> String {
    format!("{} used · {} left", percent(p), percent(100. - p))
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
        assert!(m.compact(120).is_none());
        m.scrolled = true;
        assert_eq!(m.compact(120).as_deref(), Some("32.5% used"));
        assert!(m.compact(220).is_none());
        m.poll(219);
        assert_eq!(
            percentages(m.report.as_ref().unwrap().used_percent),
            "32.5% used · 67.5% left"
        );
        m.poll(220);
        assert!(m.report.is_none());
        m.response(value());
        let (tx, receiver) = mpsc::sync_channel(1);
        m.check = Some(Check {
            receiver,
            cancel: Default::default(),
        });
        m.refresh = true;
        tx.send(Err(anyhow!("wrong account"))).unwrap();
        m.poll(210);
        assert!(!m.refresh);
        assert!(m.report.is_none() && m.check.is_none() && m.error.is_some());
        assert_eq!(percentages(100.), "100% used · 0% left");
        assert_eq!(countdown(1), "1m");
        assert_eq!(countdown(90000), "1d 1h");
    }
    #[test]
    fn a_change_of_account_stops_the_previous_lookup() {
        let mut a = Assistant::default();
        let cancel = Arc::new(AtomicBool::new(false));
        a.weekly.response(value());
        a.weekly.check = Some(Check {
            receiver: mpsc::channel().1,
            cancel: cancel.clone(),
        });
        a.select(
            &egui::Context::default(),
            Account {
                id: "another".into(),
                label: "B".into(),
                signed_in: true,
                plan_enabled: false,
                welcome: false,
            },
        );
        assert!(cancel.load(Ordering::Acquire));
        assert!(a.weekly.report.is_none());
    }
}
