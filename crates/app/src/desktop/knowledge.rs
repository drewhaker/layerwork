//! Local-only history. No provider, request or prompt builder reads this store.
use super::*;
use layerwork_storage::knowledge::{Entry, Knowledge};
use std::time::Instant;

#[derive(Default)]
pub(super) struct Browser {
    query: String,
    new_note: String,
    selected: Option<Entry>,
    results: Vec<Entry>,
    context: Option<String>,
    status: String,
}

impl Browser {
    pub(super) fn archive(&mut self, view: &View, question: &str, answer: &str) {
        let save = || -> Result<()> {
            let dir = data_dir()?;
            if !dir.join("knowledge.sqlite3").exists() {
                return Ok(());
            }
            let db = Knowledge::open(&dir)?;
            if db.enabled("history")? && !question.trim().is_empty() {
                db.insert(
                    &view.project_id,
                    &view.head,
                    "Conversation",
                    &format!("You · {question}\nAssistant · {answer}"),
                )?;
            }
            Ok(())
        };
        if save().is_err() {
            self.status =
                "Conversation skipped. Check local storage and remove sensitive text.".into();
        }
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui, view: Option<&View>) {
        if let Err(error) = self.contents(ui, view) {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("Local knowledge unavailable. {error}"),
            );
        }
    }

    fn contents(&mut self, ui: &mut egui::Ui, view: Option<&View>) -> Result<()> {
        let project = view.map_or("", |v| v.project_id.as_str());
        if self.context.as_deref() != Some(project) {
            self.results.clear();
            self.selected = None;
            self.context = Some(project.to_owned());
        }
        ui.label("Search stays on this computer. Local history is separate from provider sessions. Avoid saving secrets.");
        let db = Knowledge::open(&data_dir()?)?;
        for (key, label) in [
            ("history", "Save future conversations locally"),
            ("retrieval", "Show matching pinned notes in local search"),
            ("cross_project", "Search across projects"),
        ] {
            let mut state = db.enabled(key)?;
            if ui.checkbox(&mut state, label).changed() {
                db.enable(key, state)?;
                self.results.clear();
                self.selected = None;
            }
        }
        ui.separator();
        if let Some(v) = view {
            ui.label("New design decision or preference");
            ui.text_edit_multiline(&mut self.new_note);
            for kind in ["Decision", "Preference"] {
                if ui.button(format!("Save {kind}")).clicked() {
                    db.insert(&v.project_id, &v.head, kind, &self.new_note)?;
                    self.new_note.clear();
                    self.results = db.search(project, "", false)?;
                }
            }
        }
        ui.separator();
        ui.label("Search local history and notes");
        ui.text_edit_singleline(&mut self.query);
        if ui.button("Search").clicked() {
            self.selected = None;
            self.results = db.search(project, &self.query, false)?;
            self.status = format!("{} results · most recent 100", self.results.len());
        }
        if ui.button("Check and rebuild search index").clicked() {
            db.rebuild()?;
            db.verify()?;
            self.status = "Index rebuilt and database checked.".into();
        }
        if ui.button("Benchmark local lookup").clicked() {
            let start = Instant::now();
            let _ = db.enabled("retrieval")?;
            let baseline = start.elapsed();
            let start = Instant::now();
            let _ = db.search(project, &self.query, false)?;
            self.status = format!(
                "{} · preference lookup {} µs · search {} µs",
                std::env::consts::OS,
                baseline.as_micros(),
                start.elapsed().as_micros()
            );
        }
        ui.label(&self.status);
        if db.enabled("retrieval")? && !self.query.is_empty() {
            for entry in db.search(project, &self.query, true)? {
                ui.label(format!("Pinned · {}", entry.body));
            }
        }
        for entry in &self.results {
            if ui
                .selectable_label(
                    false,
                    format!(
                        "{} · {} · {}",
                        entry.kind,
                        entry.revision.chars().take(8).collect::<String>(),
                        entry.body.chars().take(52).collect::<String>()
                    ),
                )
                .clicked()
            {
                self.selected = Some(entry.clone());
            }
        }
        if let Some(entry) = &mut self.selected {
            ui.separator();
            ui.label(format!(
                "Project {} · revision {}",
                entry.project, entry.revision
            ));
            ui.text_edit_multiline(&mut entry.body);
            if entry.kind != "Conversation" {
                ui.checkbox(&mut entry.approved, "Pin note for local lookup");
            }
            if ui.button("Save entry").clicked() {
                db.edit(entry.id, &entry.body, entry.approved)?;
            } else if ui.button("Delete entry").clicked() {
                db.delete(entry.id)?;
            } else {
                return Ok(());
            }
            self.selected = None;
            self.results = db.search(project, &self.query, false)?;
        }
        Ok(())
    }
}
