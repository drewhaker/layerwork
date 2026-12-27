//! The shelf contains current spools. History keeps older revisions accessible.
pub(super) mod inheritance;
mod links;
mod shelf;
use super::*;
use crate::skin;
use egui::{pos2, vec2, Align, Align2, Layout, Rect, Sense, Stroke, Ui};

#[derive(Clone, Copy, Default, PartialEq)]
enum Sort {
    #[default]
    Color,
    Name,
    Recent,
}

#[derive(Default)]
pub(super) struct Browser {
    selected: String,
    edit: Option<inheritance::Edit>,
    query: String,
    order: Sort,
    linked: bool,
    links: links::State,
    last_tab: Option<Tab>,
}

impl Browser {
    pub(super) fn select(&mut self, id: &str) {
        self.selected = id.to_owned();
        self.query.clear();
        self.linked = false;
        self.last_tab = None;
    }

    fn workspace_scroll(&mut self, tab: Tab) -> egui::ScrollArea {
        let previous = self.last_tab.replace(tab);
        // A new form must not inherit the scroll position of its last Save
        // button. Back to the shelf keeps the user's place in the details.
        let opening = previous.is_none() || (previous != Some(tab) && tab != Tab::Library);
        let scroll = egui::ScrollArea::vertical()
            .id_salt(("filament-workspace", tab))
            .auto_shrink([false, false]);
        if opening {
            scroll.vertical_scroll_offset(0.)
        } else {
            scroll
        }
    }

    fn visible<'a>(&self, stock: &'a Stock) -> Vec<&'a Filament> {
        let query = self.query.trim().to_lowercase();
        let mut rows: Vec<_> = stock
            .palette()
            .filter_map(|(f, spool)| {
                let matches = |s: &str| s.to_lowercase().contains(&query);
                (query.is_empty()
                    || [&f.name, &f.family, &f.color, &spool.spool_label]
                        .into_iter()
                        .any(|s| matches(s))
                    || f.settings.as_ref().is_some_and(|s| {
                        let c = &s.claims;
                        [&c.material, &c.color, &c.manufacturer, &c.line, &c.product]
                            .into_iter()
                            .any(|s| matches(s))
                    }))
                .then_some(f)
            })
            .collect();
        match self.order {
            Sort::Color => rows.sort_by_cached_key(|f| {
                let rgb = color(f);
                let hsv = egui::ecolor::Hsva::from(rgb);
                // A small warm or cool cast on white or black should not
                // place the spool between saturated colors in the spectrum.
                let spread = rgb.r().max(rgb.g()).max(rgb.b()) - rgb.r().min(rgb.g()).min(rgb.b());
                if spread <= 12 || hsv.s < 0.08 || hsv.v < 0.01 {
                    (3600, ((1. - hsv.v) * 255.) as u16)
                } else {
                    ((hsv.h * 3600.) as u16, 0)
                }
            }),
            Sort::Name => rows.sort_by_cached_key(|f| f.name.to_lowercase()),
            Sort::Recent => {} // The library already returns newest first.
        }
        rows
    }
}

fn color(f: &Filament) -> Color32 {
    Color32::from_hex(&f.color).unwrap_or(Color32::GRAY)
}

fn product(f: &Filament) -> &str {
    f.name
        .rsplit_once('·')
        .map_or(f.name.as_str(), |(name, _)| name.trim())
}

fn shade(f: &Filament) -> &str {
    f.settings
        .as_ref()
        .map(|s| s.claims.color.trim())
        .filter(|s| !s.is_empty())
        .or_else(|| f.name.rsplit_once('·').map(|(_, name)| name.trim()))
        .filter(|s| !s.is_empty())
        .unwrap_or(&f.color)
}

fn search(ui: &mut Ui, text: &mut String, width: f32) {
    let width = width.min(ui.available_width());
    let input = egui::TextEdit::singleline(text)
        .hint_text("Search filaments…")
        .vertical_align(Align::Center)
        .margin(egui::Margin {
            left: 48,
            right: 9,
            top: 5,
            bottom: 5,
        })
        .desired_width(width - 57.);
    let r = ui.add_sized([width, 44.], input);
    skin::paint_icon(
        ui,
        r.rect.left_center() - vec2(24., 0.),
        "search",
        24.,
        skin::MUTED,
    );
}

impl App {
    pub(super) fn materials(&mut self, ui: &mut Ui, v: &LibraryView<'_>) {
        // Keep the actual shelf and its scroll position beneath the wizard.
        let tab = match self.filaments.tab {
            Tab::Profile => Tab::Library,
            tab => tab,
        };
        let margin = ((ui.available_width() * 0.02) as i8).clamp(10, 28);
        let scroll = self.filaments.browser.workspace_scroll(tab);
        scroll.show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin {
                    left: margin,
                    right: margin,
                    top: 20,
                    bottom: 8,
                })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if tab != Tab::Library && !(tab == Tab::Pair && ui.available_width() >= 1060.) {
                        ui.horizontal_wrapped(|ui| {
                            if skin::action(ui, "Filaments", "arrow-left", 0., 44., false).clicked()
                            {
                                self.filaments.tab = Tab::Library;
                            }
                            let heading = match tab {
                                Tab::Revisions => "Profile revisions",
                                Tab::Inventory => "Colors & trays",
                                Tab::Process => "Processes",
                                Tab::Pair => "Linked profiles",
                                Tab::Library | Tab::Profile => unreachable!(),
                            };
                            ui.label(skin::strong(heading, 30.));
                            self.tools_menu(ui, v);
                        });
                        ui.separator();
                    }
                    match tab {
                        Tab::Library | Tab::Profile => self.library_ui(ui, v),
                        Tab::Revisions => self.revisions_ui(ui, v),
                        Tab::Inventory => self.inventory_ui(ui, v),
                        Tab::Process => self.process_ui(ui, v),
                        Tab::Pair => self.link_ui(ui, v),
                    }
                });
        });
    }

    fn tools_menu(&mut self, ui: &mut Ui, v: &LibraryView<'_>) {
        ui.menu_button(skin::icon("ellipsis", 24.), |ui| {
            for (tab, title) in [
                (Tab::Inventory, "Colors & trays"),
                (Tab::Revisions, "Profile revisions"),
                (Tab::Process, "Processes"),
                (Tab::Pair, "Linked profiles"),
            ] {
                if ui.button(title).clicked() {
                    let editor = &mut self.filaments;
                    if tab == Tab::Pair && editor.link.members.iter().all(String::is_empty) {
                        editor.start_link("", v.printer, v.process());
                    }
                    editor.tab = tab;
                    ui.close_menu();
                }
            }
            if ui.button("Scan box photo").clicked() {
                self.start_library_scan();
                ui.close_menu();
            }
        })
        .response
        .on_hover_text("Filament tools and history");
    }

    fn library_header(&mut self, ui: &mut Ui, v: &LibraryView<'_>) {
        let width = ui.available_width();
        let wide = width >= 880.;
        ui.horizontal(|ui| {
            ui.label(skin::strong("Filaments", if wide { 38. } else { 30. }));
            if wide {
                ui.add_space(17.);
                self.library_filter(ui, (width - 686.).clamp(175., 336.));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.tools_menu(ui, v);
                if width > 1160. && skin::action(ui, "Scan", "camera", 0., 44., false).clicked() {
                    self.start_library_scan();
                }
            });
        });
        if width < 450. {
            self.library_filter(ui, width);
        } else if !wide {
            ui.horizontal(|ui| self.library_filter(ui, width - 222.));
        }
    }

    fn library_filter(&mut self, ui: &mut Ui, width: f32) {
        let b = &mut self.filaments.browser;
        search(ui, &mut b.query, width);
        let options = [
            (Sort::Color, "Sort by color"),
            (Sort::Name, "Sort by name"),
            (Sort::Recent, "Newest first"),
        ];
        let label = options.iter().find(|(o, _)| *o == b.order).unwrap().1;
        egui::ComboBox::from_id_salt("filament-sort")
            .width(212.)
            .icon(|ui, r, _, _, _| skin::paint_icon(ui, r.center(), "chevron-down", 22., skin::INK))
            .selected_text(format!("{}   {label}", skin::glyph("palette")))
            .show_ui(ui, |ui| {
                for (order, name) in options {
                    ui.selectable_value(&mut b.order, order, name);
                }
            });
    }

    pub(in crate::desktop) fn can_guide_filament(&self) -> bool {
        self.filaments.tab == Tab::Library && self.filaments.browser.edit.is_none()
    }

    fn library_ui(&mut self, ui: &mut Ui, v: &LibraryView<'_>) {
        if self.tutorial.temperature.is_some() {
            self.filaments.browser.linked = false;
        }
        self.library_header(ui, v);
        let b = &mut self.filaments.browser;
        let rows = b.visible(v.stock);
        if !rows.iter().any(|f| f.id == b.selected) {
            let assigned = v.part(self.selected).map(|p| p.material.as_str());
            if let Some(f) = rows
                .iter()
                .find(|f| Some(f.id.as_str()) == assigned)
                .or_else(|| rows.first())
            {
                b.selected.clone_from(&f.id);
            }
        }
        let add = b.shelf(ui, &rows, v.stock);
        if add {
            self.filaments.edit(
                Filament {
                    name: String::new(),
                    ..Default::default()
                },
                None,
            );
            return;
        }
        let Some(f) = rows.into_iter().find(|f| f.id == b.selected) else {
            let searching = !b.query.trim().is_empty();
            if self.tutorial.temperature.is_some() {
                ui.label("Temperature controls need a visible color. Clear search, restore an existing color under Colors & trays, or choose Add new and Enter manually.");
                if ui.button("Exit").clicked() {
                    self.tutorial.temperature = None;
                }
            }
            ui.label(skin::strong(
                if searching {
                    "No matching filaments"
                } else {
                    "Your shelf is empty"
                },
                29.,
            ));
            if searching {
                if ui.button("Clear search").clicked() {
                    b.query.clear();
                }
            } else {
                ui.label("Add a filament, scan a label, or restore a color from Colors & trays. Your library is shared across projects.");
                ui.horizontal_wrapped(|ui| {
                    if skin::action(ui, "Scan box photo", "camera", 0., 46., true).clicked() {
                        self.start_library_scan();
                    }
                    if skin::action(ui, "Colors & trays", "boxes", 0., 46., false).clicked() {
                        self.filaments.tab = Tab::Inventory;
                    }
                });
            }
            return;
        };
        let identity = v
            .stock
            .revisions
            .iter()
            .find(|row| row.id == f.id)
            .map(|row| &row.filament_id);
        let revisions: std::collections::BTreeSet<_> = v
            .stock
            .revisions
            .iter()
            .filter(|row| Some(&row.filament_id) == identity)
            .map(|row| &row.id)
            .collect();
        let links: Vec<_> = v
            .stock
            .links
            .iter()
            .filter(|l| l.members.iter().any(|id| revisions.contains(id)))
            .collect();
        tabs(ui, &mut b.linked, links.len());
        if b.linked {
            self.linked_cards(ui, v, f, &links);
        } else {
            self.details(ui, v, f);
        }
    }

    fn details(&mut self, ui: &mut Ui, v: &LibraryView<'_>, f: &Filament) {
        let width = ui.available_width();
        let wide = width >= 670.;
        let x = f.properties();
        ui.horizontal(|ui| {
            let edit = if wide { 115. } else { 78. };
            ui.allocate_ui_with_layout(
                vec2(width - edit - 10., 46.),
                Layout::left_to_right(Align::Center).with_main_wrap(true),
                |ui| {
                    ui.set_min_width(width - edit - 10.);
                    ui.label(skin::strong(product(f), if wide { 35. } else { 25. }));
                    if wide {
                        ui.add_space(14.);
                    }
                    swatch(ui, f);
                    ui.label(RichText::new(shade(f)).size(if wide { 22. } else { 18. }));
                },
            );
            if skin::action(
                ui,
                "Edit",
                if wide { "pencil" } else { "" },
                edit,
                46.,
                false,
            )
            .clicked()
            {
                self.filaments.edit(f.clone(), Some(f.id.clone()));
            }
        });
        self.inheritance_controls(ui, v.stock, f);
        let flow = format!("{} mm³/s", x.tuning.max_volumetric_mm3_s);
        let diameter = format!("{} mm", x.diameter_mm);
        let material = if x.claims.material.trim().is_empty() {
            &f.family
        } else {
            &x.claims.material
        };
        let colour = if shade(f) == f.color {
            f.color.clone()
        } else {
            format!("{} {}", shade(f), f.color)
        };
        let temperature = |target: u16, first: u16, range: Option<Range>| {
            let mut value = range.map_or_else(
                || format!("{target} °C"),
                |r| format!("{}–{} °C · {target} °C target", r.min, r.max),
            );
            if first != target {
                value.push_str(&format!(" · {first} °C first layer"));
            }
            value
        };
        let nozzle = temperature(f.nozzle_c, x.tuning.first_nozzle_c, x.claims.nozzle);
        let bed = temperature(f.bed_c, x.tuning.first_bed_c, x.claims.bed);
        let speed = x
            .claims
            .speed
            .map_or_else(|| "Unknown".to_owned(), |r| format!("{} mm/s", r.max));
        let wall = x
            .wall_limit_mm_s
            .map_or_else(|| "Unknown".to_owned(), |n| format!("{n} mm/s"));
        let rows = [
            ("Material", material.as_str()),
            ("Diameter", &diameter),
            ("Color", &colour),
            ("Nozzle", &nozzle),
            ("Bed", &bed),
            ("Max speed", &speed),
            ("Outer wall", &wall),
            ("Max flow", &flow),
        ];
        let paint = |ui: &mut Ui| {
            let w = ui.available_width();
            let h = if wide {
                (width * 0.21).clamp(228., 290.)
            } else {
                160.
            };
            let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            spool::paint(
                ui,
                Rect::from_center_size(rect.center(), vec2(0.9 * h, h)),
                color(f),
            );
        };
        if wide {
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    vec2(width * 0.36, 0.),
                    Layout::top_down(Align::Center),
                    paint,
                );
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width() - 15.);
                    facts(ui, &rows);
                });
            });
        } else {
            paint(ui);
            facts(ui, &rows);
        }
        if let Some(design) = v.design {
            if let Err(reason) = f.check_print_speeds(&design.effective_process()) {
                ui.colored_label(ui.visuals().warn_fg_color, reason.to_string());
            }
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if let (Some(p), Some(design)) = (v.part(self.selected), v.design) {
                ui.label(format!("{} · Plate {}", p.name, design.plate()));
                self.assign_actions(ui, f);
            }
            if ui
                .button(format!(
                    "Revision history  {}",
                    skin::glyph("chevron-right")
                ))
                .clicked()
            {
                self.filaments.tab = Tab::Revisions;
            }
        });
    }
}

fn facts(ui: &mut Ui, rows: &[(&str, &str)]) {
    let width = ui.available_width();
    let size = if width >= 510. { 21. } else { 18. };
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.;
        for (i, (key, value)) in rows.iter().enumerate() {
            let r = ui
                .horizontal(|ui| {
                    ui.set_min_height(43.);
                    ui.allocate_ui_with_layout(
                        vec2(width * 0.32, 42.),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.set_min_width(width * 0.32);
                            ui.add(egui::Label::new(skin::strong(*key, size)).wrap());
                        },
                    );
                    ui.add(egui::Label::new(RichText::new(*value).size(size)).wrap());
                })
                .response
                .rect;
            if i + 1 < rows.len() {
                ui.painter().hline(
                    r.left()..=r.left() + width,
                    r.bottom(),
                    Stroke::new(1.2, skin::LINE),
                );
            }
        }
    });
}

fn tabs(ui: &mut Ui, linked: &mut bool, count: usize) {
    let w = ui.available_width();
    let title = if w < 360. {
        format!("Linked ({count})")
    } else {
        format!("Linked profiles ({count})")
    };
    let (line, _) = ui.allocate_exact_size(vec2(w, 49.), Sense::hover());
    ui.painter()
        .hline(line.x_range(), line.bottom(), Stroke::new(1.2, skin::LINE));
    let start = line.left();
    let left = 118_f32.min(w * 0.35);
    for (is_link, text, x, width) in [
        (false, "Details", start, left),
        (
            true,
            title.as_str(),
            start + left + 8.,
            235_f32.min(w - left - 8.),
        ),
    ] {
        let r = Rect::from_min_size(pos2(x, line.top()), vec2(width, 45.));
        let response = ui
            .interact(r, ui.id().with(("filament-tab", is_link)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if response.clicked() {
            *linked = is_link;
        }
        let active = *linked == is_link;
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                ui.is_enabled(),
                active,
                text,
            )
        });
        if active || response.hovered() || response.has_focus() {
            ui.painter()
                .rect_filled(r, 9., if active { skin::SELECTED } else { skin::HOVER });
        }
        if active {
            ui.painter()
                .hline(r.x_range(), line.bottom(), Stroke::new(3., skin::ACTION));
        }
        let size = if w < 400. { 18. } else { 22. };
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            text,
            if active {
                skin::bold(size)
            } else {
                skin::regular(size)
            },
            skin::INK,
        );
    }
    ui.add_space(11.);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_form_opens_at_the_top_and_back_keeps_the_shelf_position() {
        let ctx = egui::Context::default();
        skin::install(&ctx);
        let mut browser = Browser::default();
        let frame = |browser: &mut Browser, tab, offset: Option<f32>| {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(320., 400.))),
                ..Default::default()
            };
            let mut y = -1.;
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let mut scroll = browser.workspace_scroll(tab);
                    if let Some(value) = offset {
                        scroll = scroll.vertical_scroll_offset(value);
                    }
                    y = scroll.show(ui, |ui| ui.add_space(1800.)).state.offset.y;
                });
            });
            y
        };
        assert_eq!(frame(&mut browser, Tab::Library, Some(280.)), 280.);
        for form in [Tab::Profile, Tab::Inventory, Tab::Pair] {
            assert_eq!(frame(&mut browser, form, Some(950.)), 950.);
            assert_eq!(frame(&mut browser, form, None), 950.);
            assert_eq!(frame(&mut browser, Tab::Library, None), 280.);
            assert_eq!(frame(&mut browser, form, None), 0.);
        }
        browser.select("newly-saved");
        assert_eq!(frame(&mut browser, Tab::Library, None), 0.);
    }

    #[test]
    fn shelf_filters_real_stock_and_sorts_hues_before_neutrals() -> Result<()> {
        let home = tempfile::tempdir()?;
        let b = Bench::create(&home.path().join("rack"), true, home.path())?;
        let mut browser = Browser::default();
        assert!(browser.visible(&Stock::read(&b)?).is_empty());
        let mut ids = vec![];
        for (name, color) in [
            ("Midnight", "#17171a"),
            ("Blue", "#0033ff"),
            ("Snow", "#f4f3ea"),
            ("Lagoon", "#388b85"),
            ("Coral", "#ff5544"),
        ] {
            ids.push(b.save_profile(Filament {
                name: name.into(),
                color: color.into(),
                ..Filament::default()
            })?);
        }
        let first = Stock::read(&b)?;
        let mut spool = first
            .palette()
            .find(|(f, _)| f.id == ids[3])
            .unwrap()
            .1
            .clone();
        spool.spool_label = "Left bin".into();
        b.lib.save_stock(&spool)?;
        let stock = Stock::read(&b)?;
        let names = |state: &Browser| {
            state
                .visible(&stock)
                .iter()
                .map(|f| f.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(&browser),
            ["Coral", "Lagoon", "Blue", "Snow", "Midnight"]
        );
        browser.order = Sort::Name;
        assert_eq!(
            names(&browser),
            ["Blue", "Coral", "Lagoon", "Midnight", "Snow"]
        );
        browser.order = Sort::Recent;
        assert_eq!(names(&browser)[0], "Coral");
        for query in ["LAGOO", " Left BIN ", "#388B"] {
            browser.query = query.to_owned();
            assert_eq!(names(&browser), ["Lagoon"]);
        }
        spool.available = false;
        b.lib.save_stock(&spool)?;
        assert!(browser.visible(&Stock::read(&b)?).is_empty());
        browser.select(&ids[1]);
        assert!(browser.query.is_empty());
        Ok(())
    }

    #[test]
    fn paging_a_full_shelf_retains_selection_and_fits_narrow_windows() -> Result<()> {
        let home = tempfile::tempdir()?;
        let b = Bench::create(&home.path().join("rack"), true, home.path())?;
        for n in 0..15 {
            b.save_profile(Filament {
                name: format!("PLA · Shelf {n}"),
                ..Filament::default()
            })?;
        }
        let stock = Stock::read(&b)?;
        let mut browser = Browser::default();
        let rows = browser.visible(&stock);
        let label = &rows[14].name;
        browser.select(&rows[14].id);
        for width in [320., 640., 1459.] {
            let ctx = egui::Context::default();
            skin::install(&ctx);
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 500.))),
                ..Default::default()
            };
            let out = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let available = ui.available_width();
                    assert!(!browser.shelf(ui, &rows, &stock));
                    assert!(ui.min_rect().width() <= available + 1.);
                });
            });
            assert!(out
                .shapes
                .iter()
                .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text() == label)));
        }
        Ok(())
    }
}
