//! Native editor. One worker owns the project and serializes disk operations.
mod assist;
mod cad;
mod catalog;
mod checkpoints;
mod colors;
mod concepts;
mod create;
mod diagnostics;
mod filaments;
mod help;
mod integrations;
mod knowledge;
mod logs;
mod media;
mod modeling;
mod navigation;
mod picker;
mod preferences;
mod printers;
use navigation::{line, ReturnFocus};
mod projects;
mod repairs;
mod research;
mod revisions;
mod settings;
mod studio;
mod support;
mod verification;
mod widgets;
#[cfg(test)]
mod workflow;
mod workspace;
use crate::review::Review;
use crate::viewport::{Camera, Object};
use crate::workbench::{data_dir, printer_name, Bench, Design, Filament};
use anyhow::{anyhow, Context, Result};
use eframe::egui::{self, Color32, RichText};
use layerwork_domain::{PinRecipe, Printer, Proposal, Shape};
use layerwork_studio::Slicer;
use revisions::{Comparison, Preview};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{mpsc, Arc},
    thread,
};
use studio::{ExportTarget, Handoff};

use crate::skin::{ACTION, INK};
type Slots = BTreeMap<String, Option<u8>>;
type Job = Box<dyn FnOnce(&mut Option<Bench>) -> Result<Notice> + Send>;
#[derive(Default)]
struct Notice {
    saved_edit: Option<checkpoints::Saved>,
    branch_review: Option<Box<workspace::BranchReview>>,
    standalone_stock: Option<Arc<filaments::Stock>>,
    assistant: Option<assist::Update>,
    destination: Option<Panel>,
    added: Option<String>,
    selection: Option<String>,
    show_studio: bool,
    preserve_handoff: bool,
    exported: Option<studio::Published>,
    completed_export: Option<ExportTarget>,
    saved: Option<filaments::Saved>,
    copy_source: Option<projects::checkpoint::Source>,
    recent: Option<projects::Listing>,
    past: Option<workspace::Past>,
    preview: Option<Preview>,
    comparison: Option<Comparison>,
    text: String,
    handoff: Option<Handoff>,
}
fn note(text: impl Into<String>) -> Notice {
    Notice {
        text: text.into(),
        ..Default::default()
    }
}
struct View {
    reopened: Vec<String>,
    base: crate::review::Base,
    recovery: Vec<String>,
    can_undo: bool,
    can_redo: bool,
    readonly: bool,
    project_id: String,
    root: PathBuf,
    recovered: bool,
    observations: Vec<layerwork_storage::TestObservation>,
    name: String,
    branch: String,
    head: String,
    dirty: bool,
    branches: Vec<String>,
    tags: Vec<String>,
    history: Vec<layerwork_storage::Checkpoint>,
    graph: Vec<layerwork_storage::HistoryNode>,
    design: Design,
    objects: Vec<Object>,
    stock: filaments::Stock,
    exports: Vec<studio::Entry>,
    fit: Vec<String>,
}
impl View {
    fn read(b: &Bench) -> Result<Self> {
        let (objects, fit) = revisions::checked_objects(&b.design)?;
        Ok(Self {
            reopened: b.reopened.clone(),
            base: b.base()?,
            project_id: b.project.id().to_owned(),
            root: b.project.root().to_owned(),
            recovered: projects::managed::is_recovery(b),
            recovery: b.recovery.clone(),
            can_undo: b.edits.can_undo(),
            can_redo: b.edits.can_redo(),
            readonly: b.writable().is_err(),
            observations: b.project.tests("HEAD")?,
            name: b.project.name().into(),
            branch: b.project.branch()?,
            head: b.project.head()?,
            dirty: b.project.draft()?.is_some(),
            branches: b.project.branches()?,
            tags: b.project.tags()?,
            history: b.project.timeline("HEAD")?,
            graph: b.project.history_graph()?,
            design: b.design.clone(),
            objects,
            stock: filaments::Stock::read(b)?,
            exports: b
                .lib
                .exports(b.project.id())?
                .into_iter()
                .map(studio::Entry::from)
                .collect(),
            fit,
        })
    }
}
type Reply = (Result<Notice>, Result<Option<Arc<View>>>);
#[derive(PartialEq, Eq, Clone, Copy, Hash)]
enum Panel {
    Assistant,
    Catalog,
    Projects,
    Create,
    Settings,
    Printers,
    Model,
    Materials,
    History,
    Studio,
}
#[derive(Clone, Copy)]
enum Pick {
    AiPhoto,
    AiVideo,
    Photo,
    Label,
    ModelFile,
    ProjectLocation,
    Studio(Slicer),
    StudioDefault(Slicer),
}
type PickerReply = Result<(Pick, Vec<String>)>;
pub enum Launch {
    Path(PathBuf),
    Project(String),
}

struct App {
    cad: Option<cad::Editor>,
    concept: Option<crate::document::Concept>,
    exploded: bool,
    knowledge: knowledge::Browser,
    direct_edit: bool,
    saved_edit: Option<checkpoints::Saved>,
    recovery_notice: Option<String>,
    rail_collapsed: bool,
    panes: workspace::Panes,
    log: diagnostics::Log,
    logs: Option<logs::Viewer>,
    log_check: std::time::Instant,
    active_job: diagnostics::Trace,
    research: research::Research,
    tutorial: help::Tutorial,
    setup: create::Setup,
    defaults: preferences::Defaults,
    settings: preferences::Defaults,
    settings_section: settings::Section,
    printer_editor: printers::Editor,
    locations: BTreeMap<Slicer, studio::Location>,
    settings_slicer: Slicer,
    integrations: integrations::Integrations,
    verification: verification::Verification,
    support: support::Support,
    manage_account: bool,
    assistant: assist::Assistant,
    catalog: catalog::Search,
    projects: projects::Projects,
    tools: modeling::Tools,
    logo: egui::TextureHandle,
    outcome: String,
    notes: String,
    photo: String,
    picker: Option<mpsc::Receiver<PickerReply>>,
    tx: mpsc::SyncSender<Job>,
    rx: mpsc::Receiver<Reply>,
    busy: bool,
    view: Option<Arc<View>>,
    standalone_stock: Option<Arc<filaments::Stock>>,
    status: String,
    error: bool,
    last_status: String,
    hide_at: f64,
    return_panel: Panel,
    return_focus: ReturnFocus,
    studio_revision: String,
    last_export: Option<ExportTarget>,
    export_target: Option<ExportTarget>,
    panel: Panel,
    model_state: workspace::State,
    camera: Camera,
    selected: usize,
    ref_name: String,
    revision: projects::checkpoint::Choice,
    message: String,
    filaments: filaments::Editor,
    color_edit: Option<colors::Editor>,
    handoff: Option<Handoff>,
    export_gate: Option<Arc<crate::workbench::ExportGate>>,
    preview: Option<Preview>,
    comparison: Option<Comparison>,
    cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    recipe: Option<(String, PinRecipe)>,
}
impl App {
    fn new(ctx: &egui::Context, path: Option<Launch>) -> Self {
        crate::skin::install(ctx);
        let (tx, jobs) = mpsc::sync_channel::<Job>(1);
        let (out, rx) = mpsc::channel();
        let repaint = ctx.clone();
        thread::spawn(move || {
            let mut bench = None;
            while let Ok(job) = jobs.recv() {
                let result = job(&mut bench);
                let view = bench
                    .as_ref()
                    .map(View::read)
                    .transpose()
                    .map(|v| v.map(Arc::new));
                if out.send((result, view)).is_err() {
                    break;
                }
                repaint.request_repaint();
            }
        });
        let icon =
            eframe::icon_data::from_png_bytes(include_bytes!("../../../packaging/layerwork.png"))
                .expect("embedded logo");
        let logo = ctx.load_texture(
            "Layerwork logo",
            egui::ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            ),
            Default::default(),
        );
        let (defaults, load_error) = match preferences::Defaults::load() {
            Ok(saved) => (saved, None),
            Err(error) => (preferences::Defaults::default(), Some(error)),
        };
        let locations = Slicer::ALL
            .into_iter()
            .map(|s| (s, studio::Location::load(s)))
            .collect();
        let mut app = Self {
            cad: None,
            concept: None,
            exploded: false,
            knowledge: Default::default(),
            direct_edit: false,
            saved_edit: None,
            recovery_notice: None,
            rail_collapsed: defaults.sidebar_collapsed,
            panes: Default::default(),
            log: data_dir()
                .map(|root| diagnostics::Log::new(root.join("debug-logs")))
                .unwrap_or_default(),
            active_job: Default::default(),
            logs: None,
            log_check: std::time::Instant::now(),
            research: Default::default(),
            tutorial: Default::default(),
            setup: create::Setup::new(defaults.printer),
            settings: defaults.clone(),
            settings_section: settings::Section::General,
            printer_editor: Default::default(),
            manage_account: false,
            defaults,
            assistant: Default::default(),
            catalog: Default::default(),
            projects: Default::default(),
            tools: Default::default(),
            logo,
            outcome: "inconclusive".into(),
            notes: String::new(),
            photo: String::new(),
            picker: None,
            tx,
            rx,
            busy: false,
            view: None,
            standalone_stock: None,
            status: String::new(),
            error: false,
            last_status: String::new(),
            hide_at: 0.,
            return_panel: Panel::Model,
            return_focus: ReturnFocus::None,
            studio_revision: "HEAD".into(),
            last_export: ExportTarget::load(),
            export_target: None,
            panel: Panel::Model,
            model_state: Default::default(),
            camera: Camera::default(),
            selected: 0,
            ref_name: String::new(),
            revision: Default::default(),
            message: String::new(),
            filaments: filaments::Editor::default(),
            color_edit: None,
            locations,
            settings_slicer: Slicer::BambuStudio,
            integrations: Default::default(),
            verification: Default::default(),
            support: Default::default(),
            handoff: None,
            export_gate: None,
            preview: None,
            comparison: None,
            cancel: None,
            recipe: None,
        };
        app.assistant.log = app.log.clone();
        app.assistant.load_provider();
        if let Some(error) = load_error {
            app.log.start("Load settings").failed(&error);
            app.error = true;
            app.status = format!("Could not read settings. {error}");
        }
        if let Some(path) = path {
            app.open(path);
        } else {
            let restore = app.defaults.restore_last_project;
            app.submit(
                "Load project library",
                Box::new(move |bench| {
                    if restore {
                        projects::startup(bench)
                    } else {
                        projects::landing("")
                    }
                }),
            );
        }
        app
    }
    fn pick(&mut self, ctx: &egui::Context, kind: Pick) {
        let trace = self.log.start(match kind {
            Pick::ProjectLocation => "Choose project location",
            Pick::AiPhoto => "Select assistant photo",
            Pick::AiVideo => "Select assistant video",
            Pick::Photo => "Select test photo",
            Pick::Label => "Select label photo",
            Pick::ModelFile => "Select model file",
            Pick::Studio(_) | Pick::StudioDefault(_) => "Locate Studio",
        });
        if self.picker.is_some() {
            trace.blocked("A file picker is already open");
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.picker = Some(rx);
        let ctx = ctx.clone();
        thread::spawn(move || {
            let result = picker::choose(kind).map(|paths| (kind, paths));
            match &result {
                Ok((_, paths)) if paths.is_empty() => trace.cancel("No file selected"),
                Ok((_, paths)) if paths.len() > 1 => trace.succeed("Files selected"),
                Ok(_) => trace.succeed("File selected"),
                Err(error) => trace.failed(error),
            }
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    fn submit(&mut self, action: impl Into<diagnostics::Action>, job: Job) {
        let trace = self.log.begin(action);
        if self.busy {
            trace.blocked("Another project operation is running");
        } else if self.tx.try_send(job).is_ok() {
            self.active_job = trace;
            self.busy = true;
        } else {
            trace.blocked("The project worker is unavailable");
            self.status = "The project worker is unavailable. Restart Layerwork.".into();
            self.error = true;
        }
    }
    fn act(
        &mut self,
        action: impl Into<diagnostics::Action>,
        op: impl FnOnce(&mut Bench) -> Result<Notice> + Send + 'static,
    ) {
        // Snapshot the saved value before queueing a job. All steps of an
        // assistant proposal use one allowance, including repeated joins.
        let budget = self.defaults.solid_budget();
        self.submit(
            action,
            Box::new(move |b| {
                let bench = b.as_mut().context("Open a project")?;
                bench.solid_budget = budget;
                op(bench)
            }),
        )
    }
    fn open(&mut self, path: Launch) {
        self.submit(
            "Open project",
            Box::new(move |b| {
                let data = data_dir()?;
                let bench = match path {
                    Launch::Path(path) => Bench::open(&path, &data)?,
                    Launch::Project(id) => {
                        // Resolve this window's selection again under the editor lock.
                        // A stale library row cannot silently open a replacement folder.
                        let row = layerwork_storage::Library::open(&data.join("library.sqlite3"))?
                            .recent_projects()?
                            .into_iter()
                            .find(|row| row.id == id)
                            .context("Project no longer listed. Refresh Projects.")?;
                        Bench::from_project(layerwork_storage::Project::open_listed(&row)?, &data)?
                    }
                };
                *b = Some(projects::with_inventory(bench, &data)?);
                projects::recent("")
            }),
        );
    }
    /// A managed folder may have moved since the user last saw the list.
    /// Verify its identity while holding the project lock and before indexing
    /// anything. A failed selection leaves the current editor untouched.
    fn open_listed(&mut self, row: layerwork_storage::ProjectRecord, show_studio: bool) {
        self.submit(
            "Open listed project",
            Box::new(move |b| {
                let project = layerwork_storage::Project::open_listed(&row)?;
                let data = data_dir()?;
                *b = Some(projects::with_inventory(
                    Bench::from_project(project, &data)?,
                    &data,
                )?);
                Ok(Notice {
                    show_studio,
                    ..projects::recent("Project opened")?
                })
            }),
        );
    }
    fn collect(&mut self, ctx: &egui::Context) {
        if let Some(result) = self.picker.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.picker = None;
            match result {
                Ok((kind, paths)) => {
                    if let Some(path) = paths.first() {
                        match kind {
                            Pick::ProjectLocation => self.settings.directory.clone_from(path),
                            Pick::AiVideo => self.inspect_clip(ctx, path.into()),
                            Pick::AiPhoto => self.attach_photos(ctx, paths),
                            Pick::ModelFile => self.catalog.choose_files(paths),
                            Pick::Photo => self.photo = path.clone(),
                            Pick::Label => self.filaments.labels.push(path.into()),
                            Pick::Studio(s) => {
                                self.locations.get_mut(&s).unwrap().session.clone_from(path)
                            }
                            Pick::StudioDefault(s) => {
                                self.locations.get_mut(&s).unwrap().draft.clone_from(path)
                            }
                        }
                    }
                }
                Err(e) => {
                    self.error = true;
                    self.status = format!("{e:#}");
                }
            }
        }

        if self.busy {
            let (result, view) = match self.rx.try_recv() {
                Ok(reply) => reply,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.active_job
                        .blocked("The project worker stopped before returning a result");
                    self.busy = false;
                    self.error = true;
                    self.status = "The project worker stopped. Restart Layerwork.".into();
                    return;
                }
            };
            let trace = std::mem::take(&mut self.active_job);
            self.busy = false;
            if self.export_gate.take().is_some_and(|g| g.cancelled()) {
                trace.cancel("Export canceled before writing the 3MF");
                self.status =
                    "Export canceled before saving. Your plate selection is still available."
                        .into();
                self.error = false;
                return;
            }
            if self
                .cancel
                .take()
                .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
            {
                trace.cancel("Canceled before applying any changes");
                self.status = "Canceled".into();
                self.error = false;
                return;
            }
            match view {
                Ok(v) => {
                    let project_changed = match (&self.view, &v) {
                        (Some(a), Some(b)) => a.project_id != b.project_id || a.root != b.root,
                        (None, None) => false,
                        _ => true,
                    };
                    let switched =
                        matches!((&self.view, &v), (Some(a), Some(b)) if a.branch != b.branch);
                    if project_changed || switched {
                        self.saved_edit = None;
                        self.direct_edit = false;
                        self.cad = None;
                        self.concept = None;
                        if project_changed {
                            self.recovery_notice = v
                                .as_ref()
                                .filter(|view| !view.reopened.is_empty())
                                .map(|view| {
                                    format!(
                                        "{} · {}\n{}",
                                        view.name,
                                        view.branch,
                                        view.reopened.join("\n")
                                    )
                                });
                            self.research = Default::default();
                            self.knowledge = Default::default();
                            self.assistant.reset_project();
                        } else if let Some(after) = &v {
                            self.assistant.branch_changed(after);
                        }
                        self.setup = create::Setup::new(self.defaults.printer);
                        self.picker = None;
                        self.preview = None;
                        self.comparison = None;
                        self.handoff = None;
                        self.standalone_stock = None;
                        self.color_edit = None;
                        if !matches!(&result, Ok(n) if n.destination==Some(Panel::Catalog)) {
                            self.catalog = Default::default();
                        }
                        self.model_state = Default::default();
                        self.selected = v
                            .as_deref()
                            .map_or(0, |view| workspace::initial(&view.design));
                        self.revision = Default::default();
                        self.studio_revision = "HEAD".into();
                        self.return_panel = Panel::Model;
                        self.return_focus = ReturnFocus::None;
                        self.camera.fit_parts();
                        self.notes.clear();
                        self.photo.clear();
                        self.message.clear();
                        self.ref_name.clear();
                        if project_changed || self.panel != Panel::Assistant {
                            self.panel = Panel::Model;
                        }
                        if let Some(view) = &v {
                            self.projects.reset(&view.name);
                        }
                    }
                    if let Some(view) = &v {
                        self.tools.sync(&view.design);
                    }
                    if let (Some(before), Some(after)) = (&self.view, &v) {
                        if before.design.plate() != after.design.plate() {
                            self.selected = workspace::initial(&after.design);
                            self.camera.fit_parts();
                        }
                        if before.base != after.base {
                            self.model_state.past = None;
                            self.model_state.added = None;
                            let navigated = before.base.plate != after.base.plate
                                && before.base.same_revision(&after.base);
                            if !navigated && !switched && !project_changed {
                                self.assistant.invalidate();
                            }
                        }
                    }
                    self.view = v;
                }
                Err(e) => {
                    match &result {
                        Ok(_) => trace
                            .succeed("Operation completed but the project could not be refreshed"),
                        Err(error) => trace.failed(error),
                    }
                    self.error = true;
                    self.assistant.reset_project();
                    self.knowledge = Default::default();
                    self.saved_edit = None;
                    self.direct_edit = false;
                    self.preview = None;
                    self.comparison = None;
                    self.handoff = None;
                    self.view = None;
                    self.submit(trace.step("Reload project after operation"), Box::new(move|b| {
                        *b=None;
                        Err(e.context("Could not read the updated project. Check the library and reopen the project."))
                    }));
                    return;
                }
            }
            match result {
                Ok(mut n) => {
                    if let Some(preview) = n.preview.as_mut() {
                        preview.trace.get_or_insert_with(|| trace.clone());
                        trace.succeed(if preview.errors.is_empty() {
                            "Preview ready for review"
                        } else {
                            "Preview ready with fit problems that must be resolved before export"
                        });
                    } else {
                        trace.succeed("Completed");
                    }
                    self.error = false;
                    if let Some(review) = n.branch_review {
                        self.panel = if review.assisted() {
                            Panel::Assistant
                        } else {
                            Panel::Model
                        };
                        self.model_state.branch_review = Some(review);
                        self.model_state.dialog = None;
                        self.model_state.past = None;
                    }
                    if let Some(stock) = n.standalone_stock {
                        self.standalone_stock = Some(stock);
                    }
                    if let Some(saved) = n.saved {
                        self.filaments.saved(saved);
                    }
                    if let Some(source) = n.copy_source {
                        self.setup.choose_source(Some(source));
                    }
                    if n.text == "Observation saved" {
                        self.notes.clear();
                        self.photo.clear();
                    }
                    if let Some(recent) = n.recent {
                        self.projects.update(recent);
                    }
                    if n.text == "Project renamed" {
                        if let Some(v) = &self.view {
                            self.projects.reset(&v.name);
                        }
                    }
                    if n.text.starts_with("Committed ") {
                        self.message.clear();
                    }
                    if let Some(panel) = n.destination {
                        self.panel = panel;
                    }
                    if n.show_studio {
                        self.open_studio();
                    }
                    self.status = n.text;
                    if !n.preserve_handoff {
                        self.handoff = n.handoff;
                    }
                    if let (Some(h), Some(receipt)) = (&mut self.handoff, n.exported) {
                        h.published(receipt);
                    }
                    if let Some(target) = n.completed_export {
                        self.exported_to(target);
                    }
                    self.recipe = None;
                    self.preview = n.preview;
                    self.comparison = n.comparison;
                    if let (Some(id), Some(v)) = (n.selection, &self.view) {
                        if let Some(index) = v.objects.iter().position(|o| o.id == id) {
                            self.selected = index;
                        }
                    }
                    if let (Some(id), Some(v)) = (n.added, &self.view) {
                        self.catalog.plate = None;
                        if let Some(index) = v.objects.iter().position(|obj| obj.id == id) {
                            self.selected = index;
                            self.camera.fit(v.objects.get(index));
                            self.model_state.added = Some(workspace::ImportNotice {
                                id,
                                label: format!(
                                    "{} added to Plate {}",
                                    v.objects[index].name,
                                    v.design.plate()
                                ),
                                until: None,
                            });
                        }
                    }
                    if let Some(past) = n.past {
                        if let Some(v) = &self.view {
                            self.revision = projects::checkpoint::Choice::at(&past.rev, v);
                        }
                        self.selected = workspace::initial(&past.design);
                        self.model_state.past = Some(past);
                        self.model_state.dialog = None;
                        self.model_state.expanded = true;
                        self.camera.fit_parts();
                        self.color_edit = None;
                    }
                    if let Some(preview) = &mut self.preview {
                        self.catalog = Default::default();
                        self.panel = if preview.assisted {
                            Panel::Assistant
                        } else {
                            Panel::Model
                        };
                        self.model_state.past = None;
                        self.model_state.dialog = None;
                        if let Some(v) = &self.view {
                            preview.previous_part = v
                                .objects
                                .get(self.selected)
                                .filter(|old| !preview.objects.iter().any(|part| part.id == old.id))
                                .map(|o| o.id.clone());
                            let design = preview.design();
                            if let Some(index) = preview
                                .added()
                                .and_then(|id| preview.objects.iter().position(|o| o.id == id))
                            {
                                self.selected = index;
                                self.camera.fit(preview.objects.get(index));
                            } else if design.plate() != v.design.plate()
                                || design.scene.parts.len() != v.design.scene.parts.len()
                            {
                                self.selected = workspace::initial(design);
                                self.camera.fit_parts();
                            }
                        }
                    }
                    if n.saved_edit.is_some() {
                        self.saved_edit = n.saved_edit;
                    }
                    if let Some(update) = n.assistant {
                        self.assistant_update(ctx, update, trace);
                    }
                }
                Err(e) => {
                    trace.failed(&e);
                    self.error = true;
                    self.status = format!("{e:#}");
                }
            }
        }
    }
    fn inspector(&mut self, ui: &mut egui::Ui, v: &View) {
        if self.preview.is_some() {
            self.review_ui(ui);
            return;
        }
        if self.edit_colors(ui, v) {
            return;
        }
        self.color_strip(ui, v);
        ui.heading("Part details");
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(v.can_undo, egui::Button::new("Undo"))
                .clicked()
            {
                self.act("Undo edit", |b| {
                    b.undo()?;
                    Ok(note("Edit undone"))
                });
            }
            if ui
                .add_enabled(v.can_redo, egui::Button::new("Redo"))
                .clicked()
            {
                self.act("Redo edit", |b| {
                    b.redo()?;
                    Ok(note("Edit restored"))
                });
            }
        });
        if let Some(part) = v.design.scene.parts.get(self.selected) {
            if let Some(obj) = v.objects.get(self.selected) {
                let [x, y, z] = std::array::from_fn(|i| obj.bounds[1][i] - obj.bounds[0][i]);
                ui.label(format!("{}   ·   {x:.1} × {y:.1} × {z:.1} mm", part.name));
                self.color_summary(ui, v, part);
            }
            if let Shape::Pin(original) = part.shape {
                if self.recipe.as_ref().is_none_or(|(id, _)| id != &part.id) {
                    self.recipe = Some((
                        part.id.clone(),
                        original.scaled_dimensions(part.placement.scale),
                    ));
                }
                let pin = &mut self.recipe.as_mut().unwrap().1;
                ui.horizontal_wrapped(|ui| {
                    ui.label("Shank Ø");
                    ui.add(
                        egui::DragValue::new(&mut pin.shank_mm)
                            .speed(0.05)
                            .suffix(" mm"),
                    );
                    ui.label("Head Ø");
                    ui.add(
                        egui::DragValue::new(&mut pin.head_mm)
                            .speed(0.1)
                            .suffix(" mm"),
                    );
                });
                ui.collapsing("Lip and slot", |ui| {
                    ui.add(
                        egui::DragValue::new(&mut pin.lip_mm)
                            .speed(0.05)
                            .prefix("Lip ")
                            .suffix(" mm"),
                    );
                    ui.add(
                        egui::DragValue::new(&mut pin.slot_mm)
                            .speed(0.05)
                            .prefix("Slot ")
                            .suffix(" mm"),
                    );
                });
                let recipe = pin.scaled_dimensions(part.placement.scale.recip());
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Preview pin edit").clicked() {
                        let id = part.id.clone();
                        self.stage("Preview pin dimensions", move |b| {
                            let mut d = b.design.clone();
                            Proposal::edit_pin(&d.scene, &id, recipe)
                                .map_err(anyhow::Error::msg)?
                                .apply(&mut d.scene)
                                .map_err(anyhow::Error::msg)?;
                            Review::new(b, "Edit pin dimensions", d)
                        });
                    }
                    if ui.button("Preview five-pin plate").clicked() {
                        self.five_pin_preview(&part.id);
                    }
                });
            }
        }
        if let Some(part) = v.design.scene.parts.get(self.selected) {
            ui.collapsing("Record physical test", |ui| {
                for test in v.observations.iter().filter(|t| t.part_id == part.id) {
                    ui.strong(format!("{} · {}", test.outcome, test.recorded_at));
                    if test.photo_sha256.is_some() {
                        ui.label("Photo attached");
                    }
                    ui.label(&test.notes);
                }
                if v.dirty {
                    ui.label("Commit the draft to record a result against this version.");
                    return;
                }
                ui.label(format!("{} · {}", part.name, &v.head[..8]));
                egui::ComboBox::from_label("Outcome")
                    .selected_text(&self.outcome)
                    .show_ui(ui, |ui| {
                        for value in ["success", "failure", "inconclusive"] {
                            ui.selectable_value(&mut self.outcome, value.to_owned(), value);
                        }
                    });
                ui.label("Observation");
                ui.text_edit_multiline(&mut self.notes);
                field(ui, "Photo (optional)", &mut self.photo);
                if ui.button("Choose photo…").clicked() {
                    self.pick(ui.ctx(), Pick::Photo);
                }
                if primary(ui, "Save observation") {
                    let rev = v.head.clone();
                    let id = part.id.clone();
                    let outcome = self.outcome.clone();
                    let notes = self.notes.clone();
                    let photo = self.photo.trim().to_owned();
                    self.act("Record physical test", move |b| {
                        b.project.record_test(
                            &rev,
                            &id,
                            &outcome,
                            &notes,
                            (!photo.is_empty()).then(|| Path::new(&photo)),
                        )?;
                        Ok(note("Observation saved"))
                    });
                }
            });
        }
        self.operations(ui, v);
        if let Some(part) = v.design.scene.parts.get(self.selected) {
            if let Some(src) = v.design.source(&part.id) {
                ui.collapsing("Source and conversion", |ui| {
                    ui.label(&src.file_name);
                    for field in [
                        &src.author,
                        &src.url,
                        &src.license,
                        &src.restrictions,
                        &src.retrieved,
                    ]
                    .into_iter()
                    .filter(|f| !f.is_empty())
                    {
                        ui.label(field);
                    }
                    for warning in &src.warnings {
                        ui.label(warning);
                    }
                });
            }
        }
    }
}
fn card(ui: &mut egui::Ui, width: f32, contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(crate::skin::PAPER)
        .stroke(egui::Stroke::new(1., crate::skin::LINE))
        .corner_radius(5)
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_width((width - 26.).max(1.));
            ui.vertical(contents);
        });
}
fn field(ui: &mut egui::Ui, label: &str, text: &mut String) {
    ui.label(label);
    ui.add(line(text, ui.available_width().min(540.)));
}
fn primary(ui: &mut egui::Ui, label: &str) -> bool {
    ui.add(egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(ACTION))
        .clicked()
}
fn slot_label(slot: Option<u8>) -> String {
    slot.map(|n| format!("Tray A{n}"))
        .unwrap_or_else(|| "External spool".into())
}
fn printer_picker(ui: &mut egui::Ui, p: &mut Printer) {
    egui::ComboBox::from_id_salt("printer")
        .selected_text(printer_name(p))
        .close_behavior(egui::popup::PopupCloseBehavior::CloseOnClickOutside)
        .show_ui(ui, |ui| {
            if let Some(printer) = printer_choices(ui, *p) {
                *p = printer;
            }
        });
}

fn printer_choices(ui: &mut egui::Ui, current: Printer) -> Option<Printer> {
    let mut choice = None;
    for brand in widgets::printer_brands(current) {
        egui::CollapsingHeader::new(brand.label())
            .id_salt((current.brand(), brand))
            .default_open(current.brand() == brand)
            .show(ui, |ui| {
                for v in Printer::ALL.into_iter().filter(|v| v.brand() == brand) {
                    if ui
                        .selectable_label(current == v, printer_name(&v))
                        .clicked()
                    {
                        choice = Some(v);
                        ui.memory_mut(|m| m.close_popup());
                    }
                }
            });
    }
    choice
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.frame(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.assistant.close_reviews(self.preview.as_ref());
    }
}
impl App {
    fn frame(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::WindowFocused(true)))
        }) {
            self.refresh_preferences();
            self.last_export = ExportTarget::load();
        }
        self.refresh_log_status(ctx);
        let identity = self.assistant.identity().map(str::to_owned);
        let remote = self.assistant.local_trace.is_none();
        self.collect(ctx);
        self.poll_slice(ctx);
        self.collect_assistant(ctx);
        self.keys(ctx);
        if !self.tutorial.open {
            self.dropped_model(ctx);
        }
        navigation::adapt(ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(crate::skin::PAPER))
            .show(ctx, |ui| {
                if self.busy {
                    ui.disable();
                }
                self.workspace(ui);
            });
        self.account_dialog(ctx);
        self.assistant.welcome(ctx);
        self.overlays(ctx);
        self.library_scan_overlay(ctx);
        self.log_dialog(ctx);
        self.tutorial.show(ctx);
        self.review_window(ctx);
        self.cad_window(ctx);
        if let Some(message) = self.recovery_notice.clone() {
            egui::Window::new("Resume saved work").collapsible(false).resizable(false).show(ctx, |ui| {
                ui.label(message);
                ui.label("The last consistent state is open. Review the model before making changes.");
                ui.horizontal(|ui| {
                    if ui.button("Continue").clicked() {
                        self.recovery_notice = None;
                    }
                    if ui.button("Project history").clicked() {
                        self.recovery_notice = None;
                        self.panel = Panel::History;
                    }
                });
            });
        }
        if remote
            && self.preview.as_ref().is_some_and(|p| p.assisted)
            && identity.as_deref() != self.assistant.identity()
        {
            if let Some(trace) = self
                .preview
                .as_ref()
                .and_then(|preview| preview.trace.as_ref())
            {
                trace
                    .step("Discard preview")
                    .cancel("The assistant provider or account changed");
            }
            self.preview = None;
            self.status = "Assistant preview cleared after account change".into();
            self.error = false;
        }
    }
}
pub fn run(path: Option<Launch>) -> Result<()> {
    let icon =
        eframe::icon_data::from_png_bytes(include_bytes!("../../../packaging/layerwork.png"))?;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("layerwork")
            .with_icon(icon)
            .with_inner_size([1440., 900.])
            .with_min_inner_size([320., 400.]),
        ..Default::default()
    };
    eframe::run_native(
        "Layerwork",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(&cc.egui_ctx, path)))),
    )
    .map_err(|e| anyhow!("{e}"))
}

// The project store canonicalizes paths. Use a canonical temporary root in
// tests too, including macOS aliases and Windows verbatim drive prefixes.
#[cfg(test)]
fn temporary_root() -> std::io::Result<tempfile::TempDir> {
    tempfile::tempdir_in(std::env::temp_dir().canonicalize()?)
}
