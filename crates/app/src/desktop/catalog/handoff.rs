//! Check for new model downloads on return from the browser or on Refresh.
//! No persistent folder watcher or access to unrelated file contents.
use super::*;
use crate::discovery::files::{self, Arrival};
use std::time::{Duration, SystemTime};

pub(super) struct Recent {
    since: SystemTime,
    away: bool,
    inbox: Option<mpsc::Receiver<Vec<Arrival>>>,
    results: Vec<Arrival>,
}

impl Recent {
    pub(super) fn start() -> Self {
        Self {
            since: SystemTime::now(),
            away: false,
            inbox: None,
            results: Vec::new(),
        }
    }

    fn refresh(&mut self, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        let since = self.since;
        let ctx = ctx.clone();
        self.inbox = Some(rx);
        self.results.clear();
        thread::spawn(move || {
            let files = files::directory()
                .map(|dir| files::recent(&dir, since))
                .unwrap_or_default();
            let _ = tx.send(files);
            ctx.request_repaint();
        });
    }

    pub(super) fn expired(&self) -> bool {
        self.since
            .elapsed()
            .is_ok_and(|time| time > Duration::from_secs(30 * 60))
    }

    pub(super) fn show(&mut self, ui: &mut Ui, choices: &mut Gallery) -> Option<Arrival> {
        if let Some(rx) = &self.inbox {
            match rx.try_recv() {
                Ok(files) => {
                    self.results = files;
                    self.inbox = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.inbox = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let focused = ui.input(|i| i.focused);
        let returned = self.away && focused;
        self.away = !focused;
        ui.horizontal_wrapped(|ui| {
            if self.inbox.is_some() {
                ui.spinner();
                ui.label("Checking Downloads…");
            } else {
                if action(ui, "Refresh downloads", "refresh-cw", 0., 39., false).clicked()
                    || returned
                {
                    self.refresh(ui.ctx());
                }
                ui.weak(if self.results.is_empty() {
                    "New models in Downloads will appear here."
                } else {
                    "Choose a new download to preview."
                });
                if !self.results.is_empty()
                    && action(ui, "Show previews", "images", 0., 39., false)
                        .on_hover_text("Read the listed model files to compare thumbnails.")
                        .clicked()
                {
                    *choices =
                        Gallery::new(self.results.iter().cloned().map(Model::Download).collect());
                }
            }
        });
        for file in &self.results {
            let name = file.path.file_name()?.to_str()?;
            if action(ui, name, "file-check", ui.available_width(), 42., false)
                .on_hover_text(format!("Preview {name}"))
                .clicked()
            {
                return Some(file.clone());
            }
        }
        None
    }
}
