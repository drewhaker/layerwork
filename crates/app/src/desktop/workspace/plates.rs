//! A project-wide view of the exact version on the canvas. Building thumbnails
//! never touches the bench. Only the current draft offers editing actions.
use super::*;
use crate::skin::{HOVER, INSET};
use layerwork_domain::Scene;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(test)]
mod tests;

struct Rendered {
    objects: Vec<Object>,
    errors: Vec<String>,
}

type Render = Result<Rendered, String>;

enum Choice {
    Open(usize),
    Add,
    Duplicate,
    Remove,
    Move(String, usize),
}

pub(super) struct Overview {
    confirming_removal: bool,
    base: crate::review::Base,
    past: Option<String>,
    proposal: bool,
    renders: Vec<Option<Render>>,
    inbox: mpsc::Receiver<(usize, Render)>,
    cancel: Arc<AtomicBool>,
    last_size: Option<egui::Vec2>,
}

impl Drop for Overview {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Overview {
    pub(super) fn new(
        ctx: &egui::Context,
        v: &View,
        design: &Design,
        past: Option<&Past>,
        proposal: bool,
    ) -> Self {
        let (tx, inbox) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let current = design.plate();
        // Reuse the active plate's fully shaded objects. Tessellate the
        // remaining populated plates once, away from the event loop.
        let pending: Vec<_> = design
            .plates()
            .enumerate()
            .filter(|(index, scene)| *index + 1 != current && !scene.parts.is_empty())
            .map(|(index, _)| index)
            .collect();
        if !pending.is_empty() {
            let mut copy = design.clone();
            let stop = cancel.clone();
            let repaint = ctx.clone();
            thread::spawn(move || {
                for index in pending {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let render = copy
                        .select(index + 1)
                        .and_then(|_| revisions::checked_objects(&copy))
                        .map(|(objects, errors)| Rendered { objects, errors })
                        .map_err(|error| error.to_string());
                    if tx.send((index, render)).is_err() {
                        return;
                    }
                    repaint.request_repaint();
                }
            });
        }
        Self {
            confirming_removal: false,
            base: v.base.clone(),
            past: past.map(|p| p.rev.clone()),
            proposal,
            renders: (0..design.count()).map(|_| None).collect(),
            inbox,
            cancel,
            last_size: None,
        }
    }

    fn show(
        &mut self,
        ctx: &egui::Context,
        v: &View,
        sheet: &Sheet<'_>,
        busy: bool,
        selected: usize,
    ) -> Option<Choice> {
        for (index, rendered) in self.inbox.try_iter() {
            self.renders[index] = Some(rendered);
        }
        let design = sheet.design;
        let active = design.plate();
        let size = ctx.screen_rect().size();
        let editable = self.past.is_none() && !self.proposal && !v.readonly;
        let footer = if editable { 106. } else { 0. };
        let grid = Grid::new(size - vec2(0., footer), design.count());
        let reveal = self.last_size.replace(size) != Some(size);
        let mut picked = None;
        let dialog = egui::Modal::new(egui::Id::new("all build plates"))
            .backdrop_color(Color32::from_rgba_unmultiplied(59, 19, 8, 39))
            .frame(
                egui::Frame::window(&ctx.style())
                    .inner_margin(grid.pad)
                    .corner_radius(18),
            )
            .show(ctx, |ui| {
                let full = ui.allocate_space(vec2(grid.width, grid.height + footer)).1;
                let body = full.with_max_y(full.bottom() - footer);
                let header = body.with_max_y(body.top() + grid.heading);
                let subtitle = if let Some(rev) = &self.past {
                    format!("Read only  ·  Checkpoint {}", &rev[..8])
                } else if self.proposal {
                    format!("Assistant preview  /  {}", v.name)
                } else {
                    format!("{}  /  {}", v.name, v.branch)
                };
                if header_row(ui, header, design, &subtitle) {
                    picked = Some(Choice::Open(active));
                }
                let area = body.with_min_y(header.bottom() + grid.gap);
                let mut pane = zone(ui, "plate grid", area);
                pane.spacing_mut().scroll.floating_allocated_width = 12.;
                if busy || self.confirming_removal {
                    pane.disable();
                }
                let mut scroll = egui::ScrollArea::vertical().auto_shrink([false, false]);
                if reveal {
                    scroll = scroll.vertical_scroll_offset(grid.offset(active));
                }
                scroll.show(&mut pane, |ui| {
                    ui.spacing_mut().item_spacing.y = grid.gap;
                    let mut row = Rect::NOTHING;
                    for (i, scene) in design.plates().enumerate() {
                        let column = i % grid.columns;
                        if column == 0 {
                            row = ui
                                .allocate_space(vec2(ui.available_width(), grid.card_height))
                                .1;
                        }
                        let width = (row.width() + grid.gap) / grid.columns as f32 - grid.gap;
                        let area = rect(
                            row,
                            column as f32 * (width + grid.gap),
                            0.,
                            width,
                            row.height(),
                        );
                        let n = i + 1;
                        let title = format!("Plate {n}");
                        let count = scene.parts.len();
                        let count = if count == 1 {
                            "1 part".to_owned()
                        } else {
                            format!("{count} parts")
                        };
                        let r = hit(ui, ("plate", n), area, &format!("{title}, {count}"));
                        if r.gained_focus() {
                            r.scroll_to_me(None);
                        }
                        if r.clicked() && !matches!(self.renders[i], Some(Err(_))) {
                            picked = Some(Choice::Open(n));
                        }
                        if !ui.is_rect_visible(area) {
                            continue;
                        }
                        let view = if scene.parts.is_empty() {
                            Contents::Empty
                        } else if n == active {
                            Contents::Ready(sheet.objects, sheet.errors)
                        } else {
                            match &self.renders[i] {
                                None => Contents::Loading,
                                Some(Err(error)) => Contents::Failed(error),
                                Some(Ok(data)) => Contents::Ready(&data.objects, &data.errors),
                            }
                        };
                        let card = Card {
                            title,
                            count,
                            current: n == active,
                            view,
                        };
                        card.draw(ui, r, design, scene);
                    }
                });
                if editable {
                    let mut controls =
                        zone(ui, "plate actions", full.with_min_y(body.bottom() + 10.));
                    if busy {
                        controls.disable();
                    }
                    if let Some(choice) = self.actions(&mut controls, design, selected) {
                        picked = Some(choice);
                    }
                }
            });
        if dialog.should_close() {
            Some(Choice::Open(active))
        } else {
            picked
        }
    }
    fn actions(&mut self, ui: &mut Ui, design: &Design, selected: usize) -> Option<Choice> {
        let mut choice = None;
        let active = design.plate();
        let count = design.count();
        if self.confirming_removal {
            let parts = design.scene.parts.len();
            let label = if parts == 1 { "part" } else { "parts" };
            ui.strong(format!("Remove Plate {active} and its {parts} {label}?"));
            ui.horizontal(|ui| {
                if action(ui, "Cancel", "", 0., 40., false).clicked() {
                    self.confirming_removal = false;
                }
                if action(ui, "Remove plate", "trash-2", 0., 40., true).clicked() {
                    choice = Some(Choice::Remove);
                }
            });
            return choice;
        }
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 2. * ui.spacing().item_spacing.x) / 3.;
            for (label, icon, enabled, edit) in [
                (
                    "Add plate",
                    "plus",
                    count < crate::document::MAX_PLATES,
                    Choice::Add,
                ),
                (
                    "Duplicate",
                    "copy",
                    count < crate::document::MAX_PLATES,
                    Choice::Duplicate,
                ),
                ("Remove", "trash-2", count > 1, Choice::Remove),
            ] {
                let button = ui
                    .add_enabled_ui(enabled, |ui| {
                        action(
                            ui,
                            label,
                            if width >= 136. { icon } else { "" },
                            width,
                            42.,
                            false,
                        )
                    })
                    .inner;
                if button.clicked() {
                    if matches!(edit, Choice::Remove) && !design.scene.parts.is_empty() {
                        self.confirming_removal = true;
                    } else {
                        choice = Some(edit);
                    }
                }
            }
        });
        ui.separator();
        ui.menu_button("Advanced settings", |ui| {
            let Some(part) = design.scene.parts.get(selected) else {
                ui.weak("Select a part to move between plates.");
                return;
            };
            if count == 1 {
                ui.weak("Add another plate to move the selection.");
                return;
            }
            egui::ScrollArea::vertical()
                .max_height(216.)
                .show(ui, |ui| {
                    for n in 1..=count {
                        if n != active
                            && ui.button(format!("Move selection to plate {n}")).clicked()
                        {
                            choice = Some(Choice::Move(part.id.clone(), n));
                            ui.close_menu();
                        }
                    }
                });
        });
        choice
    }
}

impl App {
    pub(super) fn plate_overview(&mut self, ctx: &egui::Context, v: &View) {
        let Some(overview) = &mut self.model_state.overview else {
            return;
        };
        let past = self.model_state.past.as_ref();
        // A response can arrive while the overview is open. Do not apply
        // clicks from the previous version to a new assistant proposal.
        if overview.base != v.base
            || overview.past.as_deref() != past.map(|p| p.rev.as_str())
            || overview.proposal != self.preview.is_some()
            || self.model_state.branch_review.is_some()
        {
            self.model_state.overview = None;
            return;
        }
        let sheet = displayed(v, self.preview.as_ref(), past);
        let Some(choice) = overview.show(ctx, v, &sheet, self.busy, self.selected) else {
            return;
        };
        self.model_state.overview = None;
        let label = match choice {
            Choice::Open(n) => return self.select_plate(n),
            Choice::Add => "Add build plate",
            Choice::Duplicate => "Duplicate build plate",
            Choice::Remove => "Remove build plate",
            Choice::Move(..) => "Move part between plates",
        };
        let base = v.base.clone();
        self.act(label, move |b| {
            anyhow::ensure!(
                b.base()? == base,
                "The draft changed. Review the plates again."
            );
            let mut d = b.design.clone();
            let message = match choice {
                Choice::Add => {
                    d.add_plate()?;
                    "Added plate"
                }
                Choice::Duplicate => {
                    d.duplicate_plate()?;
                    "Duplicated plate"
                }
                Choice::Remove => {
                    d.remove_plate()?;
                    "Removed plate"
                }
                Choice::Move(id, n) => {
                    d.move_part(&id, n)?;
                    "Moved selection"
                }
                Choice::Open(_) => unreachable!(),
            };
            b.draft(d)?;
            Ok(note(message))
        });
    }
}

struct Grid {
    pad: i8,
    width: f32,
    height: f32,
    gap: f32,
    heading: f32,
    columns: usize,
    card_height: f32,
}

impl Grid {
    fn offset(&self, active: usize) -> f32 {
        let row = (active - 1) / self.columns;
        let bottom = self.heading + (row + 1) as f32 * (self.card_height + self.gap);
        (bottom - self.height).max(0.)
    }

    fn new(size: egui::Vec2, count: usize) -> Self {
        let small = size.x < 720. || size.y < 580.;
        let pad: i8 = if small { 14 } else { 25 };
        let margin = if small { 18. } else { 56. } + 2. * f32::from(pad);
        let gap = if small { 11. } else { 17. };
        let heading = if small { 68. } else { 84. };
        let width = (size.x - margin).min(match count {
            1 => 480.,
            2 | 4 => 876.,
            _ => 1136.,
        });
        let columns = count.min(if width >= 885. {
            3
        } else if width >= 537. {
            2
        } else {
            1
        });
        let rows = count.div_ceil(columns) as f32;
        let card_width = (width + gap) / columns as f32 - gap;
        let available_height = size.y - margin;
        let natural = (card_width * 0.8).clamp(236., 356.);
        let card_height = ((available_height - heading) / rows - gap).clamp(178., natural);
        let height = (heading + (gap + card_height) * rows).min(available_height);
        Self {
            pad,
            width,
            height,
            gap,
            heading,
            columns,
            card_height,
        }
    }
}

fn header_row(ui: &Ui, area: Rect, design: &Design, subtitle: &str) -> bool {
    let compact = area.width() < 490.;
    let size = if area.width() < 345. {
        22.
    } else if compact {
        26.
    } else {
        34.
    };
    let back = if compact { 91. } else { 182. };
    let heading = area.with_max_x(area.right() - back - 10.);
    let title = heading.with_max_y(area.top() + area.height() * 0.52);
    let label = "Build plates";
    text(ui, title, Align::Min, label, bold(size), INK);
    let length = ui.fonts(|f| f.layout_no_wrap(label.into(), bold(size), INK).size().x);
    let count = rect(title, length + 12., (title.height() - 30.) / 2., 43., 30.);
    ui.painter().rect_filled(count, 9, SELECTED);
    text(
        ui,
        count,
        Align::Center,
        &design.count().to_string(),
        bold(19.),
        ACTION,
    );
    text(
        ui,
        heading.with_min_y(title.bottom()),
        Align::Min,
        subtitle,
        regular(if compact { 16. } else { 19. }),
        MUTED,
    );
    let back = Rect::from_center_size(area.right_center() - vec2(back * 0.5, 0.), vec2(back, 44.));
    let label = format!("Back to Plate {}", design.plate());
    let r = hit(ui, "back", back, &label);
    surface(ui, &r, false);
    paint_icon(
        ui,
        back.left_center() + vec2(21., 0.),
        "arrow-left",
        22.,
        INK,
    );
    text(
        ui,
        back.with_min_x(back.left() + 39.),
        Align::Min,
        if compact { "Back" } else { &label },
        bold(18.),
        INK,
    );
    r.on_hover_text("Close overview · Esc").clicked()
}

enum Contents<'a> {
    Empty,
    Loading,
    Failed(&'a str),
    Ready(&'a [Object], &'a [String]),
}

struct Card<'a> {
    title: String,
    count: String,
    current: bool,
    view: Contents<'a>,
}

impl Card<'_> {
    fn draw(&self, ui: &Ui, r: egui::Response, design: &Design, scene: &Scene) {
        let area = r.rect;
        let focused = r.hovered() || r.has_focus();
        let fill = if self.current {
            SELECTED
        } else if focused {
            HOVER
        } else {
            INSET
        };
        let outline = if self.current || focused {
            Stroke::new(2., ACTION)
        } else {
            Stroke::new(1.2, LINE)
        };
        let inset = if area.width() > 331. { 17. } else { 12. };
        let top = area.shrink2(vec2(inset, 0.)).with_max_y(area.top() + 49.);
        let footer = area.with_min_y(area.bottom() - 47.);
        let picture = area
            .with_min_y(top.bottom())
            .with_max_y(footer.top() - 8.)
            .shrink2(vec2(10., 0.));
        ui.painter().rect_filled(area, 13, fill);
        ui.painter().rect_filled(
            footer,
            egui::CornerRadius {
                sw: 13,
                se: 13,
                ..Default::default()
            },
            PAPER,
        );
        ui.painter()
            .rect_stroke(area, 13, outline, StrokeKind::Inside);
        let compact = area.width() < 340.;
        text(
            ui,
            top,
            Align::Min,
            &self.title,
            bold(if compact { 20. } else { 23. }),
            INK,
        );
        let trailing = if self.current {
            let chip = Rect::from_center_size(top.right_center() - vec2(38., 0.), vec2(76., 27.));
            ui.painter().rect_filled(chip, 8, ACTION);
            text(ui, chip, Align::Center, "Current", bold(16.), PAPER);
            chip.left() - 5.
        } else {
            paint_icon(
                ui,
                top.right_center() - vec2(11., 0.),
                "arrow-right",
                23.,
                if focused { ACTION } else { MUTED },
            );
            top.right() - 30.
        };
        let left = if compact { 85. } else { 103. };
        text(
            ui,
            top.with_min_x(top.left() + left).with_max_x(trailing),
            Align::Min,
            &self.count,
            regular(if compact { 16. } else { 18. }),
            MUTED,
        );
        let (icon, status, color) = match self.view {
            Contents::Ready(objects, errors) => {
                crate::viewport::plate_thumbnail(ui, picture, objects);
                if errors.is_empty() {
                    (
                        "circle-check",
                        format!("Fits {}", printer_name(&scene.printer)),
                        GREEN,
                    )
                } else {
                    (
                        "triangle-alert",
                        "Check fit".into(),
                        ui.visuals().error_fg_color,
                    )
                }
            }
            Contents::Empty => {
                paint_icon(ui, picture.center(), "layers", 57., MUTED);
                ("minus", "Empty".into(), MUTED)
            }
            Contents::Loading => {
                egui::Spinner::new()
                    .color(ACTION)
                    .paint_at(ui, Rect::from_center_size(picture.center(), vec2(36., 36.)));
                ("scan", "Checking fit…".into(), MUTED)
            }
            Contents::Failed(_) => {
                paint_icon(ui, picture.center(), "triangle-alert", 50., ACTION);
                ("circle-alert", "No preview".into(), ACTION)
            }
        };
        let row = footer.shrink2(vec2(inset, 0.));
        paint_icon(ui, row.left_center() + vec2(10., 0.), icon, 22., color);
        let materials = design.material_order(scene);
        let mut right = row.right();
        let slots = ((row.width() - 146.) / 25.).floor().clamp(2., 6.) as usize;
        let visible = if materials.len() > slots {
            let shown = slots - 1;
            let more = format!("+{}", materials.len() - shown);
            text(
                ui,
                row.with_min_x(right - 32.),
                Align::Max,
                &more,
                regular(15.),
                MUTED,
            );
            right -= 35.;
            shown
        } else {
            materials.len()
        };
        for profile in materials[..visible].iter().rev() {
            if let Some(profile) = design.profiles.get(profile) {
                inspector::color_bead(
                    ui,
                    egui::pos2(right - 10., row.center().y),
                    &profile.color,
                    10.,
                );
                right -= 25.;
            }
        }
        text(
            ui,
            row.with_min_x(row.left() + 29.).with_max_x(right - 3.),
            Align::Min,
            &status,
            bold(17.),
            color,
        );
        r.on_hover_ui(|ui| {
            ui.label(strong(
                format!("Open {}  ·  {}", self.title, self.count),
                18.,
            ));
            for profile in &materials {
                if let Some(profile) = design.profiles.get(profile) {
                    ui.label(&profile.name);
                }
            }
            match self.view {
                Contents::Failed(error) => {
                    ui.colored_label(color, error);
                }
                Contents::Ready(_, errors) => {
                    for error in errors.iter().take(3) {
                        ui.colored_label(color, error);
                    }
                }
                _ => {}
            }
        });
    }
}
