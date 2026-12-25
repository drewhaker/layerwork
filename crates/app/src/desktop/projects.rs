use super::*;
use layerwork_storage::{Library, ProjectRecord};

#[derive(Default)]
pub(super) struct Projects {
    pub recent: Vec<ProjectRecord>,
    archived: bool,
    name: String,
    destination: String,
    copy_name: String,
    backup: String,
    restore_from: String,
    restore_to: String,
    pub switch: Option<String>,
}

impl Projects {
    pub(super) fn reset(&mut self, name: &str) {
        self.name = name.into();
        self.copy_name = format!("{name} copy");
        self.destination.clear();
        self.backup.clear();
        self.switch = None;
    }
}

pub(super) fn recent(status: &str) -> Result<Notice> {
    let lib = Library::open(&data_dir()?.join("library.sqlite3"))?;
    Ok(Notice {
        recent: Some(lib.recent_projects()?),
        ..note(status)
    })
}

impl App {
    pub(super) fn project_library(&mut self, ui: &mut egui::Ui, current: Option<&View>) {
        ui.label(crate::skin::strong("Projects", 38.));
        ui.horizontal_wrapped(|ui| {
            if crate::skin::action(ui, "Create new", "circle-plus", 0., 47., true).clicked() {
                self.panel = Panel::Create;
            }
            if crate::skin::action(ui, "Open project…", "folder-open", 0., 47., false).clicked() {
                self.pick(ui.ctx(), Pick::OpenProject);
            }
            if crate::skin::action(ui, "Create Spice rack sample", "boxes", 0., 47., false)
                .clicked()
            {
                self.spice_sample();
            }
        });
        ui.collapsing("Open a project by path", |ui| {
            field(ui, "Project folder", &mut self.path);
            ui.horizontal_wrapped(|ui| {
                if ui.button("Browse…").clicked() {
                    self.pick(ui.ctx(), Pick::Project);
                }
                if primary(ui, "Open") {
                    self.open();
                }
            });
        });
        if let Some(v) = current.filter(|v| !v.readonly) {
            ui.separator();
            self.manage_projects(ui, v);
        } else {
            self.recent_ui(ui, current.map(|v| v.project_id.as_str()));
        }
        self.restore_ui(ui);
    }

    pub(super) fn recent_ui(&mut self, ui: &mut egui::Ui, current: Option<&str>) {
        let mut choice = None;
        let mut archive = None;
        if !self.projects.recent.is_empty() {
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                ui.heading("Recent projects");
                ui.checkbox(&mut self.projects.archived, "Show archived");
            });
            for row in &self.projects.recent {
                if row.archived && !self.projects.archived {
                    continue;
                }
                ui.horizontal_wrapped(|ui| {
                    let active = Some(row.id.as_str()) == current;
                    if ui
                        .add_enabled(!active, egui::Button::new(&row.name))
                        .clicked()
                    {
                        choice = Some(row.root.clone());
                    }
                    if active {
                        ui.colored_label(TEAL, "Open");
                    }
                    ui.label(&row.last_opened);
                    if ui
                        .button(if row.archived { "Unarchive" } else { "Archive" })
                        .clicked()
                    {
                        archive = Some((row.id.clone(), !row.archived));
                    }
                });
                ui.weak(row.root.display().to_string());
            }
        }
        if let Some(path) = choice {
            self.path = path.display().to_string();
            self.open();
        }
        if let Some((id, archived)) = archive {
            self.submit(Box::new(move |_| {
                let lib = Library::open(&data_dir()?.join("library.sqlite3"))?;
                lib.set_archived(&id, archived)?;
                recent(if archived {
                    "Archived in the project list"
                } else {
                    "Project restored to the list"
                })
            }));
        }
    }

    pub(super) fn manage_projects(&mut self, ui: &mut egui::Ui, v: &View) {
        ui.heading("Project settings");
        field(ui, "Display name", &mut self.projects.name);
        if ui.button("Rename project").clicked() {
            let name = self.projects.name.clone();
            self.act(move |b| {
                b.project.rename(&name)?;
                b.refresh_index()?;
                recent("Project renamed")
            });
        }
        ui.collapsing("Duplicate a checkpoint", |ui| {
            field(ui, "Source branch, tag or checkpoint", &mut self.revision);
            field(ui, "Name for copy", &mut self.projects.copy_name);
            field(ui, "New project folder", &mut self.projects.destination);
            if primary(ui, "Create independent copy") {
                let revision = self.revision.clone();
                let name = self.projects.copy_name.clone();
                let path = PathBuf::from(self.projects.destination.trim());
                self.act(move |b| {
                    let copy = b.project.duplicate(&path, &name, &revision)?;
                    b.lib.index_project(&copy)?;
                    recent("Copy saved under Recent projects")
                });
            }
        });
        ui.collapsing("Portable backup", |ui| {
            field(ui, "New backup directory", &mut self.projects.backup);
            if primary(ui, "Back up project and library") {
                let path = PathBuf::from(self.projects.backup.trim());
                self.act(move |b| {
                    b.lib.backup(&b.project, &path)?;
                    Ok(note("Backup verified and saved"))
                });
            }
        });
        self.recent_ui(ui, Some(&v.project_id));
    }

    pub(super) fn restore_ui(&mut self, ui: &mut egui::Ui) {
        ui.collapsing("Restore a portable backup",|ui|{
            field(ui,"Backup directory",&mut self.projects.restore_from);
            field(ui,"New destination directory",&mut self.projects.restore_to);
            if primary(ui,"Verify and restore"){
                let src=PathBuf::from(self.projects.restore_from.trim());
                let dest=PathBuf::from(self.projects.restore_to.trim());
                self.submit(Box::new(move |b|{
                    layerwork_storage::restore(&src,&dest)?;
                    *b=Some(Bench::open(&dest.join("project"),&dest.join("data-home/layerwork"))?);
                    Ok(note(format!("Restored with an isolated library in {}. Reopen this project folder to keep using it.",dest.display())))
                }));
            }
        });
    }

    pub(super) fn switch_ui(&mut self, ui: &mut egui::Ui) {
        if let Some(branch) = self.projects.switch.clone() {
            ui.label(format!("Switch to {branch} with a saved draft?"));
            if ui.button("Keep draft on this branch").clicked() {
                self.switch_to(branch.clone(), None);
            }
            field(ui, "Checkpoint message", &mut self.message);
            if ui.button("Commit and switch").clicked() {
                self.switch_to(branch, Some(self.message.clone()));
            }
            if ui.button("Cancel switch").clicked() {
                self.projects.switch = None;
            }
        }
    }

    pub(super) fn switch_to(&mut self, branch: String, commit: Option<String>) {
        self.act(move |b| {
            if let Some(message) = commit {
                b.commit(&message)?;
            }
            let previous = b.project.branch()?;
            b.project.switch(&branch)?;
            if let Err(e) = b.reload() {
                b.project.switch(&previous)?;
                b.reload()?;
                return Err(e);
            }
            Ok(note("Branch opened"))
        });
    }
}
