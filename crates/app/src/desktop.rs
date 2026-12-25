//! Native editor. One worker owns the project and serializes disk operations.
mod assist;
mod catalog;
mod colors;
mod filaments;
mod media;
mod modeling;
mod navigation;
use navigation::{line, ReturnFocus};
mod projects;
mod revisions;
mod studio;
use crate::review::Review;
use crate::viewport::{Camera, Object};
use crate::workbench::{data_dir, printer_name, Bench, Design, Filament};
use anyhow::{anyhow, Context, Result};
use eframe::egui::{self, Color32, RichText};
use layerwork_domain::{PinRecipe, Printer, Proposal, Shape};
use revisions::{Comparison, Preview};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{mpsc, Arc},
    thread,
};
use studio::Handoff;

const TEAL: Color32 = Color32::from_rgb(25, 107, 97);
const INK: Color32 = Color32::from_rgb(27, 55, 58);
type Slots = BTreeMap<String, Option<u8>>;
type Job = Box<dyn FnOnce(&mut Option<Bench>) -> Result<Notice> + Send>;
#[derive(Default)]
struct Notice {
    assistant: Option<assist::Update>,
    destination: Option<Panel>,
    show_studio: bool,
    saved: Option<filaments::Saved>,
    recent: Option<Vec<layerwork_storage::ProjectRecord>>,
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
    base: crate::review::Base,
    recovery: Vec<String>,
    can_undo: bool,
    can_redo: bool,
    readonly: bool,
    project_id: String,
    observations: Vec<layerwork_storage::TestObservation>,
    name: String,
    branch: String,
    head: String,
    dirty: bool,
    branches: Vec<String>,
    tags: Vec<String>,
    history: Vec<(String, String)>,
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
            base: b.base()?,
            project_id: b.project.id().to_owned(),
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
            history: b.project.history("HEAD")?,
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
    MaterialTest,
    Project,
    ModelFile,
    Studio,
}
type PickerReply = Result<(Pick, Option<String>)>;
struct App {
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
    status: String,
    error: bool,
    path: String,
    return_panel: Panel,
    return_focus: ReturnFocus,
    studio_revision: String,
    panel: Panel,
    camera: Camera,
    selected: usize,
    model_path: String,
    scale: f64,
    ref_name: String,
    revision: String,
    message: String,
    filaments: filaments::Editor,
    color_edit: Option<colors::Editor>,
    exe: String,
    handoff: Option<Handoff>,
    export_gate: Option<Arc<crate::workbench::ExportGate>>,
    preview: Option<Preview>,
    comparison: Option<Comparison>,
    cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    recipe: Option<(String, PinRecipe)>,
}
impl App {
    fn new(ctx: &egui::Context, path: Option<PathBuf>) -> Self {
        ctx.set_visuals(egui::Visuals::light());
        ctx.style_mut(|s| {
            s.spacing.item_spacing = egui::vec2(9., 8.);
            s.spacing.interact_size = egui::vec2(48., 48.);
            s.visuals.extreme_bg_color = Color32::from_rgb(231, 239, 236);
            s.visuals.widgets.inactive.bg_stroke =
                egui::Stroke::new(1., Color32::from_rgb(186, 204, 198));
            s.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(236, 241, 238);
            s.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(209, 228, 220);
            s.visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1., TEAL);
            s.spacing.button_padding = egui::vec2(9., 6.);
            s.visuals.panel_fill = Color32::from_rgb(247, 249, 246);
            s.visuals.override_text_color = Some(INK);
            s.visuals.selection.bg_fill = Color32::from_rgb(172, 216, 202);
        });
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
        let default = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join("Spice rack");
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
        let mut app = Self {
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
            status: String::new(),
            error: false,
            path: path.clone().unwrap_or(default).display().to_string(),
            return_panel: Panel::Model,
            return_focus: ReturnFocus::None,
            studio_revision: "HEAD".into(),
            panel: Panel::Model,
            camera: Camera::default(),
            selected: 0,
            model_path: String::new(),
            scale: 1.,
            ref_name: String::new(),
            revision: "HEAD".into(),
            message: String::new(),
            filaments: filaments::Editor::default(),
            color_edit: None,
            exe: studio::preferred_executable(),
            handoff: None,
            export_gate: None,
            preview: None,
            comparison: None,
            cancel: None,
            recipe: None,
        };
        if path.is_some() {
            app.open(None);
        } else {
            app.submit(Box::new(|_| projects::recent("")));
        }
        app
    }
    fn pick(&mut self, ctx: &egui::Context, kind: Pick) {
        if self.picker.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.picker = Some(rx);
        let ctx = ctx.clone();
        thread::spawn(move || {
            let mut cmd = std::process::Command::new("zenity");
            cmd.arg("--file-selection");
            match kind {
                Pick::Project => {
                    cmd.args(["--directory", "--title=Choose a project folder"]);
                }
                Pick::ModelFile => {
                    cmd.args([
                        "--file-filter=Models | *.stl *.STL *.3mf *.3MF *.step *.STEP *.stp *.STP",
                        "--title=Import model",
                    ]);
                }
                Pick::AiVideo => {
                    cmd.args([
                        "--title=Choose local video",
                        "--file-filter=Video | *.mp4 *.mov *.mkv *.webm *.avi *.MP4 *.MOV",
                    ]);
                }
                Pick::AiPhoto | Pick::Photo | Pick::Label | Pick::MaterialTest => {
                    cmd.args([
                        "--title=Choose photo",
                        "--file-filter=Photos | *.jpg *.jpeg *.png *.webp *.JPG *.JPEG *.PNG *.WEBP",
                    ]);
                }
                Pick::Studio => {
                    cmd.arg("--title=Locate Bambu Studio");
                }
            }
            let result = cmd
                .output()
                .context("Install zenity to browse, or enter the path in the field")
                .and_then(|o| {
                    if o.status.success() {
                        Ok((
                            kind,
                            Some(
                                String::from_utf8(o.stdout)?
                                    .trim_end_matches('\n')
                                    .to_owned(),
                            ),
                        ))
                    } else if o.status.code() == Some(1) {
                        Ok((kind, None))
                    } else {
                        Err(anyhow!(
                            "File picker unavailable. Enter the path in the field."
                        ))
                    }
                });
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    fn submit(&mut self, job: Job) {
        if !self.busy && self.tx.try_send(job).is_ok() {
            self.busy = true;
        }
    }
    fn act(&mut self, op: impl FnOnce(&mut Bench) -> Result<Notice> + Send + 'static) {
        self.submit(Box::new(move |b| {
            op(b.as_mut().context("Open a project")?)
        }))
    }
    fn open(&mut self, create: Option<bool>) {
        let path = PathBuf::from(self.path.trim());
        self.submit(Box::new(move |b| {
            let data = data_dir()?;
            *b = Some(match create {
                Some(demo) => Bench::create(&path, demo, &data)?,
                None => Bench::open(&path, &data)?,
            });
            projects::recent("Project opened")
        }));
    }
    fn collect(&mut self) {
        if let Some(result) = self.picker.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.picker = None;
            match result {
                Ok((kind, Some(path))) => match kind {
                    Pick::AiVideo => self.assistant.media.clip_path = path,
                    Pick::AiPhoto => self.assistant.media.path = path,
                    Pick::Project => self.path = path,
                    Pick::ModelFile => self.model_path = path,
                    Pick::Photo => self.photo = path,
                    Pick::Label => self.filaments.labels.push(path.into()),
                    Pick::MaterialTest => self.filaments.photo = path,
                    Pick::Studio => self.exe = path,
                },
                Ok((_, None)) => {}
                Err(e) => {
                    self.error = true;
                    self.status = format!("{e:#}");
                }
            }
        }

        if let Ok((result, view)) = self.rx.try_recv() {
            self.busy = false;
            if self.export_gate.take().is_some_and(|g| g.cancelled()) {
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
                self.status = "Canceled".into();
                self.error = false;
                return;
            }
            match view {
                Ok(v) => {
                    let changed = match (&self.view, &v) {
                        (Some(a), Some(b)) => a.project_id != b.project_id || a.branch != b.branch,
                        (None, None) => false,
                        _ => true,
                    };
                    if changed {
                        self.assistant.reset_project();
                        self.picker = None;
                        self.preview = None;
                        self.comparison = None;
                        self.handoff = None;
                        self.filaments = Default::default();
                        self.color_edit = None;
                        self.model_path.clear();
                        self.selected = 0;
                        self.revision = "HEAD".into();
                        self.studio_revision = "HEAD".into();
                        self.return_panel = Panel::Model;
                        self.return_focus = ReturnFocus::None;
                        self.camera = Camera::default();
                        self.notes.clear();
                        self.photo.clear();
                        self.message.clear();
                        self.ref_name.clear();
                        self.panel = Panel::Model;
                        if let Some(view) = &v {
                            self.projects.reset(&view.name);
                        }
                    }
                    if let Some(view) = &v {
                        self.tools.sync(&view.design);
                    }
                    if let (Some(before), Some(after)) = (&self.view, &v) {
                        if before.base != after.base {
                            self.assistant.invalidate();
                        }
                    }
                    self.view = v;
                }
                Err(e) => {
                    self.error = true;
                    self.assistant.reset_project();
                    self.preview = None;
                    self.comparison = None;
                    self.handoff = None;
                    self.view = None;
                    self.submit(Box::new(move|b| {
                        *b=None;
                        Err(e.context("Could not read the updated project. Check the library and reopen the project."))
                    }));
                    return;
                }
            }
            match result {
                Ok(n) => {
                    self.error = false;
                    if let Some(saved) = n.saved {
                        self.filaments.saved(saved);
                    }
                    if n.text == "Observation saved" {
                        self.notes.clear();
                        self.photo.clear();
                    }
                    if let Some(recent) = n.recent {
                        self.projects.recent = recent;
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
                    self.handoff = n.handoff;
                    self.recipe = None;
                    self.preview = n.preview;
                    self.comparison = n.comparison;
                    if self.preview.is_some() {
                        self.panel = Panel::Model;
                    }
                    if let Some(update) = n.assistant {
                        self.assistant_update(update);
                    }
                }
                Err(e) => {
                    self.error = true;
                    self.status = format!("{e:#}");
                }
            }
        }
    }
    fn welcome(&mut self, ui: &mut egui::Ui) {
        ui.add_space(55.);
        ui.heading(RichText::new("Open your workbench").size(32.));
        ui.label("Create a local project or reopen its folder.");
        ui.add_space(15.);
        field(ui, "Project folder", &mut self.path);
        if ui.button("Browse…").clicked() {
            self.pick(ui.ctx(), Pick::Project);
        }
        ui.horizontal_wrapped(|ui| {
            if primary(ui, "Create spice rack") {
                self.open(Some(true));
            }
            if ui.button("Create blank project").clicked() {
                self.open(Some(false));
            }
            if ui.button("Open project").clicked() {
                self.open(None);
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button("Start from a file").clicked() {
                self.catalog.site = None;
                self.start_project(Panel::Catalog);
            }
            if ui.button("Find a model").clicked() {
                self.catalog.site = Some(crate::discovery::Catalog::MakerWorld);
                self.start_project(Panel::Catalog);
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui.button("Start from a description").clicked() {
                self.start_assisted(crate::assistant::Intent::Design);
            }
            if ui.button("Start from a photo").clicked() {
                self.start_assisted(crate::assistant::Intent::Reference);
            }
        });
        ui.separator();
        self.assistant.account_ui(ui);
        self.recent_ui(ui, None);
        self.restore_ui(ui);
    }
    fn model(&mut self, ui: &mut egui::Ui, v: &View) {
        let display = self.preview.as_ref().map_or(&v.design, |p| p.design());
        let bed = display.scene.printer.limit_mm();
        if self.preview.is_some() {
            ui.heading(format!(
                "Preview · plate {} · {}",
                display.plate(),
                printer_name(&display.scene.printer)
            ));
        } else {
            ui.horizontal_wrapped(|ui| {
                if ui.available_width() >= 355. || v.design.count() == 1 {
                    ui.heading("Build plate");
                }
                let mut number = v.design.plate();
                plate_picker(ui, &mut number, v.design.count());
                if number != v.design.plate() {
                    self.act(move |b| {
                        b.design.select(number)?;
                        Ok(note(format!("Plate {number}")))
                    });
                }
                ui.separator();
                let mut p = v.design.scene.printer;
                printer_picker(ui, &mut p);
                if p != v.design.scene.printer {
                    self.act(move |b| {
                        let mut d = b.design.clone();
                        d.scene.printer = p;
                        b.draft(d)?;
                        Ok(note("Printer updated in draft"))
                    });
                }
            });
        }
        let errors = self.preview.as_ref().map_or(&v.fit, |p| &p.errors);
        if self
            .preview
            .as_ref()
            .map_or(&v.objects, |p| &p.objects)
            .is_empty()
        {
            ui.label("Create a part or import a model to start this plate.");
        } else if errors.is_empty() {
            ui.colored_label(TEAL, "Within nominal build volume");
        } else {
            ui.colored_label(Color32::DARK_RED, "Fit error · Resolve before exporting");
            egui::ScrollArea::vertical()
                .id_salt("fit-errors")
                .max_height(84.)
                .show(ui, |ui| {
                    for e in errors {
                        ui.colored_label(Color32::DARK_RED, e);
                    }
                });
        }
        let objs = if let Some(preview) = &self.preview {
            &preview.objects
        } else {
            &v.objects
        };
        self.selected = self.selected.min(objs.len().saturating_sub(1));
        self.camera.draw(
            ui,
            objs,
            &mut self.selected,
            bed,
            // Keep the whole camera reachable on a scaled display. The wheel
            // inside the viewport zooms instead of scrolling the editor.
            (ui.available_width() * 0.42)
                .clamp(180., 380.)
                .min((ui.clip_rect().height() - 116.).max(135.)),
        );
        ui.horizontal_wrapped(|ui| {
            if ui.button("Reset view").clicked() {
                self.camera.fit(None);
            }
            if ui.button("Fit selection").clicked() {
                self.camera.fit(objs.get(self.selected));
            }
            for (i, o) in objs.iter().enumerate() {
                let label = if o.invalid {
                    RichText::new(format!("{} · Check fit", o.name)).color(Color32::DARK_RED)
                } else {
                    RichText::new(&o.name)
                };
                if ui.selectable_label(i == self.selected, label).clicked() {
                    self.selected = i;
                }
            }
        });
        self.color_strip(ui, v);
    }
    fn inspector(&mut self, ui: &mut egui::Ui, v: &View) {
        if self.preview.is_some() {
            self.review_ui(ui);
            return;
        }
        if self.edit_colors(ui, v) {
            return;
        }
        ui.heading("Part details");
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(v.can_undo, egui::Button::new("Undo"))
                .clicked()
            {
                self.act(|b| {
                    b.undo()?;
                    Ok(note("Edit undone"))
                });
            }
            if ui
                .add_enabled(v.can_redo, egui::Button::new("Redo"))
                .clicked()
            {
                self.act(|b| {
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
                    self.recipe = Some((part.id.clone(), original));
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
                let recipe = *pin;
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Preview pin edit").clicked() {
                        let id = part.id.clone();
                        self.stage(move |b| {
                            let mut d = b.design.clone();
                            Proposal::edit_pin(&d.scene, &id, recipe)
                                .map_err(anyhow::Error::msg)?
                                .apply(&mut d.scene)
                                .map_err(anyhow::Error::msg)?;
                            Review::new(b, "Edit pin dimensions", d)
                        });
                    }
                    if ui.button("Preview five-pin plate").clicked() {
                        let id = part.id.clone();
                        self.stage(move |b| {
                            let mut d = b.design.clone();
                            d.pin_variants(&id)?;
                            let mut review = Review::new(b, "Arrange five shank diameters", d)?;
                            review
                                .warnings
                                .push("This replaces the active plate with five pins.".into());
                            Ok(review)
                        });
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
                    self.act(move |b| {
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
        ui.collapsing("Manage plates", |ui| {
            if ui.button("Add empty plate").clicked() {
                self.act(|b| {
                    let mut d = b.design.clone();
                    d.add_plate()?;
                    b.draft(d)?;
                    Ok(note("Added plate"))
                });
            }
            if v.design.scene.parts.is_empty()
                && v.design.count() > 1
                && ui.button("Remove empty plate").clicked()
            {
                self.act(|b| {
                    let mut d = b.design.clone();
                    d.remove_empty()?;
                    b.draft(d)?;
                    Ok(note("Removed empty plate"))
                });
            }
            if let Some(part) = v.design.scene.parts.get(self.selected) {
                for n in 1..=v.design.count() {
                    if n != v.design.plate()
                        && ui.button(format!("Move selection to plate {n}")).clicked()
                    {
                        let id = part.id.clone();
                        self.act(move |b| {
                            let mut d = b.design.clone();
                            d.move_part(&id, n)?;
                            b.draft(d)?;
                            Ok(note("Moved selection"))
                        });
                    }
                }
            }
        });
        egui::CollapsingHeader::new("Import model")
            .default_open(v.objects.is_empty())
            .show(ui, |ui| {
                field(ui, "STL, 3MF or STEP file", &mut self.model_path);
                if ui.button("Browse…").clicked() {
                    self.pick(ui.ctx(), Pick::ModelFile);
                }
                if self
                    .model_path
                    .trim()
                    .to_ascii_lowercase()
                    .ends_with(".stl")
                {
                    ui.label("STL · millimeters per file unit");
                    ui.add(egui::DragValue::new(&mut self.scale).speed(0.1));
                }
                if ui.button("Review import").clicked() {
                    let p = PathBuf::from(self.model_path.trim());
                    let s = self.scale;
                    self.stage_cancellable(move |b, cancel| {
                        b.import_preview(&p, s, Default::default(), cancel)
                    });
                }
            });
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
    fn history(&mut self, ui: &mut egui::Ui, v: &View) {
        ui.heading("Project history");
        ui.label(if v.dirty {
            "Working draft · saved locally"
        } else {
            "Checkpoint saved"
        });
        field(ui, "Checkpoint message", &mut self.message);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(v.dirty, egui::Button::new("Commit checkpoint"))
                .clicked()
            {
                let msg = self.message.clone();
                self.act(move |b| Ok(note(format!("Committed {}", b.commit(&msg)?))));
            }
            if v.dirty && ui.button("Discard saved draft").clicked() {
                self.act(|b| {
                    b.project.discard_draft()?;
                    b.reload()?;
                    Ok(note("Restored checkpoint"))
                });
            }
        });
        ui.separator();
        self.branch_list(ui, v);
        ui.label("A new branch includes every plate and part in the chosen checkpoint.");
        if v.dirty {
            ui.label("Commit changes first to include this branch’s draft in the new branch.");
        }
        field(ui, "Branch or tag name", &mut self.ref_name);

        field(ui, "From checkpoint, branch or tag", &mut self.revision);
        ui.horizontal_wrapped(|ui| {
            if ui.button("Create branch").clicked() {
                let n = self.ref_name.clone();
                let r = self.revision.clone();
                self.act(move |b| {
                    b.project.fork(&n, &r)?;
                    b.reload()?;
                    Ok(note(format!(
                        "Branch created with all {} plates",
                        b.design.count()
                    )))
                });
            }
            if ui.button("Tag checkpoint").clicked() {
                let n = self.ref_name.clone();
                let r = self.revision.clone();
                self.act(move |b| {
                    b.project.tag(&n, &r)?;
                    Ok(note("Tag saved"))
                });
            }
        });
        self.compare_ui(ui, v);
        if !v.tags.is_empty() {
            ui.label(format!("Tags   {}", v.tags.join(", ")));
        }
        for (id, name) in &v.history {
            if ui
                .selectable_label(self.revision == *id, format!("{}   {}", &id[..8], name))
                .clicked()
            {
                self.revision = id.clone();
            }
        }
    }
    fn branch_list(&mut self, ui: &mut egui::Ui, v: &View) {
        ui.heading("Branches");
        if v.dirty {
            ui.label("Switching keeps your saved draft on this branch.");
        }
        ui.horizontal_wrapped(|ui| {
            for b in &v.branches {
                if ui.selectable_label(b == &v.branch, b).clicked() && b != &v.branch {
                    if v.dirty {
                        self.projects.switch = Some(b.clone());
                    } else {
                        self.switch_to(b.clone(), None);
                    }
                }
            }
        });
        self.switch_ui(ui);
    }
    fn model_workspace(&mut self, ui: &mut egui::Ui, v: &View) {
        let width = ui.available_width();
        if width < 950. {
            self.model(ui, v);
            ui.separator();
            self.inspector(ui, v);
            return;
        }
        let left = (width * 0.17).clamp(155., 230.);
        let right = (width * 0.235).clamp(220., 360.);
        let middle = width - left - right - 20.;
        ui.horizontal_top(|ui| {
            card(ui, left, |ui| {
                self.branch_list(ui, v);
                ui.separator();
                ui.heading("Checkpoints");
                for (rev, title) in v.history.iter().take(4) {
                    ui.label(title);
                    ui.weak(&rev[..8]);
                }
                if !v.tags.is_empty() {
                    ui.separator();
                    ui.label(v.tags.join(", "));
                }
                if ui.button("Manage history").clicked() {
                    self.panel = Panel::History;
                }
            });
            card(ui, middle, |ui| self.model(ui, v));
            card(ui, right, |ui| {
                self.inspector(ui, v);
                if self.preview.is_some() || self.color_edit.is_some() {
                    return;
                }
                ui.separator();
                ui.heading("Checkpoint");
                if v.dirty {
                    field(ui, "Message", &mut self.message);
                    if primary(ui, "Commit changes") {
                        let msg = self.message.clone();
                        self.act(move |b| Ok(note(format!("Committed {}", b.commit(&msg)?))));
                    }
                } else {
                    ui.label("All changes saved");
                }
            });
        });
    }
}
fn card(ui: &mut egui::Ui, width: f32, contents: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(Color32::WHITE)
        .stroke(egui::Stroke::new(1., Color32::from_rgb(216, 226, 220)))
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
    ui.add(egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(TEAL))
        .clicked()
}
fn slot_label(slot: Option<u8>) -> String {
    slot.map(|n| format!("AMS Lite A{n}"))
        .unwrap_or_else(|| "External spool".into())
}
fn plate_picker(ui: &mut egui::Ui, number: &mut usize, count: usize) {
    if count > 1 {
        egui::ComboBox::from_id_salt("plate-number")
            .selected_text(format!("Plate {number}"))
            .show_ui(ui, |ui| {
                for n in 1..=count {
                    ui.selectable_value(number, n, format!("Plate {n}"));
                }
            });
    }
}
fn printer_picker(ui: &mut egui::Ui, p: &mut Printer) {
    egui::ComboBox::from_id_salt("printer")
        .selected_text(printer_name(p))
        .show_ui(ui, |ui| {
            for v in [Printer::A1, Printer::A1Mini] {
                ui.selectable_value(p, v, printer_name(&v));
            }
        });
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.collect();
        self.collect_assistant(ctx);
        self.keys(ctx);
        egui::TopBottomPanel::top("top")
            .frame(egui::Frame::new().fill(INK).inner_margin(12))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.image((self.logo.id(), egui::vec2(38., 38.)));
                    ui.label(
                        RichText::new("Layerwork")
                            .color(Color32::WHITE)
                            .size(24.)
                            .strong(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        self.launcher(ui);
                        if self.panel == Panel::Assistant && self.view.is_some() {
                            self.assistant.compact_usage(ui);
                        }
                    });
                });
            });
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if self.busy {
                    ui.spinner();
                    if let Some(gate) = &self.export_gate {
                        if gate.preparing() {
                            ui.label("Preparing and checking the 3MF…");
                            if ui.button("Cancel export").clicked() {
                                gate.cancel();
                            }
                        } else if gate.cancelled() {
                            ui.label("Canceling export…");
                        } else {
                            ui.label("Saving 3MF…");
                        }
                    } else {
                        ui.label("Working…");
                    }
                    if let Some(flag) = &self.cancel {
                        if ui.button("Cancel").clicked() {
                            flag.store(true, std::sync::atomic::Ordering::Release);
                        }
                    }
                } else if !self.status.is_empty() {
                    if self.error {
                        ui.colored_label(Color32::DARK_RED, RichText::new("Error").strong());
                    }
                    let color = if self.error { Color32::DARK_RED } else { TEAL };
                    egui::ScrollArea::vertical()
                        .id_salt("status-message")
                        .max_height(76.)
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(&self.status).color(color))
                                    .wrap()
                                    .selectable(true),
                            );
                        });
                }
            });
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_enabled_ui(!self.busy, |ui| {
                self.workspace(ui);
            });
        });
        self.assistant.welcome(ctx);
    }
}
pub fn run(path: Option<PathBuf>) -> Result<()> {
    let icon =
        eframe::icon_data::from_png_bytes(include_bytes!("../../../packaging/layerwork.png"))?;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("layerwork")
            .with_icon(icon)
            .with_inner_size([1100., 800.])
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
