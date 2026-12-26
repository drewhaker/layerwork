//! Project setup. Only the spot illustrations come from the supplied artwork.
//! The selection, labels, check mark and actions are rendered and hit-tested here.
use super::widgets::{hit, item, popup, rect, rule, surface, text, tick, zone};
use super::*;
use crate::assistant::Intent;
use crate::skin::{
    action, bold, paint_icon, regular, ACTION_HOVER, BORDER, HOVER, PAPER, SELECTED,
};
use egui::{vec2, Align, Align2, Rect, Stroke, StrokeKind, Ui};
use projects::checkpoint::{Choice, Source};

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

/// Remove the original white (or pale green plate) matte once, leaving
/// shadows transparent over idle, hover, selected and disabled cards. Only
/// the two illustrations' guide marks follow the accent, never the objects.
fn illustration(start: Start, art: &[u8]) -> egui::ColorImage {
    let mut icon = eframe::icon_data::from_png_bytes(art).expect("embedded illustration");
    let width = icon.width as usize;
    for (i, pixel) in icon.rgba.chunks_exact_mut(4).enumerate() {
        let (r, g, b) = (pixel[0], pixel[1], pixel[2]);
        let guide = match start {
            Start::File => i % width < 190, // wireframe and arrow
            Start::Copy => i / width > 103, // checkpoint line
            _ => false,
        };
        let green = g.saturating_sub(r);
        if guide && (green > 22 || g >= 250) {
            let opacity = green.saturating_sub(18).saturating_mul(3);
            pixel.copy_from_slice(&INK.gamma_multiply_u8(opacity).to_array());
        } else if start == Start::Blank {
            // The grid is neutral gray. Keep it opaque even where it is
            // close in brightness to the green background.
            if green >= 12 && g > b {
                let a = (g - b)
                    .saturating_mul(40)
                    .min(95u8.saturating_sub(green).saturating_mul(6));
                let shadow = 251u8.saturating_sub(g);
                let subject = Color32::from_rgb(r, g, b).gamma_multiply_u8(255 - a);
                let shade = Color32::from_black_alpha(shadow).gamma_multiply_u8(a);
                pixel.copy_from_slice(&(subject + shade).to_array());
            }
        } else {
            // Subtract just the white contribution from light neutrals.
            let low = r.min(g).min(b);
            if low >= 251 {
                pixel.fill(0);
            } else {
                let matte = low.saturating_sub(148).saturating_mul(4).min(low);
                pixel.copy_from_slice(&[r - matte, g - matte, b - matte, 255 - matte]);
            }
        }
    }
    egui::ColorImage::from_rgba_premultiplied([width, icon.height as usize], &icon.rgba)
}

pub(super) struct Setup {
    name: String,
    pub(super) printer: Printer,
    choice: Start,
    checkpoint: Choice,
    source: Option<Source>,
    error: String,
    reveal_copy: bool,
}
impl Setup {
    pub(super) fn choose_source(&mut self, source: Option<Source>) {
        self.source = source;
        self.checkpoint = Choice::Latest;
        self.error.clear();
    }

    pub(super) fn new(printer: Printer) -> Self {
        Self {
            name: String::new(),
            printer,
            choice: Start::Blank,
            checkpoint: Choice::Latest,
            source: None,
            error: String::new(),
            reveal_copy: false,
        }
    }
    fn tile(&mut self, ui: &Ui, bounds: Rect, start: Start, label: &str, art: &[u8]) {
        let r = hit(ui, start, bounds, label);
        if r.gained_focus() {
            r.scroll_to_me(None);
        }
        if r.clicked() {
            self.choice = start;
            self.error.clear();
            self.reveal_copy = start == Start::Copy;
        }
        let selected = start == self.choice;
        let bg = if selected {
            SELECTED
        } else if r.hovered() {
            HOVER
        } else {
            PAPER
        };
        let border = if selected || r.has_focus() || r.hovered() {
            ACTION
        } else {
            BORDER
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
            let id = egui::Id::new(("new project illustration", start));
            let texture = ui
                .ctx()
                .data(|d| d.get_temp::<egui::TextureHandle>(id))
                .unwrap_or_else(|| {
                    let image = illustration(start, art);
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
                Color32::WHITE,
            );
        }
        if selected {
            let size = (bounds.width() * 0.10).clamp(27., 38.);
            tick(
                ui,
                rect(bounds, bounds.width() - size - 14., 15., size, size),
                size,
                ACTION,
            );
        }
        if start == Start::Copy {
            r.on_disabled_hover_text("Create a project first to copy one of its checkpoints.");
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
    popup(ui, &r, (bounds.width() - 16.).max(290.), |ui| {
        for p in Printer::ALL {
            if widgets::printer_item(
                ui,
                p,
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
        // The cards can scroll, but submission and validation always stay in view.
        let page = ui.available_rect_before_wrap();
        let width = (page.width() - if page.width() > 800. { 72. } else { 32. }).clamp(230., 1176.);
        let stacked = width < 730.;
        let footer = if stacked { 114. } else { 84. };
        let body = page.with_max_y(page.bottom() - footer);
        let mut form = zone(ui, "setup fields", body);
        let enter = egui::ScrollArea::vertical()
            .id_salt("new-project")
            .auto_shrink([false, false])
            .show(&mut form, |ui| {
                let columns = if width >= 870. {
                    3
                } else if width >= 540. {
                    2
                } else {
                    1
                };
                let narrow = columns == 1;
                let desktop = columns == 3;
                let can_copy = self.view.is_some() || !self.projects.recent.is_empty();
                if !can_copy && self.setup.choice == Start::Copy {
                    self.setup.choice = Start::Blank;
                    self.setup.choose_source(None);
                }
                let copy = self.setup.choice == Start::Copy;
                let rows = STARTS.len() / columns;
                let top = if desktop { 37. } else { 18. };
                let title = if desktop { 60. } else { 46. };
                let fields = top + title + 13.;
                let divider = fields + if narrow { 193. } else { 119. };
                let start = divider + if desktop { 91. } else { 68. };
                let card_width = (width - 14. * (columns - 1) as f32) / columns as f32;
                let gap = 14.;
                let below_cards = if desktop { 33. } else { 18. }
                    + if copy {
                        if narrow {
                            140.
                        } else {
                            81.
                        }
                    } else {
                        0.
                    };
                // Let the illustrations make room for the checkpoint fields
                // and footer. Short windows can scroll once cards reach their
                // minimum height, keeping labels and controls full-sized.
                let gaps = gap * (rows - 1) as f32;
                let room = body.height() - start - gaps - below_cards;
                let row_height = if desktop {
                    ((room + 25.) / rows as f32).clamp(190., 249.)
                } else {
                    (room / rows as f32).clamp(165., (card_width * 0.64).clamp(169., 220.))
                };
                let last_height = if desktop {
                    row_height - 25.
                } else {
                    row_height
                };
                let last = start + (row_height + gap) * (rows - 1) as f32 + last_height;
                let height = last + below_cards;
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
                    INK,
                );
                let field = box_at(1., fields + 39., field_width - 2., 48.);
                let mut name_ui = zone(ui, "name", field.expand(2.));
                let entry = name_ui.put(
                    field,
                    egui::TextEdit::singleline(&mut self.setup.name)
                        .hint_text("Drawer organizer")
                        .font(regular(22.))
                        .vertical_align(Align::Center)
                        .char_limit(240)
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
                    INK,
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
                for (index, (choice, label, art)) in STARTS.into_iter().enumerate() {
                    let row = index / columns;
                    let x = (index % columns) as f32 * (card_width + gap);
                    let y = start + row as f32 * (row_height + gap);
                    let height = if row == rows - 1 {
                        last_height
                    } else {
                        row_height
                    };
                    let bounds = box_at(x, y, card_width, height);
                    let mut cell = zone(ui, choice, bounds);
                    if choice == Start::Copy && !can_copy {
                        cell.disable();
                    }
                    self.setup.tile(&cell, bounds, choice, label, art);
                }
                if copy {
                    let source = box_at(0., last + 15., width, if narrow { 125. } else { 67. });
                    self.copy_source(ui, source, narrow);
                    if std::mem::take(&mut self.setup.reveal_copy) {
                        ui.scroll_to_rect(source, None);
                    }
                }
                entry.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
            })
            .inner;
        let panel = Align2::CENTER_BOTTOM.align_size_within_rect(vec2(width, footer), page);
        self.creation_actions(ui, panel, stacked, enter);
    }

    fn creation_actions(&mut self, ui: &mut Ui, panel: Rect, stacked: bool, enter: bool) {
        let width = panel.width();
        let box_at = |x, y, w, h| rect(panel, x, y, w, h);
        rule(ui, panel.left_top(), panel.right_top());
        let bottom = if stacked { 55. } else { 18. };
        let hint_width = if stacked { width } else { width - 374. };
        let message = if self.setup.error.is_empty() {
            "Saved automatically on this device"
        } else {
            &self.setup.error
        };
        let note = box_at(0., if stacked { 4. } else { 16. }, hint_width, 46.);
        let color = if self.setup.error.is_empty() {
            INK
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
            regular(if stacked { 16. } else { 18. }),
            color,
        );
        let primary = width.min(217.).min(width * 0.62);
        let secondary = (width - primary - 14.).min(120.);
        let mut cancel = zone(
            ui,
            "cancel setup",
            box_at(width - primary - 14. - secondary, bottom, secondary, 49.),
        );
        let active = self.view.is_some();
        if action(
            &mut cancel,
            if active { "Cancel" } else { "Projects" },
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
                ACTION_HOVER
            } else {
                ACTION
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
        if r.clicked() || enter {
            if let Err(e) = self.create_project() {
                self.log.start("Create project").failed(&e);
                self.setup.error = e.to_string();
            }
        }
    }

    fn copy_source(&mut self, ui: &mut Ui, area: Rect, narrow: bool) {
        let width = if narrow {
            area.width()
        } else {
            (area.width() - 20.) / 2.
        };
        let source = self.setup.source.as_ref().map(|s| &s.row);
        let active = self.view.as_deref().map(|v| self.projects.header_name(v));
        let label = source
            .map(|r| r.name.as_str())
            .or(active.as_deref())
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
        let mut selected = None;
        popup(ui, &r, width - 16., |ui| {
            if let Some(title) = &active {
                if item(ui, "folder-open", title, self.setup.source.is_none()) {
                    self.setup.choose_source(None);
                }
            }
            for row in &self.projects.recent {
                if self.view.as_ref().is_some_and(|v| v.root == row.root) {
                    continue;
                }
                if item(
                    ui,
                    "folder",
                    &row.name,
                    self.setup
                        .source
                        .as_ref()
                        .is_some_and(|s| s.row.root == row.root),
                ) {
                    selected = Some(row.clone());
                }
            }
        });
        if let Some(row) = selected {
            self.submit(
                "Load checkpoint for new project",
                Box::new(move |_| {
                    Ok(Notice {
                        copy_source: Some(Source::read(row)?),
                        ..Default::default()
                    })
                }),
            );
        }
        let field = rect(
            area,
            if narrow { 0. } else { width + 20. },
            if narrow { 62. } else { 2. },
            width - 2.,
            47.,
        );
        self.setup
            .checkpoint
            .picker(ui, field, self.setup.source.as_ref(), self.view.as_deref());
    }

    fn create_project(&mut self) -> Result<()> {
        let form = &self.setup;
        let name = form.name.trim().to_owned();
        if name.is_empty() {
            return Err(anyhow!("Enter a project name"));
        }
        let directory = self.defaults.directory()?;
        let choice = form.choice;
        let source = form.source.as_ref().map(|s| s.row.clone());
        let rev = form.checkpoint.value().to_owned();
        let printer = form.printer;
        let hardware = self.defaults.hardware;
        if choice == Start::Copy {
            anyhow::ensure!(
                source.is_some() || self.view.is_some(),
                "Choose a source project first"
            );
            anyhow::ensure!(!rev.is_empty(), "Choose a checkpoint");
        }
        if matches!(choice, Start::File | Start::Search) {
            self.catalog = catalog::Search::new_file(choice == Start::Search);
        }
        self.submit(
            if choice == Start::Copy {
                "Create project from checkpoint"
            } else {
                "Create project"
            },
            Box::new(move |b| {
                let data = data_dir()?;
                let mut bench = if choice == Start::Copy {
                    let old;
                    let src = if let Some(p) = source {
                        old = layerwork_storage::Project::open_listed(&p)?;
                        &old
                    } else {
                        &b.as_ref().context("Choose a source project")?.project
                    };
                    projects::managed::duplicate(src, &directory, &name, &rev, &data)?
                } else {
                    projects::managed::create_configured(
                        &directory, &name, printer, hardware, false, &data,
                    )?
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
            }),
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_card_selection_reuses_the_illustration() {
        let ctx = egui::Context::default();
        crate::skin::install(&ctx);
        let mut setup = Setup::new(Printer::A1);
        let (start, label, artwork) = STARTS[0];
        let image = illustration(start, artwork);
        assert_eq!(image[(0, 0)], Color32::TRANSPARENT);
        assert!(image[(image.width() / 2, image.height() / 2)].is_opaque());
        let draw = |setup: &mut Setup| {
            let frame = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let bounds = ui.allocate_space(vec2(380., 245.)).1;
                    setup.tile(ui, bounds, start, label, artwork);
                });
            });
            let uploads = frame
                .textures_delta
                .set
                .iter()
                .filter(|(_, delta)| delta.image.size() == image.size)
                .count();
            let selected = frame.shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Rect(r) if r.fill == SELECTED && r.stroke.color == ACTION)
            });
            (uploads, selected)
        };
        assert_eq!(draw(&mut setup), (1, true));
        setup.choice = Start::Photo;
        assert_eq!(draw(&mut setup), (0, false));
    }
}
