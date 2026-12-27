use super::*;
use crate::{colors::ColorPlan, discovery::Catalog, materials::InlayEdit, viewport::thumbnail};
use egui::{Align2, Pos2};
use layerwork_domain::{Axis, Part};

fn slot(ui: &mut Ui, h: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover())
        .0
}
fn separator(ui: &mut Ui) {
    let r = slot(ui, 1.);
    rule(
        ui,
        r.left_top() + vec2(2., 0.),
        r.right_top() - vec2(2., 0.),
    );
}
fn title(ui: &mut Ui, label: &str, small: bool) {
    let r = slot(ui, if small { 44. } else { 52. });
    text(
        ui,
        rect(r, 6., 0., r.width() - 9., r.height()),
        Align::Min,
        label,
        bold(25.),
        INK,
    );
}

pub(super) fn color_bead(ui: &Ui, center: Pos2, hex: &str, rad: f32) {
    let color = Color32::from_hex(hex).unwrap_or(Color32::GRAY);
    let [r, g, b, _] = color.to_array();
    ui.painter()
        .circle_filled(center + vec2(0., 1.5), rad, Color32::from_black_alpha(20));
    for i in 0..12 {
        let t = i as f32 / 12.;
        let shade = |c: u8| (c as f32 * (0.76 + t * 0.44) + t.powi(4) * 46.).min(255.) as u8;
        ui.painter().circle_filled(
            center - vec2(0.16, 0.36) * (rad * t),
            rad * (1. - t * 0.91),
            Color32::from_rgb(shade(r), shade(g), shade(b)),
        );
    }
    ui.painter()
        .circle_stroke(center, rad, Stroke::new(0.6, Color32::from_black_alpha(60)));
}
fn short_color(name: &str) -> &str {
    name.rsplit_once(" · ").map_or(name, |(_, color)| color)
}

fn source(ui: &mut Ui, source: &crate::document::Source) {
    title(ui, "Source", true);
    let site = [Catalog::MakerWorld, Catalog::Thingiverse]
        .into_iter()
        .find(|s| s.validate(source).is_ok());
    let verified = crate::discovery::public::verified_source(&source.url);
    let label = site.map(Catalog::name).or(verified).unwrap_or("Local file");
    for (i, name) in [label, &source.file_name].into_iter().enumerate() {
        let row = slot(ui, 36.);
        let link = i == 0 && (site.is_some() || verified.is_some());
        let color = if link { ACTION } else { MUTED };
        paint_icon(
            ui,
            row.left_center() + vec2(26., 0.),
            if i == 0 {
                "square-arrow-out-up-right"
            } else {
                "file"
            },
            21.,
            color,
        );
        text(
            ui,
            rect(row, 52., 0., row.width() - 58., 36.),
            Align::Min,
            name,
            if i == 0 { bold(19.) } else { regular(19.) },
            color,
        );
        if link
            && hit(ui, "source", row, "Open source")
                .on_hover_text(&source.url)
                .clicked()
        {
            ui.ctx()
                .open_url(egui::OpenUrl::new_tab(source.url.clone()));
        }
    }
    for (label, detail) in [
        ("Designer", &source.author),
        ("Source version", &source.version),
        ("Original printer", &source.printer),
        ("Original filament", &source.filament),
        ("Original process", &source.process),
        ("License", &source.license),
        ("Terms", &source.restrictions),
        ("Retrieved", &source.retrieved),
    ] {
        if !detail.is_empty() {
            let caption = format!("{label} · {detail}");
            ui.add(
                egui::Label::new(egui::RichText::new(&caption).size(16.).color(MUTED)).truncate(),
            )
            .on_hover_text(caption);
        }
    }
    ui.add_space(14.);
    separator(ui);
}
fn inlay_shape(ui: &mut Ui, d: &Design, pin: &Part) -> Option<InlayEdit> {
    let mut edit = None;
    let current = d.number(pin);
    ui.label(strong("Inlay shape", 19.));
    if item(ui, "circle", "Shoulder ring", current.is_none()) && current.is_some() {
        edit = Some(InlayEdit::Shape(None));
    }
    let row = slot(ui, 45.);
    let step = row.width() / 5.;
    for n in 1..=5u8 {
        let bounds = rect(row, f32::from(n - 1) * step + 2., 1., step - 4., 42.);
        let r = hit(ui, ("digit", n), bounds, &format!("Number {n} inlay"));
        let active = current == Some(n);
        surface(ui, &r, active);
        text(
            ui,
            bounds,
            Align::Center,
            &n.to_string(),
            bold(20.),
            if active { ACTION } else { INK },
        );
        if r.clicked() && !active {
            edit = Some(InlayEdit::Shape(Some(n)));
        }
    }
    let pins = d
        .scene
        .parts
        .iter()
        .filter_map(|p| d.links.get(&p.id))
        .collect::<Vec<_>>();
    if (2..=5).contains(&pins.len())
        && pins
            .iter()
            .enumerate()
            .any(|(i, l)| l.number != Some(i as u8 + 1))
        && item(
            ui,
            "list-ordered",
            &format!("Number pins 1–{}", pins.len()),
            false,
        )
    {
        edit = Some(InlayEdit::NumberPlate);
    }
    if item(ui, "unlink", "Remove inlay", false) {
        edit = Some(InlayEdit::Remove);
    }
    ui.separator();
    edit
}

fn part_title(part: &Part) -> String {
    if is_control(&part.name) {
        format!("{} · Control", name(&part.name))
    } else {
        part.name.clone()
    }
}
impl App {
    fn part_picker(&mut self, ui: &mut Ui, v: &View) {
        let Some(part) = v.design.scene.parts.get(self.selected) else {
            return;
        };
        let row = slot(ui, 61.);
        let label = part_title(part);
        let r = hit(ui, "current part", row, &label);
        surface(ui, &r, true);
        thumbnail(
            ui,
            rect(row, 8., 5., 64., 51.),
            std::slice::from_ref(&v.objects[self.selected]),
        );
        text(
            ui,
            rect(row, 83., 0., row.width() - 125., 61.),
            Align::Min,
            &label,
            bold(21.),
            INK,
        );
        paint_icon(
            ui,
            row.right_center() - vec2(26., 0.),
            "chevron-down",
            26.,
            INK,
        );
        popup(ui, &r, row.width() - 16., |ui| {
            for (n, p) in v.design.scene.parts.iter().enumerate() {
                if item(ui, "box", &part_title(p), self.selected == n) {
                    self.selected = n;
                }
            }
            ui.separator();
            if item(ui, "settings-2", "Part tools", false) {
                self.open_editor(Dialog::Tools);
            }
            if item(ui, "scan", "Fit selection", false) {
                self.camera.fit(v.objects.get(self.selected));
            }
            if item(ui, "boxes", "Fit all parts", false) {
                self.camera.fit_parts();
            }
        });
    }

    fn inspector_menu(&mut self, ui: &Ui, r: &egui::Response, v: &View) {
        popup(ui, r, 273., |ui| {
            if item(ui, "settings-2", "Part tools", false) {
                self.open_editor(Dialog::Tools);
            }
            if let Some(part) = v.design.scene.parts.get(self.selected) {
                if item(
                    ui,
                    "palette",
                    if v.design.colors.contains_key(&part.id) {
                        "Edit color bands"
                    } else {
                        "Split into colors"
                    },
                    false,
                ) {
                    self.color_edit = Some(colors::Editor::new(v, part, &v.objects[self.selected]));
                }
                if matches!(part.shape, Shape::Pin(_))
                    && item(ui, "boxes", "Preview five pin sizes", false)
                {
                    self.five_pin_preview(&part.id);
                }
            }
            if item(ui, "history", "History tools", false) {
                self.open_editor(Dialog::History);
            }
            if v.can_undo && item(ui, "undo-2", "Undo edit", false) {
                self.undo_edit();
            }
            if v.can_redo && item(ui, "redo-2", "Redo edit", false) {
                self.redo_edit();
            }
            if v.dirty && item(ui, "trash-2", "Discard draft…", false) {
                self.open_editor(Dialog::Discard);
            }
        });
    }

    pub(in crate::desktop) fn undo_edit(&mut self) {
        self.act("Undo edit", |b| {
            b.undo()?;
            Ok(note("Edit undone"))
        });
    }
    pub(in crate::desktop) fn redo_edit(&mut self) {
        self.act("Redo edit", |b| {
            b.redo()?;
            Ok(note("Edit restored"))
        });
    }
    pub(in crate::desktop) fn five_pin_preview(&mut self, id: &str) {
        let id = id.to_owned();
        self.stage("Preview five pin variants", move |b| {
            let mut d = b.design.clone();
            d.pin_variants(&id)?;
            let mut review = Review::new(b, "Arrange five shank diameters", d)?;
            review
                .warnings
                .push("This replaces the active plate with five pins.".into());
            Ok(review)
        });
    }

    fn material_row(
        &mut self,
        ui: &mut Ui,
        v: &View,
        part: &Part,
        key: Option<&str>,
        inlay: bool,
        small: bool,
    ) {
        let bounds = slot(ui, if small { 43. } else { 50. }).shrink2(vec2(3., 0.));
        let profile = key.and_then(|id| v.design.profiles.get(id));
        let pin = matches!(part.shape, Shape::Pin(_));
        let label = if let Some(f) = profile {
            let role = if inlay {
                "Inlay"
            } else if pin {
                "Body"
            } else {
                f.family.as_str()
            };
            format!("{role} · {}", short_color(&f.name))
        } else {
            "Inlay · None".to_owned()
        };
        let r = hit(ui, ("stock", inlay), bounds, &label);
        surface(ui, &r, false);
        let center = bounds.left_center() + vec2(29., 0.);
        if let Some(profile) = profile {
            color_bead(ui, center, &profile.color, 13.5);
        } else {
            paint_icon(ui, center, "circle-dashed", 27., MUTED);
        }
        text(
            ui,
            rect(bounds, 63., 0., bounds.width() - 102., bounds.height()),
            Align::Min,
            &label,
            regular(21.),
            INK,
        );
        paint_icon(
            ui,
            bounds.right_center() - vec2(22., 0.),
            "chevron-down",
            24.,
            INK,
        );
        let selected = self.selected;
        popup(ui, &r, bounds.width().max(297.) - 15., |ui| {
            if inlay {
                let attached = v.design.link(&part.id);
                if attached.is_some() {
                    if let Some(edit) = inlay_shape(ui, &v.design, part) {
                        let id = part.id.clone();
                        self.stage("Preview pin inlay", move |b| b.inlay_preview(&id, edit));
                    }
                }
                let mut shown = 0;
                for link in v.stock.links().iter().filter(|link| {
                    link.printer == v.design.scene.printer
                        && link.members.iter().all(|id| v.stock.is_available(id))
                }) {
                    let [Some(a), Some(b)] = link.members.each_ref().map(|id| v.stock.profile(id))
                    else {
                        continue;
                    };
                    let title = format!("{} + {}", short_color(&a.name), short_color(&b.name));
                    let active = attached.is_some_and(|l| l.id == link.id);
                    if item(ui, "link", &title, active) && !active {
                        let id = link.id.clone();
                        self.stage("Preview linked filament", move |b| {
                            b.link_preview(&id, selected, false, false)
                        });
                    }
                    shown += 1;
                }
                if shown == 0 && attached.is_none() {
                    ui.label("Link two compatible filaments from your shelf for an inlay.");
                }
                if let Some(link) = attached.filter(|l| v.stock.links().contains(l)) {
                    if item(ui, "pencil", "Edit linked profile", false) {
                        self.filaments.edit_link(link);
                        self.panel = Panel::Materials;
                    }
                }
                if item(ui, "circle-plus", "Link filaments", false) {
                    let id = if v.stock.is_available(&part.material) {
                        part.material.as_str()
                    } else {
                        ""
                    };
                    self.filaments.start_link(
                        id,
                        v.design.scene.printer,
                        v.stock.process_for(
                            v.design.hardware.get(v.design.scene.printer),
                            v.design.process.as_ref(),
                        ),
                    );
                    self.panel = Panel::Materials;
                }
            } else {
                ui.label(strong("Available filaments", 19.));
                let mut count = 0;
                for (f, spool) in colors::choices(v) {
                    let active = f.id == part.material
                        && !v.design.colors.contains_key(&part.id)
                        && !v.design.links.contains_key(&part.id);
                    let label = colors::choice_name(f, spool);
                    let (row, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 45.), Sense::click());
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::SelectableLabel,
                            ui.is_enabled(),
                            active,
                            &label,
                        )
                    });
                    if active || response.hovered() || response.has_focus() {
                        ui.painter().rect_filled(row, 7, SELECTED);
                    }
                    color_bead(ui, row.left_center() + vec2(19., 0.), &f.color, 12.);
                    text(
                        ui,
                        rect(row, 42., 0., row.width() - 46., 45.),
                        Align::Min,
                        &label,
                        regular(18.),
                        INK,
                    );
                    if response.on_hover_text(colors::details(f, spool)).clicked() && !active {
                        self.one_color(part, &f.id);
                    }
                    count += 1;
                }
                if count == 0 {
                    ui.label(
                        "Add a compatible spool in Filaments or restore one in Colors & trays.",
                    );
                }
                if item(ui, "palette", "Split into colors", false) {
                    self.color_edit = Some(colors::Editor::new(v, part, &v.objects[selected]));
                }
            }
            ui.separator();
            if item(ui, "spool", "Colors & trays", false) {
                self.open_inventory();
            }
        });
    }

    fn one_color(&mut self, part: &Part, revision: &str) {
        let id = part.id.clone();
        let plan = ColorPlan {
            axis: Axis::Z,
            offsets_mm: vec![],
            profiles: vec![revision.to_owned()],
        };
        self.stage("Preview part color", move |b| b.color_preview(&id, &plan));
    }

    fn parts_form(&mut self, ui: &mut Ui, v: &View) -> bool {
        ui.spacing_mut().item_spacing.y = 0.;
        let header = slot(ui, 43.);
        text(
            ui,
            rect(header, 6., 0., header.width() - 125., 43.),
            Align::Min,
            "Parts on plate",
            bold(25.),
            INK,
        );
        for (index, (label, icon, enabled)) in [
            ("Undo", "undo-2", v.can_undo),
            ("Redo", "redo-2", v.can_redo),
        ]
        .into_iter()
        .enumerate()
        {
            let cell = rect(
                header,
                header.width() - 122. + index as f32 * 38.,
                0.,
                38.,
                42.,
            );
            let button = ui
                .add_enabled_ui(enabled && !v.readonly, |ui| hit(ui, icon, cell, label))
                .inner;
            let ink = if !button.enabled() {
                LINE
            } else if button.hovered() || button.has_focus() {
                ACTION
            } else {
                MUTED
            };
            paint_icon(ui, cell.center(), icon, 22., ink);
            if button.on_hover_text(label).clicked() {
                if index == 0 {
                    self.undo_edit();
                } else {
                    self.redo_edit();
                }
            }
        }
        let menu = hit(
            ui,
            "part-tools",
            rect(header, header.width() - 46., 0., 46., 42.),
            "Part tools",
        );
        paint_icon(
            ui,
            menu.rect.center(),
            "ellipsis",
            24.,
            if menu.hovered() || menu.has_focus() {
                ACTION
            } else {
                MUTED
            },
        );
        self.inspector_menu(ui, &menu, v);
        menu.on_hover_text("Part tools, colors, history and undo");
        self.cad_ui(ui, v);
        ui.add_space(11.);
        let import = slot(ui, 52.);
        let r = hit(ui, "import", import, "Import part");
        ui.painter().rect_filled(
            import,
            10,
            if r.hovered() || r.has_focus() {
                crate::skin::ACTION_HOVER
            } else {
                ACTION
            },
        );
        let center = import.center();
        paint_icon(ui, center - vec2(75., 0.), "box", 29., PAPER);
        ui.painter().text(
            center,
            Align2::CENTER_CENTER,
            "Import part",
            bold(20.),
            PAPER,
        );
        paint_icon(ui, center + vec2(78., 0.), "arrow-right", 29., PAPER);
        if r.clicked() {
            self.panel = Panel::Catalog;
        }
        ui.add_space(12.);
        self.part_picker(ui, v);
        if let Some(part) = v.design.scene.parts.get(self.selected) {
            ui.add_space(8.);
            ui.add_enabled_ui(!v.readonly && !self.busy, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.;
                    let w = (ui.available_width() - 12.) / 3.;
                    let icon = |icon| if w >= 109. { icon } else { "" };
                    if action(ui, "Move", icon("move"), w - 8., 38., false).clicked() {
                        self.start_placement(v, false);
                    }
                    if action(ui, "Duplicate", icon("copy"), w + 16., 38., false).clicked() {
                        self.start_placement(v, true);
                    }
                    if action(ui, "Delete", icon("trash-2"), w - 8., 38., false).clicked() {
                        let id = part.id.clone();
                        let name = part.name.clone();
                        let base = v.base.clone();
                        self.stage("Preview part removal", move |b| {
                            anyhow::ensure!(
                                base == b.base()?,
                                "The project changed. Select the part again."
                            );
                            let mut review =
                                b.edit_preview(layerwork_domain::Edit::Remove { id })?;
                            review.title = format!("Delete {name}");
                            Ok(review)
                        });
                    }
                });
            });
        }
        ui.add_space(12.);
        separator(ui);
        let Some(part) = v.design.scene.parts.get(self.selected) else {
            title(ui, "Create a part", false);
            ui.spacing_mut().item_spacing.y = 9.;
            self.operations(ui, v);
            return false;
        };
        let src = v.design.source(&part.id);
        let small = src.is_some();
        if let Some(src) = src {
            source(ui, src);
        }
        ui.add_space(if small { 2. } else { 6. });
        let edit = self.dimensions(ui, v, part, small);
        ui.add_space(if self.model_state.size_folded {
            6.
        } else if small {
            10.
        } else {
            13.
        });
        separator(ui);
        let pin = matches!(part.shape, Shape::Pin(_));
        ui.add_space(if small { 2. } else { 4. });
        title(
            ui,
            if pin || v.design.colors.contains_key(&part.id) {
                "Materials"
            } else {
                "Material"
            },
            small,
        );
        ui.add_space(7.);
        if v.design.colors.contains_key(&part.id) {
            ui.spacing_mut().item_spacing.y = 9.;
            self.color_summary(ui, v, part);
        } else {
            self.material_row(ui, v, part, Some(&part.material), false, small);
            if pin {
                ui.add_space(11.);
                self.material_row(
                    ui,
                    v,
                    part,
                    v.design.link(&part.id).map(|l| l.members[1].as_str()),
                    true,
                    small,
                );
            }
        }
        ui.add_space(10.);
        edit
    }

    pub(super) fn parts(&mut self, ui: &mut Ui, v: &View) {
        let bounds = ui.max_rect();
        if self.preview.is_some() || self.color_edit.is_some() {
            let mut content = zone(ui, "edit", bounds.shrink2(vec2(5., 0.)));
            egui::ScrollArea::vertical()
                .id_salt(("editor", self.preview.is_some()))
                .show(&mut content, |ui| {
                    if self.preview.is_some() {
                        self.review_ui(ui);
                        self.color_strip(ui, v);
                    } else {
                        self.edit_colors(ui, v);
                    }
                });
            return;
        }
        let mut fields = zone(
            ui,
            "part-form",
            rect(bounds, 3., 0., bounds.width() - 6., bounds.height() - 95.),
        );
        let changed = egui::ScrollArea::vertical()
            .id_salt(("dimensions", v.design.plate(), self.selected))
            .auto_shrink([false, false])
            .show(&mut fields, |ui| self.parts_form(ui, v))
            .inner;
        let footer = rect(bounds, 4., bounds.height() - 72., bounds.width() - 8., 55.);
        let mut bottom = zone(ui, "actions", footer);
        if changed {
            let w = footer.width();
            bottom.horizontal(|ui| {
                if action(ui, "Preview edit", "scan", w - 106., 55., true).clicked() {
                    self.preview_size();
                }
                if action(ui, "Reset", "", 95., 55., false).clicked() {
                    self.model_state.size = None;
                }
            });
        } else if action(
            &mut bottom,
            "Save checkpoint",
            "bookmark",
            footer.width(),
            55.,
            true,
        )
        .clicked()
        {
            self.open_editor(Dialog::Checkpoint);
        }
    }
}
