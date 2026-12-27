//! A project library, not a directory picker. Paths stay on the worker side
//! of the interface and are never reconstructed from a display string.
use super::widgets::{hit, rect, surface, text, zone};
use super::*;
use crate::skin::{action, bold, paint_icon, regular, strong, MUTED, PAPER, SELECTED};
use egui::{vec2, Align, Sense, Ui};
use layerwork_storage::{Library, ProjectRecord};
use std::fs;
pub(super) mod checkpoint;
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
    checkpoint: checkpoint::Choice,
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
        let name = recovery_title(&title, &label(&folder));
        Some(Self { folder, name })
    }
}

fn backup_title(title: &str, date: &str) -> String {
    // A managed leaf has 220 bytes. Reserve room for the date, a possible
    // collision number and the " recovered" suffix, even with multibyte names.
    let prefix = &title[..title.floor_char_boundary(189)];
    format!("{} · {date}", prefix.trim_end())
}

fn recovery_title(title: &str, source: &str) -> String {
    // Use the saved title once, even after a rename or a slash substitution.
    // Retain the date and both collision numbers so restores stay distinct.
    if let Some((_, details)) = source.rsplit_once(" · ") {
        if details
            .split_whitespace()
            .next()
            .is_some_and(crate::discovery::valid_date)
        {
            return format!("{title} · {details}");
        }
    }
    if source.starts_with(title) {
        source.to_owned()
    } else {
        format!("{title} · {source}")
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
    pub(super) fn header_name(&self, view: &View) -> String {
        if view.recovered {
            return format!("Recovered · {}", view.name);
        }
        self.recent
            .iter()
            .find(|r| r.id == view.project_id && r.root == view.root)
            .map_or_else(|| view.name.clone(), |r| r.name.clone())
    }

    pub(super) fn reset(&mut self, name: &str) {
        self.name = name.into();
        self.copy_name = format!("{} copy", name.chars().take(235).collect::<String>());
        self.checkpoint = Default::default();
        self.switch = None;
    }
    pub(super) fn update(&mut self, index: Listing) {
        if index.rows.is_empty() {
            self.search.clear();
        }
        if !index.rows.iter().any(|row| row.archived) {
            self.archived = false;
        }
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

/// Start with the new-project choices on a first run. Give returning users
/// direct access to named projects, archives and recovery instead.
pub(super) fn landing(status: &str) -> Result<Notice> {
    let mut notice = recent(status)?;
    if notice.recent.as_ref().is_some_and(|list| {
        !list.rows.is_empty() || !list.restored.is_empty() || !list.backups.is_empty()
    }) {
        notice.destination = Some(Panel::Projects);
    }
    Ok(notice)
}

/// Only reopen a project the user actually opened. Merely discovering
/// a nearby folder must never select it automatically.
pub(super) fn startup(bench: &mut Option<Bench>) -> Result<Notice> {
    let mut notice = landing("")?;
    let Some(row) = notice
        .recent
        .as_ref()
        .and_then(|l| l.rows.first())
        .filter(|r| !r.archived && !r.last_opened.is_empty())
    else {
        return Ok(notice);
    };
    let data = data_dir()?;
    let open = || {
        let project = layerwork_storage::Project::open_listed(row)?;
        with_inventory(Bench::from_project(project, &data)?, &data)
    };
    match open() {
        Ok(project) => {
            *bench = Some(project);
            notice.destination = Some(Panel::Model);
        }
        Err(err) => notice.text = format!("Could not reopen the last project. {err}"),
    }
    Ok(notice)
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
    rows.retain(|r| !r.location_replaced());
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

/// A desktop recovery uses the same shelf regardless of whether it was
/// opened by path, via the projects page, or immediately after a restore.
pub(super) fn with_inventory(mut bench: Bench, data: &Path) -> Result<Bench> {
    bench.use_shared_materials(data)?;
    Ok(bench)
}

fn open_recovery(folder: &Path, data: &Path) -> Result<Bench> {
    // Never fall back to the main library if a recovered project or its
    // database disappears between discovery and the user's click.
    Library::recovered_name(folder).context(
        "Cannot verify this recovered copy. Check its library or restore the backup again.",
    )?;
    with_inventory(
        Bench::open(&folder.join("project"), &folder.join("data-home/layerwork"))?,
        data,
    )
}

fn label(p: &Path) -> String {
    p.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

impl App {
    pub(super) fn open_window(&mut self, id: &str) {
        let result = std::env::current_exe().and_then(|exe| {
            std::process::Command::new(exe)
                .args(["gui", "--project-id", id])
                .spawn()
        });
        match result {
            Ok(mut child) => {
                thread::spawn(move || {
                    let _ = child.wait();
                });
                self.status = "Opening project in another window".into();
                self.error = false;
            }
            Err(error) => {
                self.error = true;
                self.status = format!("Could not open a new window. {error}");
            }
        }
    }

    pub(super) fn project_library(&mut self, ui: &mut Ui, current: Option<&View>) {
        let width = ui.available_width().min(1220.);
        let wide = width >= 980. && current.is_some_and(|v| !v.readonly);
        ui.add_space(14.);
        ui.vertical_centered(|ui| {
            ui.allocate_ui_with_layout(vec2(width, 0.), egui::Layout::top_down(Align::Min), |ui| {
                ui.set_width(width);
                self.projects_header(ui);
                ui.add_space(13.);
                ui.separator();
                ui.add_space(13.);
                if wide {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 30.;
                        ui.allocate_ui_with_layout(
                            vec2(width - 454., 0.),
                            egui::Layout::top_down(Align::Min),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 10.;
                                self.project_list(ui, current);
                            },
                        );
                        ui.allocate_ui_with_layout(
                            vec2(424., 0.),
                            egui::Layout::top_down(Align::Min),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 10.;
                                self.project_actions(ui, current);
                            },
                        );
                    });
                } else {
                    self.project_list(ui, current);
                    ui.add_space(18.);
                    self.project_actions(ui, current);
                }
            });
        });
    }

    fn projects_header(&mut self, ui: &mut Ui) {
        let width = ui.available_width();
        let compact = width < 380.;
        let (row, _) = ui.allocate_exact_size(
            vec2(width, if compact { 112. } else { 58. }),
            Sense::hover(),
        );
        text(
            ui,
            rect(row, 0., 0., width, 58.),
            Align::Min,
            "Projects",
            bold(if compact { 36. } else { 45. }),
            INK,
        );
        let top = if compact { 62. } else { 5. };
        let create_width = if width < 470. { 147. } else { 189. };
        let mut create = zone(
            ui,
            "new",
            rect(row, width - create_width, top, create_width, 50.),
        );
        if action(
            &mut create,
            if width < 470. { "Create" } else { "Create new" },
            "circle-plus",
            create_width,
            48.,
            true,
        )
        .clicked()
        {
            self.panel = Panel::Create;
        }
    }

    fn project_list(&mut self, ui: &mut Ui, current: Option<&View>) {
        let width = ui.available_width();
        let has_archived = self.projects.recent.iter().any(|row| row.archived);
        let narrow = has_archived && width < 535.;
        let (top, _) =
            ui.allocate_exact_size(vec2(width, if narrow { 100. } else { 51. }), Sense::hover());
        let refresh = hit(
            ui,
            "refresh projects",
            rect(top, width - 49., 1., 48., 48.),
            "Refresh projects",
        );
        surface(ui, &refresh, false);
        paint_icon(ui, refresh.rect.center(), "refresh-cw", 22., INK);
        if refresh.on_hover_text("Refresh projects").clicked() {
            self.submit("Refresh project list", Box::new(|_| recent("")));
        }
        if self.projects.recent.is_empty() {
            paint_icon(ui, top.left_center() + vec2(15., 0.), "folder", 26., ACTION);
            text(
                ui,
                rect(top, 43., 0., width - 105., 50.),
                Align::Min,
                if width < 397. {
                    "No projects yet"
                } else {
                    "Your projects will appear here."
                },
                regular(18.),
                MUTED,
            );
            return;
        }
        let controls = if has_archived && !narrow { 233. } else { 62. };
        let search = rect(top, 1., 1., width - controls, 48.);
        let mut field = zone(ui, "find projects", search.expand(1.));
        field.put(
            search,
            line(&mut self.projects.search, search.width())
                .hint_text("Search projects…")
                .margin(egui::Margin::symmetric(14, 0)),
        );
        if has_archived {
            let mut show = zone(
                ui,
                "archived",
                rect(
                    top,
                    if narrow { 0. } else { width - 218. },
                    if narrow { 56. } else { 3. },
                    165.,
                    44.,
                ),
            );
            show.checkbox(&mut self.projects.archived, "Show archived");
        }
        let query = self.projects.search.trim().to_lowercase();
        let mut chosen = None;
        let mut new_window = None;
        let mut archive = None;
        let mut count = 0;
        ui.add_space(5.);
        for row in &self.projects.recent {
            if row.archived && !self.projects.archived || !row.name.to_lowercase().contains(&query)
            {
                continue;
            }
            count += 1;
            let active = current.is_some_and(|v| v.project_id == row.id && v.root == row.root);
            let (bounds, _) = ui.allocate_exact_size(vec2(width, 76.), Sense::hover());
            if !ui.is_rect_visible(bounds) {
                continue;
            }
            let small = width < 480.;
            let end = if small { 62. } else { 161. };
            let window_width = if active { 0. } else { 48. };
            let open = hit(
                ui,
                ("open project", &row.root),
                rect(bounds, 0., 0., width - end - window_width, 76.),
                &row.name,
            );
            let focus = open.has_focus() || open.hovered();
            ui.painter().rect(
                bounds,
                11,
                if active { SELECTED } else { PAPER },
                egui::Stroke::new(1.3, if focus { ACTION } else { crate::skin::LINE }),
                egui::StrokeKind::Inside,
            );
            let left = if small { 52. } else { 62. };
            paint_icon(
                ui,
                bounds.left_center() + vec2(left / 2., 0.),
                if active { "folder-open" } else { "folder" },
                26.,
                ACTION,
            );
            let w = width - end - window_width - left - 32.;
            text(
                ui,
                rect(bounds, left, 10., w, 31.),
                Align::Min,
                &row.name,
                bold(if small { 20. } else { 22. }),
                INK,
            );
            let subtitle = match (active, row.archived) {
                (true, true) => "Open · Archived",
                (true, false) => "Current project",
                (false, true) => "Archived",
                _ => "Open project",
            };
            text(
                ui,
                rect(bounds, left, 40., w, 23.),
                Align::Min,
                subtitle,
                regular(16.),
                if active { ACTION } else { MUTED },
            );
            paint_icon(
                ui,
                open.rect.right_center() - vec2(17., 0.),
                "chevron-right",
                22.,
                ACTION,
            );
            if open.on_hover_text(&row.name).clicked() {
                if active {
                    self.panel = Panel::Model;
                } else {
                    chosen = Some(row.clone());
                }
            }
            if !active {
                let window = hit(
                    ui,
                    ("new window", &row.root),
                    rect(bounds, width - end - window_width, 15., 44., 46.),
                    "Open in new window",
                );
                surface(ui, &window, false);
                paint_icon(ui, window.rect.center(), "external-link", 22., ACTION);
                if window.on_hover_text("Open in new window").clicked() {
                    new_window = Some(row.id.clone());
                }
            }
            let label = if row.archived { "Unarchive" } else { "Archive" };
            let r = hit(
                ui,
                ("archive project", &row.root),
                rect(bounds, width - end + 2., 15., end - 14., 46.),
                label,
            );
            surface(ui, &r, false);
            paint_icon(
                ui,
                if small {
                    r.rect.center()
                } else {
                    r.rect.left_center() + vec2(23., 0.)
                },
                if row.archived {
                    "archive-restore"
                } else {
                    "archive"
                },
                22.,
                MUTED,
            );
            if !small {
                text(
                    ui,
                    rect(r.rect, 43., 0., r.rect.width() - 47., 46.),
                    Align::Min,
                    label,
                    regular(18.),
                    INK,
                );
            }
            if r.on_hover_text(if row.archived {
                "Restore to recent projects"
            } else {
                "Archive · Keep all project files"
            })
            .clicked()
            {
                archive = Some(row.clone());
            }
        }
        if count == 0 {
            ui.add_space(14.);
            ui.label(
                RichText::new(if query.is_empty() {
                    "All projects are archived."
                } else {
                    "No matching projects."
                })
                .color(MUTED),
            );
        }
        if let Some(row) = chosen {
            self.open_listed(row, false);
        }
        if let Some(id) = new_window {
            self.open_window(&id);
        }
        if let Some(row) = archive {
            self.submit(
                if row.archived {
                    "Restore archived project"
                } else {
                    "Archive project"
                },
                Box::new(move |_| {
                    let lib = Library::open(&data_dir()?.join("library.sqlite3"))?;
                    lib.set_listed_archived(&row, !row.archived)?;
                    recent(if row.archived {
                        "Project restored to the list"
                    } else {
                        "Project archived"
                    })
                }),
            );
        }
    }

    fn project_actions(&mut self, ui: &mut Ui, current: Option<&View>) {
        if let Some(v) = current.filter(|v| !v.readonly) {
            let width = ui.available_width();
            let frame = egui::Frame::NONE
                .fill(PAPER)
                .inner_margin(19)
                .stroke(egui::Stroke::new(1.25, crate::skin::LINE))
                .corner_radius(13);
            frame.show(ui, |ui| {
                ui.set_width(width - 41.);
                ui.label(strong(
                    if v.recovered {
                        "Recovered copy"
                    } else {
                        "Current project"
                    },
                    27.,
                ));
                if v.recovered {
                    ui.label(
                        RichText::new("This copy shares your filament library and keeps its own export history.")
                            .color(MUTED),
                    );
                    if ui.button("Import missing filaments")
                        .on_hover_text("Add spools found only in this backup. Use Restore color in Colors & trays to put them on the shelf. Existing spools and tray plans stay unchanged.")
                        .clicked() {
                        self.act("Import missing spools from backup", |b| {
                            let count = b.materials().import_missing(&b.lib)?;
                            Ok(if count == 0 {
                                note("All spools in this backup are already in your library")
                            } else {
                                note(format!("Imported {count} missing spools. Use Restore color in Filaments → Colors & trays."))
                            })
                        });
                    }
                }
                ui.add_space(2.);
                ui.label(RichText::new("Project name").color(MUTED));
                self.manage_project(ui, v);
            });
        }
        self.recovery_list(ui);
    }

    fn manage_project(&mut self, ui: &mut Ui, current: &View) {
        let width = ui.available_width();
        let stacked = width < 360.;
        let (bounds, _) = ui.allocate_exact_size(
            vec2(width, if stacked { 106. } else { 49. }),
            Sense::hover(),
        );
        let can_name = width - if stacked { 2. } else { 146. };
        let name = rect(bounds, 1., 1., can_name, 47.);
        let mut field_ui = zone(ui, "project name", name.expand(1.));
        let edit = field_ui.put(
            name,
            line(&mut self.projects.name, can_name)
                .char_limit(240)
                .hint_text("Project name")
                .margin(egui::Margin::symmetric(12, 0)),
        );
        let rw = if stacked { width } else { 134. };
        let mut rename = zone(
            ui,
            "rename",
            rect(bounds, width - rw, if stacked { 58. } else { 1. }, rw, 48.),
        );
        let changed =
            self.projects.name.trim() != current.name && !self.projects.name.trim().is_empty();
        if !changed {
            rename.disable();
        }
        let save = action(&mut rename, "Rename", "pencil", rw, 47., true).clicked()
            || edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if save && changed {
            let name = self.projects.name.clone();
            let base = self.defaults.directory();
            self.act("Rename project", move |b| {
                managed::rename(b, &base?, &name)?;
                let mut reply = recent("Project renamed")?;
                reply.destination = Some(Panel::Projects);
                Ok(reply)
            });
        }
        ui.add_space(5.);
        ui.separator();
        ui.add_space(3.);
        ui.collapsing("Duplicate a checkpoint", |ui| {
            ui.label("Copy all plates from");
            let (field, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 47.), Sense::hover());
            self.projects
                .checkpoint
                .picker(ui, field, None, Some(current));
            ui.label("New project name");
            ui.add(line(&mut self.projects.copy_name, ui.available_width()).char_limit(240));
            if action(
                ui,
                "Create independent copy",
                "copy",
                ui.available_width(),
                46.,
                true,
            )
            .clicked()
            {
                let revision = self.projects.checkpoint.value().to_owned();
                let name = self.projects.copy_name.clone();
                let base = self.defaults.directory();
                self.act("Duplicate project", move |b| {
                    managed::duplicate(&b.project, &base?, &name, &revision, &data_dir()?)?;
                    recent("Copy added to Projects")
                });
            }
        });
        if action(
            ui,
            "Back up project and library",
            "archive",
            width,
            46.,
            false,
        )
        .clicked()
        {
            self.act("Back up project", |b| {
                let root = data_dir()?.join("backups");
                let title = backup_title(b.project.name(), &crate::discovery::today());
                let to = managed::target(&root, &title, None)?;
                b.lib
                    .backup_with_materials(&b.project, &to.path, b.materials().lib)?;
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
                "Restore creates a separate copy with its own export history. Your current filament library stays in place.",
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
                ui.available_width(),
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
            self.submit(
                "Restore project backup",
                Box::new(move |b| {
                    let name = label(&path);
                    let prefix = &name[..name.floor_char_boundary(210)];
                    let to = managed::target(&base?, &format!("{prefix} recovered"), None)?;
                    layerwork_storage::restore(&path, &to.path)?;
                    *b = Some(open_recovery(&to.path, &data_dir()?)?);
                    recent("Recovered a separate copy. Your filament library is unchanged.")
                }),
            );
        }
        let mut chosen = None;
        for recovery in &self.projects.restored {
            let active = self
                .view
                .as_ref()
                .is_some_and(|v| v.root == recovery.folder.join("project"));
            if action(
                ui,
                &recovery.name,
                if active { "check" } else { "folder-open" },
                ui.available_width(),
                45.,
                active,
            )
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
                self.submit(
                    "Open recovered project",
                    Box::new(move |b| {
                        *b = Some(open_recovery(&folder, &data_dir()?)?);
                        recent("")
                    }),
                );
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
        self.act(
            if commit.is_some() {
                "Commit and switch branch"
            } else {
                "Switch branch"
            },
            move |b| {
                if let Some(message) = commit {
                    b.commit(&message)?;
                }
                b.switch_branch(&branch)?;
                Ok(note("Branch opened"))
            },
        );
    }
}
