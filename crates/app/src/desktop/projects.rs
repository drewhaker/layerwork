//! A project library, not a directory picker. Paths stay on the worker side
//! of the interface and are never reconstructed from a display string.
use super::*;
use crate::skin::{action, paint_icon, regular, strong, MINT, MUTED, PAPER};
use egui::{vec2, Ui};
use layerwork_storage::{Library, ProjectRecord};
use std::fs;
pub(super) mod managed;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct Projects {
    pub recent: Vec<ProjectRecord>,
    archived: bool,
    search: String,
    name: String,
    copy_name: String,
    backups: Vec<PathBuf>,
    restored: Vec<Recovery>,
    pub switch: Option<String>,
}

pub(super) struct Listing {
    rows: Vec<ProjectRecord>,
    backups: Vec<PathBuf>,
    restored: Vec<Recovery>,
}

struct Recovery {
    folder: PathBuf,
    name: String,
}

impl Recovery {
    fn read(folder: PathBuf) -> Option<Self> {
        let title = Library::recovered_name(&folder).ok()?;
        let source = label(&folder);
        let name = if source.starts_with(&title) {
            source
        } else {
            format!("{title} · {source}")
        };
        Some(Self { folder, name })
    }
}

/// Distinguish identical titles without changing the names saved to disk.
/// A folder label is enough in most cases. Stable numbers cover two drives
/// with the same folder label, regardless of which copy was opened last.
fn distinguish<'a>(entries: impl Iterator<Item = (&'a Path, &'a mut String)>) {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for (folder, title) in entries {
        groups
            .entry(title.clone())
            .or_default()
            .push((folder, title));
    }
    let mut names = groups
        .keys()
        .cloned()
        .collect::<std::collections::HashSet<_>>();
    for (name, mut group) in groups {
        if group.len() < 2 {
            continue;
        }
        group.sort_by_key(|(path, _)| *path);
        for (path, title) in group {
            let location = path.parent().map(label).unwrap_or_default();
            let base = if location.is_empty() {
                name.clone()
            } else {
                format!("{name} · {location}")
            };
            *title = base.clone();
            let mut n = 1;
            while !names.insert(title.clone()) {
                n += 1;
                *title = format!("{base} {n}");
            }
        }
    }
}
impl Projects {
    pub(super) fn reset(&mut self, name: &str) {
        self.name = name.into();
        self.copy_name = format!("{name} copy");
        self.switch = None;
    }
    pub(super) fn update(&mut self, index: Listing) {
        self.recent = index.rows;
        self.backups = index.backups;
        self.restored = index.restored;
    }
}

fn children(root: &Path, marker: &str) -> Vec<PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|e| e.path())
        .filter(|p| p.join(marker).symlink_metadata().is_ok_and(|m| m.is_file()))
        .collect();
    paths.sort();
    paths
}

pub(super) fn recent(status: &str) -> Result<Notice> {
    recent_in(status, &data_dir()?, preferences::Defaults::load())
}

fn recent_in(status: &str, data: &Path, defaults: Result<preferences::Defaults>) -> Result<Notice> {
    let lib = Library::open(&data.join("library.sqlite3"))?;
    let mut reply = note(status);
    let mut rows = lib.recent_projects()?;
    let mut restored = Vec::new();
    let mut visited = std::collections::HashSet::new();
    let mut discover = |base: &Path| -> Result<()> {
        if !base.is_absolute() || !base.try_exists()? {
            return Ok(());
        }
        let root = base.canonicalize()?;
        if visited.insert(root.clone()) {
            managed::outside_projects(&root)?;
            Library::discover_projects(&root, &mut rows)?;
            restored.extend(
                children(&root, "data-home/layerwork/library.sqlite3")
                    .into_iter()
                    .filter_map(Recovery::read),
            );
        }
        Ok(())
    };
    // An inaccessible location (e.g. an unplugged drive) must not hide
    // projects in the index or recovered bundles at other locations.
    let active = defaults.and_then(|d| {
        let result = d.directory().and_then(|base| discover(&base));
        for previous in &d.previous_locations {
            let _ = discover(previous);
        }
        result
    });
    if let Err(e) = active {
        reply.text = format!("Check the project location in Settings. {e}");
    }
    distinguish(
        rows.iter_mut()
            .map(|r| (r.root.as_path(), &mut r.name))
            .chain(
                restored
                    .iter_mut()
                    .map(|r| (r.folder.as_path(), &mut r.name)),
            ),
    );
    reply.recent = Some(Listing {
        rows,
        backups: children(&data.join("backups"), "backup.json"),
        restored,
    });
    Ok(reply)
}

fn open_recovery(folder: &Path) -> Result<Bench> {
    // Never fall back to the main library if a recovered project or its
    // database disappears between discovery and the user's click.
    Library::recovered_name(folder).context(
        "Cannot verify this recovered copy. Check its library or restore the backup again.",
    )?;
    Bench::open(&folder.join("project"), &folder.join("data-home/layerwork"))
}

fn label(p: &Path) -> String {
    p.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

impl App {
    pub(super) fn project_library(&mut self, ui: &mut Ui, current: Option<&View>) {
        let width = ui.available_width().min(1160.);
        let margin = ((ui.available_width() - width) / 2.).round() as i8;
        egui::Frame::NONE.inner_margin(egui::Margin::symmetric(margin.max(0),16)).show(ui,|ui|{
            ui.set_width(width);
            ui.horizontal_wrapped(|ui|{
                ui.label(strong("Projects",42.));
                if action(ui,"Create new","circle-plus",0.,47.,true).clicked(){self.panel=Panel::Create;}
                if action(ui,"Create Spice rack sample","boxes",0.,47.,false).clicked(){self.spice_sample();}
                if action(ui,"Refresh","refresh-cw",0.,47.,false).clicked(){self.submit(Box::new(|_|recent("")));}
            });
            ui.add_space(12.);
            ui.horizontal_wrapped(|ui|{
                let w=ui.available_width().min(480.);
                ui.add(line(&mut self.projects.search,w).hint_text("Search projects…").margin(egui::Margin::symmetric(13,0)));
                ui.checkbox(&mut self.projects.archived,"Show archived");
            });
            let query=self.projects.search.trim().to_lowercase();
            let mut choice=None;
            let mut archive=None;
            let mut count=0;
            for row in &self.projects.recent{
                if row.archived&&!self.projects.archived || !row.name.to_lowercase().contains(&query) {continue;}
                count+=1;
                let active=current.is_some_and(|v|v.root==row.root);
                egui::Frame::new().inner_margin(11).corner_radius(10).fill(if active{MINT}else{PAPER})
                    .stroke(egui::Stroke::new(1.,crate::skin::LINE)).show(ui,|ui|{
                    ui.set_min_width(ui.available_width());
                    ui.horizontal_wrapped(|ui|{
                        let width=(ui.available_width()-if ui.available_width()>600.{355.}else{0.}).max(120.);
                        let (bounds,r)=ui.allocate_exact_size(vec2(width,45.),egui::Sense::click());
                        paint_icon(ui,bounds.left_center()+vec2(18.,0.),if active{"folder-open"}else{"folder"},26.,TEAL);
                        widgets::text(ui,widgets::rect(bounds,46.,0.,width-49.,45.),egui::Align::Min,&row.name,crate::skin::bold(22.),INK);
                        r.widget_info(||egui::WidgetInfo::labeled(egui::WidgetType::Button,ui.is_enabled(),&row.name));
                        let open=r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&row.name).clicked();
                        if action(ui,if active{"Resume"}else{"Open"},"",106.,43.,false).clicked() || open {
                            if active {self.panel=Panel::Model;}else{choice=Some(row.root.clone());}
                        }
                        if ui.button(if row.archived{"Unarchive"}else{"Archive"}).clicked(){
                            archive=Some((row.clone(),!row.archived));
                        }
                    });
                });
            }
            if count==0 {
                ui.label(if self.projects.recent.is_empty(){"Create a project or try the Spice rack sample. Your projects will appear here."}else{"No matching projects."});
            }
            if let Some(path)=choice {self.open(path);}
            if let Some((row,archived))=archive {
                self.submit(Box::new(move |_|{
                    let lib=Library::open(&data_dir()?.join("library.sqlite3"))?;
                    lib.set_listed_archived(&row,archived)?;
                    recent(if archived{"Project archived"}else{"Project restored to the list"})
                }));
            }
            if let Some(v)=current.filter(|v|!v.readonly) {
                ui.add_space(15.);
                ui.separator();
                ui.label(strong(format!("Manage {}",v.name),28.));
                self.manage_project(ui);
            }
            self.recovery_list(ui);
        });
    }

    fn manage_project(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            let width = ui.available_width().min(440.);
            ui.add(
                line(&mut self.projects.name, width)
                    .hint_text("Project name")
                    .margin(egui::Margin::symmetric(12, 0)),
            );
            if action(ui, "Rename", "pencil", 0., 45., false).clicked() {
                let name = self.projects.name.clone();
                let base = self.defaults.directory();
                self.act(move |b| {
                    managed::rename(b, &base?, &name)?;
                    let mut reply = recent("Project renamed")?;
                    reply.destination = Some(Panel::Projects);
                    Ok(reply)
                });
            }
        });
        ui.collapsing("Duplicate a checkpoint", |ui| {
            field(ui, "Branch, tag or checkpoint", &mut self.revision);
            field(ui, "New project name", &mut self.projects.copy_name);
            if action(ui, "Create independent copy", "copy", 0., 46., true).clicked() {
                let revision = self.revision.clone();
                let name = self.projects.copy_name.clone();
                let base = self.defaults.directory();
                self.act(move |b| {
                    managed::duplicate(&b.project, &base?, &name, &revision, &data_dir()?)?;
                    recent("Copy added to Projects")
                });
            }
        });
        if action(ui, "Back up project and library", "archive", 0., 46., false).clicked() {
            self.act(|b| {
                let root = data_dir()?.join("backups");
                let title = format!(
                    "{} · {}",
                    b.project.name().chars().take(199).collect::<String>(),
                    crate::discovery::today()
                );
                let to = managed::target(&root, &title, None)?;
                b.lib.backup(&b.project, &to.path)?;
                recent("Backup verified and saved")
            });
        }
    }

    fn recovery_list(&mut self, ui: &mut Ui) {
        if self.projects.backups.is_empty() && self.projects.restored.is_empty() {
            return;
        }
        ui.add_space(14.);
        ui.separator();
        ui.label(strong("Backups and recovered copies", 26.));
        ui.label(
            RichText::new(
                "Restore creates a separate copy with its own material library and export history.",
            )
            .font(regular(18.))
            .color(MUTED),
        );
        let mut selected = None;
        for backup in &self.projects.backups {
            if action(
                ui,
                &format!("Restore {}", label(backup)),
                "rotate-ccw",
                0.,
                45.,
                false,
            )
            .clicked()
            {
                selected = Some(backup.clone());
            }
        }
        if let Some(path) = selected {
            let base = self.defaults.directory();
            self.submit(Box::new(move |b| {
                let to = managed::target(&base?, &format!("{} recovered", label(&path)), None)?;
                layerwork_storage::restore(&path, &to.path)?;
                *b = Some(open_recovery(&to.path)?);
                recent("Recovered a separate copy with its own library")
            }));
        }
        let mut chosen = None;
        for recovery in &self.projects.restored {
            if action(ui, &recovery.name, "folder-open", 0., 45., false)
                .on_hover_text(&recovery.name)
                .clicked()
            {
                chosen = Some(recovery.folder.clone());
            }
        }
        if let Some(folder) = chosen {
            if self
                .view
                .as_ref()
                .is_some_and(|v| v.root == folder.join("project"))
            {
                self.panel = Panel::Model;
            } else {
                self.submit(Box::new(move |b| {
                    *b = Some(open_recovery(&folder)?);
                    recent("")
                }));
            }
        }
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
