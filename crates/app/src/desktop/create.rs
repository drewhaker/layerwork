//! Project setup. Only the spot illustrations come from the supplied artwork.
//! The selection, labels, check mark and actions are rendered and hit-tested here.
use super::widgets::{hit, item, popup, rect, rule, surface, text, tick, zone};
use super::*;
use crate::assistant::Intent;
use crate::skin::{action, bold, paint_icon, regular, GREEN, MUTED, PAPER};
use egui::{vec2, Align, Align2, Rect, Stroke, StrokeKind, Ui};

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Hash)]
enum Start {
    #[default]
    Blank,
    Idea,
    Photo,
    File,
    Search,
    Copy,
}

const STARTS: [(Start, &str, &[u8]); 6] = [
    (
        Start::Blank,
        "Blank project",
        include_bytes!("../../assets/start/blank.png"),
    ),
    (
        Start::Idea,
        "Describe an idea",
        include_bytes!("../../assets/start/idea.png"),
    ),
    (
        Start::Photo,
        "Add a reference",
        include_bytes!("../../assets/start/reference.png"),
    ),
    (
        Start::File,
        "Start from a model",
        include_bytes!("../../assets/start/model.png"),
    ),
    (
        Start::Search,
        "Find a design",
        include_bytes!("../../assets/start/search.png"),
    ),
    (
        Start::Copy,
        "From a checkpoint",
        include_bytes!("../../assets/start/checkpoint.png"),
    ),
];

pub(super) struct Setup {
    name: String,
    pub(super) printer: Printer,
    choice: Start,
    checkpoint: String,
    source: Option<PathBuf>,
    error: String,
}
impl Setup {
    pub(super) fn new(printer: Printer) -> Self {
        Self {
            name: String::new(),
            printer,
            choice: Start::Blank,
            checkpoint: "HEAD".into(),
            source: None,
            error: String::new(),
        }
    }
    fn tile(&mut self, ui: &Ui, bounds: Rect, index: usize) {
        let (start, label, art) = STARTS[index];
        let r = hit(ui, start, bounds, label);
        if r.clicked() {
            self.choice = start;
            self.error.clear();
        }
        let selected = start == self.choice;
        let bg = if selected {
            Color32::from_rgb(228, 252, 244)
        } else if r.hovered() {
            Color32::from_rgb(245, 253, 249)
        } else {
            PAPER
        };
        let border = if selected || r.has_focus() {
            GREEN
        } else if r.hovered() {
            TEAL
        } else {
            crate::skin::LINE
        };
        ui.painter().rect(
            bounds,
            13,
            bg,
            Stroke::new(if selected { 1.8 } else { 1.4 }, border),
            StrokeKind::Inside,
        );
        let title_h = if bounds.width() >= 325. { 55. } else { 48. };
        let size = (bounds.width() * 0.070).clamp(19., 26.);
        text(
            ui,
            rect(
                bounds,
                5.,
                bounds.height() - title_h - 5.,
                bounds.width() - 10.,
                title_h,
            ),
            Align::Center,
            label,
            bold(size),
            INK,
        );
        let slot = rect(
            bounds,
            11.,
            7.,
            bounds.width() - 22.,
            bounds.height() - title_h - 5.,
        );
        if ui.is_rect_visible(slot) {
            let id = egui::Id::new(("new project illustration", start, bg));
            let texture = ui
                .ctx()
                .data(|d| d.get_temp::<egui::TextureHandle>(id))
                .unwrap_or_else(|| {
                    let icon =
                        eframe::icon_data::from_png_bytes(art).expect("embedded illustration");
                    let mut rgba = icon.rgba;
                    // Matte out the flat tile background so the same illustration
                    // follows the native hover, focus and selected states.
                    let matte = if start == Start::Blank {
                        [227_u8, 252, 244]
                    } else {
                        [254; 3]
                    };
                    for pixel in rgba.chunks_exact_mut(4) {
                        let delta = (0..3).map(|i| matte[i].abs_diff(pixel[i])).max().unwrap();
                        let coverage = ((f32::from(delta) - 4.) / 26.).clamp(0., 1.);
                        for i in 0..3 {
                            let difference = f32::from(pixel[i]) - f32::from(matte[i]);
                            let flat = f32::from(bg[i]) + difference * coverage.sqrt();
                            pixel[i] = (flat * (1. - coverage) + f32::from(pixel[i]) * coverage)
                                .clamp(0., 255.) as u8;
                        }
                    }
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        [icon.width as usize, icon.height as usize],
                        &rgba,
                    );
                    let handle = ui
                        .ctx()
                        .load_texture(label, image, egui::TextureOptions::LINEAR);
                    ui.ctx().data_mut(|d| d.insert_temp(id, handle.clone()));
                    handle
                });
            let size = texture.size_vec2();
            let scale = (slot.width() / size.x).min(slot.height() / size.y).min(1.);
            let image = Align2::CENTER_BOTTOM.align_size_within_rect(size * scale, slot);
            let offset = if start == Start::Blank {
                vec2(-8., 4.) * scale
            } else {
                vec2(0., 0.)
            };
            ui.painter().image(
                texture.id(),
                image.translate(offset),
                Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                PAPER,
            );
        }
        if selected {
            let size = (bounds.width() * 0.10).clamp(27., 38.);
            tick(
                ui,
                rect(bounds, bounds.width() - size - 14., 15., size, size),
                size,
                GREEN,
            );
        }
    }
}

pub(super) fn printer_control(ui: &Ui, bounds: Rect, printer: &mut Printer, icon: bool) {
    let title = format!("Bambu Lab {}", printer_name(printer));
    let r = hit(ui, "printer-default", bounds, &title);
    surface(ui, &r, false);
    if icon {
        paint_icon(
            ui,
            bounds.left_center() + vec2(29., 0.),
            "printer",
            24.,
            INK,
        );
    }
    let left = if icon { 55. } else { 19. };
    text(
        ui,
        rect(
            bounds,
            left,
            0.,
            bounds.width() - left - 48.,
            bounds.height(),
        ),
        Align::Min,
        &title,
        regular(22.),
        INK,
    );
    paint_icon(
        ui,
        bounds.right_center() - vec2(27., 0.),
        "chevron-down",
        24.,
        INK,
    );
    popup(ui, &r, bounds.width() - 16., |ui| {
        for p in [Printer::A1, Printer::A1Mini] {
            if item(
                ui,
                "printer",
                &format!("Bambu Lab {}", printer_name(&p)),
                *printer == p,
            ) {
                *printer = p;
            }
        }
    });
}

impl App {
    pub(super) fn new_project(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical()
            .id_salt("new-project")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let width = (ui.available_width()
                    - if ui.available_width() > 800. {
                        72.
                    } else {
                        32.
                    })
                .clamp(230., 1176.);
                let columns = if width >= 870. {
                    3
                } else if width >= 540. {
                    2
                } else {
                    1
                };
                let narrow = columns == 1;
                let desktop = columns == 3;
                let copy = self.setup.choice == Start::Copy;
                let rows = STARTS.len() / columns;
                let top = if desktop { 37. } else { 18. };
                let title = if desktop { 60. } else { 46. };
                let fields = top + title + 13.;
                let divider = fields + if narrow { 193. } else { 119. };
                let start = divider + if desktop { 91. } else { 68. };
                let card_width = (width - 14. * (columns - 1) as f32) / columns as f32;
                let row_height = if desktop {
                    249.
                } else {
                    (card_width * 0.64).clamp(169., 220.)
                };
                let gap = 14.;
                let last = start
                    + (row_height + gap) * (rows - 1) as f32
                    + if desktop { 224. } else { row_height };
                let foot = last
                    + if desktop { 33. } else { 18. }
                    + if copy {
                        if narrow {
                            140.
                        } else {
                            81.
                        }
                    } else {
                        0.
                    };
                let height = foot + if narrow { 128. } else { 84. };
                let (frame, _) = ui
                    .allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
                let panel = Align2::CENTER_TOP.align_size_within_rect(vec2(width, height), frame);
                let box_at = |x, y, w, h| rect(panel, x, y, w, h);
                let heading = if desktop {
                    49.
                } else {
                    (width * 0.1).clamp(24., 36.)
                };
                text(
                    ui,
                    box_at(0., top, width, title),
                    Align::Min,
                    "Create new project",
                    bold(heading),
                    INK,
                );
                let field_width = if narrow { width } else { (width - 32.) / 2. };
                let x = if narrow { 0. } else { field_width + 32. };
                let y = fields + if narrow { 89. } else { 0. };
                text(
                    ui,
                    box_at(0., fields, field_width, 29.),
                    Align::Min,
                    "Project name",
                    regular(20.),
                    MUTED,
                );
                let field = box_at(1., fields + 39., field_width - 2., 48.);
                let mut name_ui = zone(ui, "name", field.expand(2.));
                let entry = name_ui.put(
                    field,
                    egui::TextEdit::singleline(&mut self.setup.name)
                        .hint_text("Drawer organizer")
                        .font(regular(22.))
                        .vertical_align(Align::Center)
                        .char_limit(255)
                        .margin(egui::Margin::symmetric(18, 0)),
                );
                if entry.changed() {
                    self.setup.error.clear();
                }
                text(
                    ui,
                    box_at(x, y, field_width, 29.),
                    Align::Min,
                    "Printer",
                    regular(20.),
                    MUTED,
                );
                printer_control(
                    ui,
                    box_at(x, y + 39., field_width, 48.),
                    &mut self.setup.printer,
                    true,
                );
                let line = |ui: &Ui, y| {
                    let r = box_at(0., y, width, 0.);
                    rule(ui, r.min, r.max);
                };
                line(ui, divider);
                text(
                    ui,
                    box_at(0., divider + if desktop { 24. } else { 12. }, width, 49.),
                    Align::Min,
                    "How would you like to start?",
                    bold(if desktop {
                        33.
                    } else {
                        (width * 0.065).clamp(16., 28.)
                    }),
                    INK,
                );
                for index in 0..STARTS.len() {
                    let row = index / columns;
                    let x = (index % columns) as f32 * (card_width + gap);
                    let y = start + row as f32 * (row_height + gap);
                    let height = if desktop && row == rows - 1 {
                        224.
                    } else {
                        row_height
                    };
                    self.setup.tile(ui, box_at(x, y, card_width, height), index);
                }
                if copy {
                    self.copy_source(
                        ui,
                        box_at(0., last + 15., width, if narrow { 125. } else { 67. }),
                        narrow,
                    );
                }
                line(ui, foot);
                let bottom = foot + if narrow { 55. } else { 18. };
                let hint_width = if narrow { width } else { width - 374. };
                let message = if self.setup.error.is_empty() {
                    "Saved automatically on this device"
                } else {
                    &self.setup.error
                };
                let note = box_at(0., foot + if narrow { 4. } else { 16. }, hint_width, 46.);
                let color = if self.setup.error.is_empty() {
                    MUTED
                } else {
                    ui.visuals().error_fg_color
                };
                paint_icon(
                    ui,
                    note.left_center() + vec2(13., 0.),
                    if self.setup.error.is_empty() {
                        "cloud-check"
                    } else {
                        "circle-alert"
                    },
                    24.,
                    color,
                );
                text(
                    ui,
                    rect(note, 36., 0., note.width() - 36., note.height()),
                    Align::Min,
                    message,
                    regular(if narrow { 16. } else { 18. }),
                    color,
                );
                if let Ok(dest) = self.defaults.project(&self.setup.name) {
                    ui.interact(
                        note,
                        ui.make_persistent_id("destination"),
                        egui::Sense::hover(),
                    )
                    .on_hover_text(dest.display().to_string());
                }
                let primary = width.min(217.).min(width * 0.62);
                let secondary = (width - primary - 12.).min(120.);
                let mut cancel = zone(
                    ui,
                    "cancel setup",
                    box_at(width - primary - 14. - secondary, bottom, secondary, 49.),
                );
                let active = self.view.is_some();
                if action(
                    &mut cancel,
                    if active { "Cancel" } else { "Open…" },
                    "",
                    secondary,
                    48.,
                    false,
                )
                .clicked()
                {
                    self.panel = if active {
                        Panel::Model
                    } else {
                        Panel::Projects
                    };
                    self.setup = Setup::new(self.defaults.printer);
                }
                let button = box_at(width - primary, bottom, primary, 49.);
                let r = hit(ui, "create", button, "Create project");
                ui.painter().rect_filled(
                    button,
                    9,
                    if r.has_focus() || r.hovered() {
                        GREEN
                    } else {
                        TEAL
                    },
                );
                let with_icon = primary >= 197.;
                text(
                    ui,
                    rect(
                        button,
                        4.,
                        0.,
                        primary - if with_icon { 35. } else { 8. },
                        49.,
                    ),
                    Align::Center,
                    "Create project",
                    bold(if with_icon { 20. } else { 17. }),
                    PAPER,
                );
                if with_icon {
                    paint_icon(
                        ui,
                        button.right_center() - vec2(33., 0.),
                        "play",
                        21.,
                        PAPER,
                    );
                }
                if r.clicked()
                    || entry.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
                {
                    if let Err(e) = self.create_project() {
                        self.setup.error = e.to_string();
                    }
                }
            });
    }

    fn copy_source(&mut self, ui: &mut Ui, area: Rect, narrow: bool) {
        let width = if narrow {
            area.width()
        } else {
            (area.width() - 20.) / 2.
        };
        let source = self
            .setup
            .source
            .as_ref()
            .and_then(|p| self.projects.recent.iter().find(|r| &r.root == p));
        let label = source
            .map(|r| r.name.as_str())
            .or_else(|| self.view.as_ref().map(|v| v.name.as_str()))
            .unwrap_or("Choose a project");
        let r = hit(ui, "project to copy", rect(area, 0., 2., width, 47.), label);
        surface(ui, &r, false);
        text(
            ui,
            rect(area, 16., 2., width - 60., 47.),
            Align::Min,
            label,
            regular(20.),
            INK,
        );
        paint_icon(
            ui,
            r.rect.right_center() - vec2(24., 0.),
            "chevron-down",
            23.,
            INK,
        );
        popup(ui, &r, width - 16., |ui| {
            if let Some(v) = &self.view {
                if item(ui, "folder-open", &v.name, self.setup.source.is_none()) {
                    self.setup.source = None;
                    self.setup.checkpoint = "HEAD".into();
                }
            }
            for row in &self.projects.recent {
                if self.view.as_ref().is_some_and(|v| v.project_id == row.id) {
                    continue;
                }
                if item(
                    ui,
                    "folder",
                    &row.name,
                    self.setup.source.as_ref() == Some(&row.root),
                ) {
                    self.setup.source = Some(row.root.clone());
                    self.setup.checkpoint = "HEAD".into();
                }
            }
            if self.projects.recent.is_empty() && self.view.is_none() {
                ui.label("Open a project first to copy one of its checkpoints.");
            }
        });
        let field = rect(
            area,
            if narrow { 0. } else { width + 20. },
            if narrow { 62. } else { 2. },
            width - 2.,
            47.,
        );
        let mut row = zone(ui, "checkpoint to copy", field.expand(1.));
        row.put(
            field,
            line(&mut self.setup.checkpoint, width).hint_text("Branch, tag or checkpoint"),
        )
        .on_hover_text("HEAD copies the latest checkpoint. Draft changes stay with the original.");
    }

    fn create_project(&mut self) -> Result<()> {
        let form = &self.setup;
        let name = form.name.trim().to_owned();
        if name.is_empty() {
            return Err(anyhow!("Enter a project name"));
        }
        let path = self.defaults.project(&name)?;
        let choice = form.choice;
        let source = form.source.clone();
        let rev = form.checkpoint.trim().to_owned();
        let printer = form.printer;
        if choice == Start::Copy {
            anyhow::ensure!(
                source.is_some() || self.view.is_some(),
                "Choose a source project first"
            );
            anyhow::ensure!(!rev.is_empty(), "Enter a checkpoint or HEAD");
        }
        if matches!(choice, Start::File | Start::Search) {
            self.catalog = Default::default();
            self.catalog.site =
                (choice == Start::Search).then_some(crate::discovery::Catalog::MakerWorld);
        }
        self.submit(Box::new(move |b| {
            let data = data_dir()?;
            let mut bench = if choice == Start::Copy {
                let old;
                let src = if let Some(p) = source {
                    old = layerwork_storage::Project::open(&p)?;
                    &old
                } else {
                    &b.as_ref().context("Choose a source project")?.project
                };
                std::fs::create_dir_all(path.parent().context("Choose a project location")?)?;
                drop(src.duplicate(&path, &name, &rev)?);
                Bench::open(&path, &data)?
            } else {
                Bench::create_on(&path, false, printer, &data)?
            };
            if choice == Start::Copy && bench.design.scene.printer != printer {
                let mut draft = bench.design.clone();
                draft.scene.printer = printer;
                bench.draft(draft)?;
            }
            *b = Some(bench);
            let (panel, intent) = match choice {
                Start::File | Start::Search => (Panel::Catalog, None),
                Start::Idea => (Panel::Assistant, Some(Intent::Design)),
                Start::Photo => (Panel::Assistant, Some(Intent::Reference)),
                _ => (Panel::Model, None),
            };
            Ok(Notice {
                destination: Some(panel),
                assistant: intent.map(assist::Update::Intent),
                ..projects::recent("")?
            })
        }));
        Ok(())
    }
    pub(super) fn spice_sample(&mut self) {
        let path = self.defaults.project("Spice rack");
        self.submit(Box::new(move |b| {
            let mut path = path?;
            for n in 2..=1000 {
                if !path.try_exists()? {
                    break;
                }
                path.set_file_name(format!("Spice rack {n}"));
            }
            anyhow::ensure!(!path.try_exists()?, "Choose a different project location");
            let mut bench = Bench::create(&path, true, &data_dir()?)?;
            bench.pins()?;
            bench.commit("Five pin sizes")?;
            *b = Some(bench);
            projects::recent("")
        }));
    }
}
