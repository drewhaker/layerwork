//! Start imports over the current plate. Only external model files need a
//! picker. Choosing a destination here never changes the project location.
use super::widgets::{hit, item, popup, rect, rule, surface, text, zone};
use super::*;
use crate::{
    discovery::{self, Catalog},
    document::Source,
    skin::{action, bold, paint_icon, regular, strong, GREEN, LINE, MINT, MUTED, PAPER},
};
use egui::{vec2, Align, Align2, Rect, Sense, Stroke, StrokeKind, Ui};

mod gallery;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    Site(Catalog),
    File,
    #[default]
    Examples,
}
impl Tab {
    fn site(self) -> Option<Catalog> {
        match self {
            Self::Site(site) => Some(site),
            _ => None,
        }
    }
}
pub(super) struct Search {
    tab: Tab,
    gallery: gallery::Gallery,
    query: String,
    source: Source,
    confirmed: bool,
    path: String,
    scale: f64,
    paste: bool,
    pub(super) plate: Option<usize>,
}
impl Default for Search {
    fn default() -> Self {
        Self {
            tab: Tab::default(),
            gallery: Default::default(),
            query: String::new(),
            source: Source {
                retrieved: discovery::today(),
                ..Default::default()
            },
            confirmed: false,
            path: String::new(),
            scale: 1.,
            paste: false,
            plate: None,
        }
    }
}

impl Search {
    pub(super) fn new_file(search: bool) -> Self {
        Self {
            tab: if search {
                Tab::Site(Catalog::MakerWorld)
            } else {
                Tab::File
            },
            ..Default::default()
        }
    }

    pub(super) fn choose(&mut self, path: String) {
        self.confirmed = false;
        self.path = path;
        self.scale = 1.;
        self.paste = false;
    }

    fn tabs(&mut self, ui: &Ui, row: Rect) {
        let tabs = [
            (Tab::Examples, "Examples", "shapes"),
            (Tab::Site(Catalog::MakerWorld), "MakerWorld", "box"),
            (Tab::Site(Catalog::Thingiverse), "Thingiverse", "circle"),
            (Tab::File, "Local file", "file"),
        ];
        let count = if row.width() < 480. { 2 } else { 4 };
        let w = (row.width() + 2.) / count as f32;
        let height = if count == 2 {
            (row.height() - 2.) / 2.
        } else {
            row.height()
        };
        let small = w < 174.;
        for (i, (tab, label, symbol)) in tabs.into_iter().enumerate() {
            let r = rect(
                row,
                (i % count) as f32 * w,
                (i / count) as f32 * (height + 2.),
                w - 2.,
                height,
            );
            let btn = hit(ui, label, r, label);
            let selected = self.tab == tab;
            if btn.clicked() && !selected {
                self.tab = tab;
                self.confirmed = false;
            }
            let base = if selected {
                Color32::from_rgb(0, 128, 90)
            } else if btn.hovered() || btn.has_focus() {
                MINT
            } else {
                Color32::from_rgb(246, 247, 250)
            };
            let edge = if btn.has_focus() || selected {
                TEAL
            } else {
                Color32::from_rgb(195, 204, 217)
            };
            ui.painter()
                .rect(r, 9, base, Stroke::new(1.15, edge), StrokeKind::Inside);
            let thing = tab == Tab::Site(Catalog::Thingiverse);
            let fg = if selected {
                PAPER
            } else if thing {
                Color32::from_rgb(22, 62, 216)
            } else {
                INK
            };
            let font = if small {
                bold(15.5)
            } else if tab == Tab::File && !selected {
                regular(22.)
            } else {
                bold(22.)
            };
            let width = ui.fonts(|f| f.layout_no_wrap(label.into(), font.clone(), fg).size().x);
            if small {
                text(ui, r.shrink(2.), Align::Center, label, font, fg);
            } else {
                let center = r.center() - vec2(width / 2. + 6., 0.);
                paint_icon(ui, center, symbol, 30., fg);
                if thing {
                    ui.painter()
                        .text(center, Align2::CENTER_CENTER, "T", bold(18.), fg);
                }
                text(
                    ui,
                    r.translate(vec2(19., 0.)).shrink2(vec2(21., 0.)),
                    Align::Center,
                    label,
                    font,
                    fg,
                );
            }
            btn.on_hover_text(label);
        }
    }

    fn destination(&mut self, ui: &Ui, v: &View, row: Rect) {
        rule(ui, row.left_top(), row.right_top());
        let small = row.width() < 560.;
        let label_width = if small { 0. } else { 148. };
        if !small {
            text(
                ui,
                rect(row, 5., 4., 139., row.height() - 4.),
                Align::Min,
                "Destination",
                bold(23.),
                INK,
            );
        }
        let name = format!("{}   /   {}   /", v.name, v.branch);
        let font = regular(if small { 17. } else { 21. });
        let width = ui.fonts(|f| f.layout_no_wrap(name.clone(), font.clone(), INK).size().x);
        let left = (label_width + width + 18.).min(row.width() - 135.);
        text(
            ui,
            rect(
                row,
                label_width,
                4.,
                left - label_width - 10.,
                row.height() - 4.,
            ),
            Align::Min,
            &name,
            font,
            MUTED,
        );
        let plate = self.plate.get_or_insert(v.design.plate());
        *plate = (*plate).clamp(1, v.design.count());
        let choice = rect(row, left, 10., 133., 44.);
        let caption = format!("Plate {plate}");
        let r = hit(ui, "destination", choice, &caption);
        surface(ui, &r, false);
        text(
            ui,
            rect(choice, 18., 0., 84., 44.),
            Align::Min,
            &caption,
            bold(20.),
            INK,
        );
        paint_icon(
            ui,
            choice.right_center() - vec2(22., 0.),
            "chevron-down",
            21.,
            INK,
        );
        popup(ui, &r, 175., |ui| {
            for n in 1..=v.design.count() {
                if item(ui, "layers", &format!("Plate {n}"), n == *plate) {
                    *plate = n;
                }
            }
        });
    }
}

impl App {
    /// A drop stages a file in the import form. It can never directly mutate
    /// a model or carry consent forward from a previously downloaded file.
    pub(super) fn dropped_model(&mut self, ctx: &egui::Context) {
        if self.busy
            || self.picker.is_some()
            || self.preview.is_some()
            || self.model_state.past.is_some()
            || !matches!(self.panel, Panel::Model | Panel::Catalog)
            || self.view.as_ref().is_none_or(|v| v.readonly)
            || self.panel == Panel::Model && ctx.memory(|m| m.top_modal_layer().is_some())
        {
            return;
        }
        let files = ctx.input(|i| i.raw.dropped_files.clone());
        if files.is_empty() {
            return;
        }
        let path = match files.as_slice() {
            [file] => file.path.as_ref().and_then(|p| p.to_str()),
            _ => None,
        };
        let trace = self.log.start("Drop model file");
        let Some(path) = path else {
            trace.blocked("Drop one local STL, 3MF or STEP file at a time");
            self.error = true;
            self.status = "Drop one local STL, 3MF or STEP file at a time".into();
            return;
        };
        if self.panel != Panel::Catalog || self.catalog.tab.site().is_none() {
            self.catalog.tab = Tab::File;
        }
        self.panel = Panel::Catalog;
        self.catalog.choose(path.to_owned());
        trace.succeed("Model selected for import review");
    }

    pub(super) fn catalog_ui(&mut self, ctx: &egui::Context, v: &View) {
        let size = ctx.screen_rect().size();
        let roomy = size.x > 805. && size.y > 693.;
        let pad = if roomy { 29 } else { 14 };
        let width = (size.x - 2. * pad as f32 - 20.).min(976.);
        let height = (size.y - if roomy { 120. } else { 65. }).min(841.);
        let id = egui::Id::new("import-part");
        let mut close = false;
        let dialog = egui::Modal::new(id)
            .area(egui::Modal::default_area(id).anchor(
                Align2::CENTER_CENTER,
                vec2(0., if roomy { 23. } else { 0. }),
            ))
            .backdrop_color(Color32::from_rgba_unmultiplied(24, 30, 39, 79))
            .frame(
                egui::Frame::window(&ctx.style())
                    .corner_radius(18)
                    .inner_margin(egui::Margin::symmetric(pad, 14)),
            )
            .show(ctx, |ui| {
                if self.busy || self.picker.is_some() {
                    ui.disable();
                }
                let (body, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                let head = if roomy { 63. } else { 48. };
                text(
                    ui,
                    rect(body, 6., 0., width - 65., head - 9.),
                    Align::Min,
                    "Import part",
                    bold(if roomy { 38. } else { 29. }),
                    INK,
                );
                let x = hit(
                    ui,
                    "close",
                    rect(body, width - 43., 0., 44., 44.),
                    "Close import",
                );
                paint_icon(
                    ui,
                    x.rect.center(),
                    "x",
                    31.,
                    if x.hovered() || x.has_focus() {
                        TEAL
                    } else {
                        INK
                    },
                );
                close = x.clicked();
                let tab_h = if width < 480. {
                    84.
                } else if roomy {
                    54.
                } else {
                    44.
                };
                self.catalog.tabs(ui, rect(body, 0., head, width, tab_h));
                let start = head + tab_h + if roomy { 18. } else { 10. };
                let footer = height - 58.;
                self.catalog
                    .destination(ui, v, rect(body, 0., footer, width, 58.));
                let slot = rect(
                    body,
                    0.,
                    start,
                    width,
                    footer - start - if roomy { 20. } else { 8. },
                );
                let mut sheet = zone(ui, "import sheet", slot);
                if self.catalog.tab == Tab::Examples {
                    self.examples(&mut sheet);
                    return;
                }
                egui::ScrollArea::vertical()
                    .id_salt(("import-form", self.catalog.tab.site().map(Catalog::name)))
                    .auto_shrink([false, false])
                    .show(&mut sheet, |ui| self.file_import(ui));
            });
        if !self.busy && self.picker.is_none() && (close || dialog.should_close()) {
            self.catalog.plate = None;
            self.panel = Panel::Model;
            self.status.clear();
            self.error = false;
        }
    }

    fn file_import(&mut self, ui: &mut Ui) {
        let s = &mut self.catalog;
        let site = s.tab.site();
        let mut search = None;
        let mut pick = false;
        let old = (s.source.clone(), s.path.clone());
        if let Some(site) = site {
            ui.label(strong(format!("Search {}", site.name()), 24.));
            ui.label("Your browser opens the catalog. Download a model there, then drop it here with its listing details.");
            let w = ui.available_width();
            ui.horizontal(|ui| {
                let enter = ui
                    .add(line(&mut s.query, w - 153.).hint_text("Search models"))
                    .lost_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if action(ui, "Search", "arrow-up-right", 126., 48., true).clicked() || enter {
                    search = Some((site, s.query.clone()));
                }
            });
            if let Ok(url) = site.search_url(&s.query) {
                ui.weak(url);
            }
            ui.separator();
        }
        let w = ui.available_width();
        let file = Path::new(&s.path)
            .file_name()
            .and_then(|p| p.to_str())
            .unwrap_or_default();
        let filled = !file.is_empty();
        let h = if site.is_some() { 126. } else { 234. };
        let (card, r) = ui.allocate_exact_size(vec2(w, h), Sense::click());
        let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
        r.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                ui.is_enabled(),
                "Choose model file",
            )
        });
        ui.painter().rect(
            card,
            13,
            if r.hovered() || r.has_focus() {
                MINT
            } else {
                Color32::from_rgb(241, 248, 247)
            },
            Stroke::new(1.3, if filled { GREEN } else { LINE }),
            StrokeKind::Inside,
        );
        let y = h / 2. - 53.;
        paint_icon(
            ui,
            card.center_top() + vec2(0., y + 18.),
            if filled { "file-check" } else { "file-up" },
            39.,
            TEAL,
        );
        text(
            ui,
            rect(card, 8., y + 42., w - 16., 37.),
            Align::Center,
            if filled {
                file
            } else {
                "Drop a model or choose a file"
            },
            bold(22.),
            INK,
        );
        text(
            ui,
            rect(card, 8., y + 80., w - 16., 27.),
            Align::Center,
            if filled {
                "Choose a different file"
            } else {
                "STL, 3MF or STEP"
            },
            regular(18.),
            TEAL,
        );
        if r.clicked() {
            pick = true;
        }
        if ui
            .link(if s.paste {
                "Hide file path"
            } else {
                "Paste a file path"
            })
            .clicked()
        {
            s.paste = !s.paste;
        }
        if s.paste {
            ui.add(line(&mut s.path, w - 12.).hint_text("Full path to the model file"));
        }
        if s.path.trim().to_lowercase().ends_with(".stl") {
            ui.horizontal_wrapped(|ui| {
                ui.label("Millimeters per STL unit");
                ui.add(egui::DragValue::new(&mut s.scale).speed(0.1));
            });
        }
        if site.is_some() {
            ui.label(strong("Attribution", 23.));
            if w > 690. {
                ui.columns(2, |ui| {
                    field(&mut ui[0], "Creator", &mut s.source.author);
                    field(&mut ui[1], "Direct HTTPS listing link", &mut s.source.url);
                    field(
                        &mut ui[0],
                        "License name and version",
                        &mut s.source.license,
                    );
                    field(
                        &mut ui[1],
                        "Modification and sharing restrictions",
                        &mut s.source.restrictions,
                    );
                });
            } else {
                field(ui, "Creator", &mut s.source.author);
                field(ui, "Direct HTTPS listing link", &mut s.source.url);
                field(ui, "License name and version", &mut s.source.license);
                field(
                    ui,
                    "Modification and sharing restrictions",
                    &mut s.source.restrictions,
                );
            }
            field(ui, "Retrieved (UTC, YYYY-MM-DD)", &mut s.source.retrieved);
        }
        if old != (s.source.clone(), s.path.clone()) {
            s.confirmed = false;
        }
        if site.is_some() {
            ui.checkbox(
                &mut s.confirmed,
                "I checked this file, its creator and the license for my intended use",
            );
        }
        let import = ui
            .add_enabled_ui(
                !s.path.trim().is_empty() && (site.is_none() || s.confirmed),
                |ui| action(ui, "Review import", "scan", 220., 51., true),
            )
            .inner
            .clicked();
        let path = PathBuf::from(s.path.trim());
        let scale = s.scale;
        let source = if site.is_some() {
            s.source.clone()
        } else {
            Source::default()
        };
        let plate = s.plate.unwrap_or(1);
        if pick {
            self.pick(ui.ctx(), Pick::ModelFile);
        }
        if let Some((site, q)) = search {
            self.act("Search online catalog", move |_| {
                site.open_search(&q)?;
                Ok(note("Choose the downloaded model and check its license"))
            });
        }
        if import {
            self.stage_cancellable("Import model", move |b, cancel| {
                if let Some(site) = site {
                    site.validate(&source)?;
                }
                b.import_on(plate, &path, scale, source, cancel)
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_the_file_invalidates_consent_and_scale_but_preserves_the_destination() {
        let mut form = Search::new_file(true);
        form.plate = Some(2);
        form.choose("first.stl".into());
        form.confirmed = true;
        form.scale = 25.4;
        form.choose("other.stl".into());
        assert_eq!(form.tab.site(), Some(Catalog::MakerWorld));
        assert_eq!(form.plate, Some(2));
        assert_eq!(form.scale, 1.);
        assert!(!form.confirmed);
    }
}
