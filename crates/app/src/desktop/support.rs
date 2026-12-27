//! Offline support reports use an allowlist. No raw log, file contents,
//! command output, chat, URL, profile, tool path or user-entered text.
use super::*;
use crate::skin::{action, strong};
use layerwork_storage::health::{self, DatabaseState, Health};
use serde::Serialize;

#[derive(Serialize)]
struct Summary {
    version: &'static str,
    os: &'static str,
    architecture: &'static str,
    provider: &'static str,
    provider_configured: bool,
    debug_logging: bool,
    plate_check: Option<bool>,
    local_integrations: BTreeMap<&'static str, &'static str>,
    database_checks: Option<Health>,
}

impl Summary {
    fn advice(&self) -> Vec<&'static str> {
        let mut tips = Vec::new();
        if !self.provider_configured {
            tips.push("Check AI providers and Manage account before sending. Local design and export work offline.");
        }
        if self.debug_logging {
            tips.push("Debug logging records chat text. Turn it off after troubleshooting.");
        }
        if self.plate_check == Some(false) {
            tips.push("Review the active plate in Validation. Check geometry and printer fit.");
        }
        if self
            .local_integrations
            .get("Git")
            .is_some_and(|s| !matches!(*s, "detected" | "version_read"))
        {
            tips.push("Install Git 2.28 or newer and restart Layerwork to enable project history.");
        }
        if self
            .local_integrations
            .values()
            .any(|s| matches!(*s, "incompatible" | "check_failed"))
        {
            tips.push("Review executable paths in Export or Local integrations. Rescan after correcting a path.");
        }
        if let Some(health) = &self.database_checks {
            if [health.library, health.knowledge]
                .iter()
                .any(|s| matches!(s, DatabaseState::Unavailable | DatabaseState::Inconsistent))
            {
                tips.push("Close other editors and repeat the local check. Preserve backups before attempting any repair.");
            }
            if health.knowledge == DatabaseState::Passed && health.local_search_us.is_none() {
                tips.push(
                    "The search query did not complete. Inspect Local knowledge and its index.",
                );
            }
        } else {
            tips.push("The data folder is unavailable. Check local file permissions.");
        }
        if tips.is_empty() {
            tips.push(
                "No action suggested from these local checks. Verify any optional tool separately.",
            );
        }
        tips
    }
}

#[derive(Default)]
pub(super) struct Support {
    task: Option<mpsc::Receiver<Summary>>,
    preview: Option<(Summary, String)>,
    notice: String,
}

fn export(root: &Path, text: &str) -> Result<PathBuf> {
    let directory = root.join("diagnostics");
    std::fs::create_dir_all(&directory)?;
    anyhow::ensure!(
        layerwork_fs::is_plain_dir(&directory),
        "Choose a regular diagnostics directory"
    );
    let path = directory.join(format!("layerwork-{}.json", uuid::Uuid::new_v4()));
    preferences::write_config(&path, text.as_bytes())?;
    Ok(path)
}

impl App {
    pub(super) fn support_ui(&mut self, ui: &mut egui::Ui) {
        ui.label(strong("Offline troubleshooting", 25.));
        ui.label("Check the local databases and selected provider configuration. No network requests or log uploads.");
        if let Some(rx) = &self.support.task {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ui.spinner();
                    return;
                }
                Ok(summary) => {
                    if let Ok(text) = serde_json::to_string_pretty(&summary) {
                        self.support.preview = Some((summary, text));
                    }
                }
                Err(_) => self.support.notice = "Local checks stopped. Try again.".into(),
            }
            self.support.task = None;
        }
        if self.support.preview.is_none()
            && action(ui, "Preview diagnostics", "", 232., 42., true).clicked()
        {
            self.support.notice.clear();
            let mut summary = Summary {
                version: env!("CARGO_PKG_VERSION"),
                os: std::env::consts::OS,
                architecture: std::env::consts::ARCH,
                provider: self.assistant.provider().name(),
                provider_configured: self.assistant.connected(),
                debug_logging: self.log.is_enabled(),
                plate_check: self.view.as_ref().map(|v| v.fit.is_empty()),
                local_integrations: self.integrations.summary(&mut self.locations),
                database_checks: None,
            };
            let (tx, rx) = mpsc::channel();
            self.support.task = Some(rx);
            let ctx = ui.ctx().clone();
            thread::spawn(move || {
                summary.database_checks = data_dir().ok().map(|root| health::check(&root));
                let _ = tx.send(summary);
                ctx.request_repaint();
            });
        }
        let mut dismiss = false;
        if let Some((summary, text)) = &self.support.preview {
            ui.add_space(10.);
            ui.label(strong("Local guidance", 21.));
            for tip in summary.advice() {
                ui.label(tip);
            }
            ui.label("The search time measures one fixed, read-only FTS5 query in microseconds. A null result means unavailable. Provider configuration is checked locally without testing connectivity.");
            ui.label(strong("Exact report", 21.));
            egui::ScrollArea::vertical()
                .id_salt("offline support report")
                .max_height(274.)
                .show(ui, |ui| {
                    ui.monospace(text);
                });
            ui.horizontal_wrapped(|ui| {
                if ui.button("Save report locally").clicked() {
                    self.support.notice = match data_dir().and_then(|root| export(&root, text)) {
                        Ok(path) => format!("Saved to {}", path.display()),
                        Err(_) => {
                            "Unable to save the report. Check permissions and free space.".into()
                        }
                    };
                }
                if ui.button("Copy report").clicked() {
                    ui.ctx().copy_text(text.clone());
                    self.support.notice = "Copied only the displayed JSON.".into();
                }
                dismiss = ui.button("Discard preview").clicked();
            });
        }
        if dismiss {
            self.support.preview = None;
            self.support.notice.clear();
        }
        if !self.support.notice.is_empty() {
            ui.label(&self.support.notice);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn export_is_the_preview_and_excludes_neighboring_files() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("private-user");
        std::fs::create_dir(&root)?;
        std::fs::write(
            root.join("debug.log"),
            "private token private chat private model private path",
        )?;
        let summary = Summary {
            version: env!("CARGO_PKG_VERSION"),
            os: std::env::consts::OS,
            architecture: std::env::consts::ARCH,
            provider: "Ollama",
            provider_configured: false,
            debug_logging: true,
            plate_check: Some(false),
            local_integrations: BTreeMap::new(),
            database_checks: Some(health::check(&root)),
        };
        let text = serde_json::to_string_pretty(&summary)?;
        assert!(!text.contains("private"));
        assert!(!root.join("diagnostics").exists());
        let path = export(&root, &text)?;
        assert_eq!(std::fs::read_to_string(path)?, text);
        Ok(())
    }
}
