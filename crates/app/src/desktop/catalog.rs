//! Start imports over the current plate. Only external model files need a
//! picker. Choosing a destination here never changes the project location.
use super::widgets::{hit, item, popup, rect, rule, surface, text, zone};
use super::*;
use crate::{
    discovery::{self, Catalog, Download},
    document::Source,
    skin::{action, bold, paint_icon, regular, BORDER, HOVER, INSET, LINE, MUTED, PAPER, SELECTED},
};
use egui::{vec2, Align, Align2, Rect, Sense, Stroke, StrokeKind, Ui};
use gallery::{Gallery, Model, MAX_FILES};

mod gallery;
mod handoff;
mod public;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    Public,
    Site(Catalog),
    #[default]
    File,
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
    public: public::State,
    query: String,
    download: Option<Download>,
    handoff: Option<handoff::Recent>,
    choices: Gallery,
    scale: f64,
    units: bool,
    paste_deadline: Option<f64>,
    feedback: String,
    pub(super) plate: Option<usize>,
}
impl Default for Search {
    fn default() -> Self {
        Self {
            tab: Tab::default(),
            public: Default::default(),
            query: String::new(),
            download: None,
            handoff: None,
            choices: Gallery::default(),
            scale: 1.,
            units: false,
            paste_deadline: None,
            feedback: String::new(),
            plate: None,
        }
    }
}

impl Search {
    pub(super) fn new_file(search: bool) -> Self {
        Self {
            tab: if search { Tab::Public } else { Tab::File },
            ..Default::default()
        }
    }

    #[cfg(test)]
    pub(super) fn choose(&mut self, path: String) {
        self.choose_files(vec![path]);
    }

    pub(super) fn choose_files(&mut self, paths: Vec<String>) {
        if paths.is_empty() {
            return;
        }
        if paths.len() > MAX_FILES {
            self.feedback = format!("Choose up to {MAX_FILES} models to compare at a time.");
            return;
        }
        if self.tab == Tab::Public {
            self.switch(Tab::File);
        }
        if self.download.take().is_some() {
            self.query.clear();
        }
        self.choices = Gallery::new(paths.into_iter().map(|p| Model::Local(p.into())).collect());
        self.scale = 1.;
        self.units = false;
        self.feedback.clear();
        self.handoff = None;
    }

    #[cfg(test)]
    pub(super) fn simulate_browser_return(&mut self) {
        self.switch(Tab::Site(Catalog::Thingiverse));
        self.handoff = Some(handoff::Recent::start());
    }

    fn switch(&mut self, tab: Tab) {
        if self.tab != tab {
            *self = Self {
                tab,
                plate: self.plate,
                ..Default::default()
            };
        }
    }

    fn link(&mut self, input: &str) -> bool {
        self.handoff = None;
        self.download = None;
        if let Some((site, url)) = Catalog::listing(input) {
            self.switch(Tab::Site(site));
            if Catalog::listing(&self.query).is_some_and(|(_, old)| old != url) {
                self.choices = Gallery::default();
                self.scale = 1.;
            }
            self.query = url;
        } else if let Some(file) = Download::parse(input) {
            self.switch(Tab::Site(file.site));
            self.choices = Gallery::default();
            self.scale = 1.;
            self.query = file.public_url().into();
            self.download = Some(file);
        } else {
            self.query.clear();
            self.feedback =
                "Choose a MakerWorld or Thingiverse model page or direct file link.".into();
            return false;
        }
        self.feedback.clear();
        true
    }

    fn source(&self) -> Source {
        match Catalog::listing(&self.query) {
            Some((site, url)) if Some(site) == self.tab.site() => Source {
                url,
                retrieved: discovery::today(),
                ..Default::default()
            },
            _ => Source::default(),
        }
    }

    fn tabs(&mut self, ui: &Ui, row: Rect) {
        let tabs = [
            (Tab::Public, "Catalogs", "search"),
            (Tab::Site(Catalog::MakerWorld), "MakerWorld", "box"),
            (Tab::Site(Catalog::Thingiverse), "Thingiverse", "circle"),
            (Tab::File, "Local file", "file"),
        ];
        let w = (row.width().min(820.) + 2.) / tabs.len() as f32;
        let small = w < 184.;
        for (i, (tab, label, symbol)) in tabs.into_iter().enumerate() {
            let r = rect(row, i as f32 * w, 0., w - 2., row.height());
            let btn = hit(ui, label, r, label);
            if btn.clicked() {
                self.switch(tab);
            }
            let selected = self.tab == tab;
            let base = if selected {
                ACTION
            } else if btn.hovered() || btn.has_focus() {
                SELECTED
            } else {
                INSET
            };
            let edge = if btn.has_focus() || selected {
                ACTION
            } else {
                LINE
            };
            ui.painter()
                .rect(r, 9, base, Stroke::new(1.15, edge), StrokeKind::Inside);
            let thing = tab == Tab::Site(Catalog::Thingiverse);
            let fg = if selected { Color32::WHITE } else { INK };
            let font = if small {
                bold((w * 0.145).clamp(11., 17.))
            } else {
                bold(23.)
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

    fn paste_link(&mut self, ui: &Ui) {
        self.paste_deadline = Some(ui.input(|i| i.time) + 1.);
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(1100));
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
    }

    fn stl(&self) -> bool {
        self.choices
            .selected()
            .map(Model::path)
            .or_else(|| self.download.as_ref().map(|d| Path::new(&d.name)))
            .and_then(Path::extension)
            .is_some_and(|ext| ext.eq_ignore_ascii_case("stl"))
    }

    fn direct_import(&mut self, ui: &Ui, area: Rect) -> bool {
        let mut browse = false;
        let r = hit(ui, "direct import", area, "Direct import");
        surface(ui, &r, false);
        if area.width() > 90. {
            text(
                ui,
                rect(area, 19., 0., area.width() - 55., 48.),
                Align::Min,
                "Direct import",
                bold(20.),
                INK,
            );
        }
        paint_icon(
            ui,
            area.right_center() - vec2(24., 0.),
            "chevron-down",
            24.,
            INK,
        );
        popup(ui, &r, 238., |ui| {
            browse = item(ui, "folder-open", "Choose files", false);
            if item(ui, "clipboard-paste", "Open copied link", false) {
                self.paste_link(ui);
            }
            if self.handoff.is_some()
                && self.choices.selected().is_some()
                && item(ui, "arrow-left", "Back to downloads", false)
            {
                self.choices = Gallery::default();
                self.scale = 1.;
            }
            if self.stl() && item(ui, "ruler", "STL options", self.units) {
                self.units = !self.units;
            }
        });
        browse
    }

    fn search_bar(&mut self, ui: &mut Ui, row: Rect, site: Catalog) -> bool {
        let (label, icon) = if self.download.is_some() {
            ("Get model", "download")
        } else if self.query.contains("://") {
            ("Open", "arrow-up-right")
        } else {
            ("Search", "arrow-up-right")
        };
        let compact = row.width() < 474.;
        let action_width = if compact { 48. } else { 157. };
        let field = row.with_max_x(row.right() - action_width - 10.);
        let hint = if compact {
            "Search or paste a link".into()
        } else {
            format!("Search {} or paste a link", site.name())
        };
        let response = ui.put(
            field,
            line(&mut self.query, field.width() - 58.)
                .margin(egui::Margin {
                    left: 48,
                    right: 10,
                    top: 3,
                    bottom: 3,
                })
                .hint_text(hint),
        );
        paint_icon(ui, field.left_center() + vec2(24., 0.), "search", 24., INK);
        if response.changed() {
            self.download = None;
            self.handoff = None;
            self.choices = Gallery::default();
            self.feedback.clear();
            self.scale = 1.;
            self.units = false;
        }
        let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let mut open = zone(ui, "open site", row.with_min_x(row.right() - action_width));
        action(
            &mut open,
            if compact { "" } else { label },
            icon,
            action_width,
            48.,
            true,
        )
        .on_hover_text(label)
        .clicked()
            || enter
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
    /// A drop stages a file or link. The model stays untouched until review.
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
        if self.panel == Panel::Catalog {
            if self
                .catalog
                .paste_deadline
                .is_some_and(|end| ctx.input(|i| i.time) > end)
            {
                self.catalog.paste_deadline = None;
                self.catalog.feedback = "Copy a model link first.".into();
            }
            let open = self.catalog.paste_deadline.is_some();
            let paste = ctx.input_mut(|input| {
                let pos = input.events.iter().position(|event| {
                    matches!(event, egui::Event::Paste(text) if open || text.trim().contains("://"))
                })?;
                match input.events.remove(pos) {
                    egui::Event::Paste(text) => Some(text),
                    _ => None,
                }
            });
            if let Some(text) = paste {
                self.catalog.paste_deadline = None;
                if self.catalog.link(&text) && open {
                    self.open_catalog();
                }
                return;
            }
        }
        let files = ctx.input(|i| i.raw.dropped_files.clone());
        if files.is_empty() {
            return;
        }
        let trace = self.log.start("Drop model file");
        if let [file] = files.as_slice() {
            if let Some(text) = dropped_link(file) {
                self.panel = Panel::Catalog;
                if self.catalog.link(text) {
                    trace.succeed("Model link selected for import");
                } else {
                    trace.blocked("Unsupported model link");
                }
                return;
            }
        }
        let paths = files
            .iter()
            .map(|f| f.path.as_ref()?.to_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>();
        if let Some(paths) = paths.filter(|paths| {
            paths.len() <= MAX_FILES && !files.iter().any(|f| dropped_link(f).is_some())
        }) {
            if self.panel != Panel::Catalog {
                self.catalog.switch(Tab::File);
            }
            self.panel = Panel::Catalog;
            self.catalog.choose_files(paths);
            trace.succeed("Models selected for import review");
            return;
        }
        trace.blocked("Drop up to six model files or a single link");
        self.error = true;
        self.status = format!("Drop up to {MAX_FILES} model files or a single link.");
    }

    fn open_catalog(&mut self) {
        let s = &mut self.catalog;
        if s.download.is_none() && s.query.contains("://") && !s.link(&s.query.clone()) {
            return;
        }
        if let Some(file) = s.download.take() {
            let scale = s.scale;
            let plate = s.plate.unwrap_or(1);
            self.stage_cancellable("Download model", move |b, cancel| {
                let bytes = file.fetch(cancel)?;
                let name = Path::new(&file.name);
                let model = layerwork_import::read_bytes(name, bytes, scale, cancel)?;
                let source = Source {
                    url: file.public_url().to_owned(),
                    retrieved: discovery::today(),
                    ..Default::default()
                };
                b.review_import(plate, name, scale, source, model)
            });
            return;
        }
        let Some(site) = s.tab.site() else { return };
        let query = s.query.trim().to_owned();
        s.handoff = Some(handoff::Recent::start());
        s.choices = Gallery::default();
        s.scale = 1.;
        self.act("Search online catalog", move |_| {
            if let Some((_, page)) = Catalog::listing(&query) {
                crate::platform::open(page.as_ref())?;
            } else if query.is_empty() {
                crate::platform::open(site.home().as_ref())?;
            } else {
                site.open_search(&query)?;
            }
            Ok(note(
                "Download the model in your browser, then return to Layerwork.",
            ))
        });
    }

    pub(super) fn catalog_ui(&mut self, ctx: &egui::Context, v: &View) {
        let size = ctx.screen_rect().size();
        let roomy = size.x > 805. && size.y > 693.;
        let pad = if roomy { 29 } else { 14 };
        let width = (size.x - 2. * pad as f32 - 20.).min(978.);
        let max_h = match (self.catalog.choices.len(), self.catalog.tab) {
            (0, Tab::File) => 515.,
            (0, Tab::Site(_) | Tab::Public) => 636.,
            (1..=3, _) => 610.,
            _ => 842.,
        };
        let height = (size.y - if roomy { 120. } else { 65. }).min(max_h);
        let id = egui::Id::new("import-part");
        let mut close = false;
        let dialog = egui::Modal::new(id)
            .area(egui::Modal::default_area(id).anchor(
                Align2::CENTER_CENTER,
                vec2(0., if roomy { 23. } else { 0. }),
            ))
            .backdrop_color(Color32::from_rgba_unmultiplied(59, 19, 8, 28))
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
                        ACTION
                    } else {
                        INK
                    },
                );
                close = x.clicked();
                let tab_h = if roomy { 54. } else { 44. };
                self.catalog.tabs(ui, rect(body, 0., head, width, tab_h));
                let start = head + tab_h + if roomy { 18. } else { 10. };
                let selected = self.catalog.choices.selected().is_some();
                let stacked = selected && width < 595.;
                let footer = height - if stacked { 109. } else { 58. };
                let controls = rect(body, 0., footer, width, 58.);
                let mut destination = controls;
                let mut review = false;
                if selected {
                    let action = if stacked {
                        controls.translate(vec2(0., 53.))
                    } else {
                        destination = controls.with_max_x(controls.right() - 213.);
                        controls.with_min_x(controls.right() - 195.)
                    };
                    let mut cell = zone(ui, "review file", action.translate(vec2(0., 10.)));
                    review = crate::skin::action(
                        &mut cell,
                        "Review import",
                        "scan",
                        action.width(),
                        44.,
                        true,
                    )
                    .clicked();
                }
                self.catalog.destination(ui, v, destination);
                let slot = rect(
                    body,
                    0.,
                    start,
                    width,
                    footer - start - if roomy { 20. } else { 8. },
                );
                let mut sheet = zone(ui, "import sheet", slot);
                egui::ScrollArea::vertical()
                    .id_salt(("import-form", self.catalog.tab.site().map(Catalog::name)))
                    .auto_shrink([false, false])
                    .show(&mut sheet, |ui| self.file_import(ui, v, review));
            });
        if !self.busy && self.picker.is_none() && (close || dialog.should_close()) {
            self.catalog = Default::default();
            self.panel = Panel::Model;
            self.status.clear();
            self.error = false;
        }
    }

    fn file_import(&mut self, ui: &mut Ui, v: &View, mut review: bool) {
        let s = &mut self.catalog;
        if s.tab == Tab::Public {
            let plate = s.plate.unwrap_or(v.design.plate());
            if let Some((entry, model)) = s.public.show(ui, plate) {
                self.stage_cancellable("Review catalog model", move |b, _| {
                    b.review_import(plate, Path::new(entry.file), 1., entry.source(), model)
                });
            }
            return;
        }
        let site = s.tab.site();
        let mut search = false;
        let mut picked = None;
        let mut browse = false;
        let w = ui.available_width();
        let toolbar = site.is_some() || s.choices.selected().is_some();
        if toolbar {
            let row = ui.allocate_space(vec2(w, 48.)).1;
            let menu_width = if w < 540. {
                48.
            } else if w < 810. {
                192.
            } else {
                238.
            };
            let mut field = row.with_max_x(row.right() - menu_width - 16.);
            if s.choices.len() > 1 && w >= 660. {
                s.choices.navigate(ui, row, &mut s.scale);
                field.min.x += 155.;
            }
            if let Some(site) = site {
                search = s.search_bar(ui, field, site);
            } else {
                s.choices.file_name(ui, field, &mut s.scale);
            }
            browse = s.direct_import(ui, row.with_min_x(row.right() - menu_width));
            if s.stl() && s.units {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Millimeters per file unit");
                    ui.add(
                        egui::DragValue::new(&mut s.scale)
                            .range(0.001..=1000.)
                            .speed(0.1),
                    );
                    if ui.button("Done").clicked() {
                        s.units = false;
                    }
                });
            }
            ui.add_space(9.);
        }
        if site.is_some() {
            if let Some(recent) = &mut s.handoff {
                if recent.expired() {
                    s.choices = Gallery::default();
                    s.handoff = None;
                    s.feedback = "Choose a downloaded file or open a new search.".into();
                } else if s.choices.selected().is_none() {
                    picked = recent.show(ui, &mut s.choices).map(Model::Download);
                }
            }
        }
        if !s.feedback.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &s.feedback);
        }
        if s.choices.selected().is_some() {
            let plate = s.plate.unwrap_or(v.design.plate());
            hint(
                ui,
                "mouse",
                &format!("Double-click a model to preview it on Plate {plate}."),
            );
            ui.add_space(7.);
            review |= s.choices.show(ui, &v.design, &mut s.scale);
        } else if let Some(file) = &s.download {
            hint(
                ui,
                "download",
                &format!("Get {} to preview it on your plate.", file.name),
            );
        } else {
            if site.is_some() && s.handoff.is_none() {
                hint(
                    ui,
                    "globe",
                    "Search in your browser or paste a direct model link.",
                );
            }
            browse |= drop_zone(ui);
        }
        if !toolbar
            && action(ui, "Open copied link", "clipboard-paste", 0., 44., false)
                .on_hover_text("Open a MakerWorld or Thingiverse link from the clipboard")
                .clicked()
        {
            s.paste_link(ui);
        }
        if browse {
            self.pick(ui.ctx(), Pick::ModelFile);
        } else if search {
            self.open_catalog();
        } else if let Some(file) =
            picked.or_else(|| s.choices.selected().filter(|_| review).cloned())
        {
            let scale = s.scale;
            let source = s.source();
            let plate = s.plate.unwrap_or(v.design.plate());
            self.stage_cancellable("Import model", move |b, cancel| {
                let path = file.checked_path()?;
                let source = discovery::files::source(&path, source, site);
                b.import_on(plate, &path, scale, source, cancel)
            });
        }
    }
}

fn hint(ui: &mut Ui, icon: &str, message: &str) {
    let width = ui.available_width();
    let compact = width < 570.;
    let label = ui.painter().layout(
        message.to_owned(),
        bold(if compact { 17. } else { 22. }),
        INK,
        width - 78.,
    );
    let h = label.size().y + if compact { 22. } else { 32. };
    let banner = ui.allocate_space(vec2(width, h)).1;
    ui.painter().rect_filled(banner, 11, SELECTED);
    paint_icon(ui, banner.left_center() + vec2(31., 0.), icon, 28., INK);
    ui.painter().galley(
        banner.left_center() + vec2(59., -label.size().y / 2.),
        label,
        INK,
    );
}

fn drop_zone(ui: &mut Ui) -> bool {
    let w = ui.available_width();
    let compact = w < 490.;
    let h = (ui.available_height() - 78.).clamp(138., 248.);
    let (card, r) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let focused = r.hovered() || r.has_focus();
    ui.painter().rect(
        card,
        13,
        if focused { HOVER } else { INSET },
        Stroke::new(1.3, if focused { ACTION } else { BORDER }),
        StrokeKind::Inside,
    );
    r.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            ui.is_enabled(),
            "Choose model files",
        )
    });
    let y = h / 2. - 54.;
    paint_icon(
        ui,
        card.center_top() + vec2(0., y + 18.),
        "file-up",
        42.,
        ACTION,
    );
    text(
        ui,
        rect(card, 8., y + 42., w - 16., 37.),
        Align::Center,
        if compact {
            "Drop or choose models"
        } else {
            "Drop models here or choose files"
        },
        bold(if compact { 19. } else { 24. }),
        INK,
    );
    text(
        ui,
        rect(card, 8., y + 81., w - 16., 27.),
        Align::Center,
        if compact {
            "STL, 3MF or STEP"
        } else {
            "STL, 3MF or STEP · Compare up to six files"
        },
        regular(18.),
        MUTED,
    );
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn dropped_link(file: &egui::DroppedFile) -> Option<&str> {
    let is_link = |s: &str| s.starts_with("https://") || s.starts_with("http://");
    if let Some(path) = &file.path {
        return path.to_str().filter(|s| is_link(s));
    }
    let bytes = file.bytes.as_deref().filter(|b| b.len() <= 4096);
    [
        Some(file.name.as_str()),
        bytes.and_then(|b| std::str::from_utf8(b).ok()),
    ]
    .into_iter()
    .flatten()
    .flat_map(str::lines)
    .map(str::trim)
    .find(|s| is_link(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_selection_is_bounded_and_never_changes_the_plate() {
        let mut form = Search::new_file(false);
        form.plate = Some(2);
        form.choose_files(vec!["first.stl".into(), "other.3mf".into()]);
        assert_eq!(form.choices.len(), 2);
        assert_eq!(
            form.choices.selected().unwrap().path(),
            Path::new("first.stl")
        );
        form.choose_files(Vec::new());
        assert_eq!(form.choices.len(), 2);
        form.choose_files(vec!["overflow.step".into(); MAX_FILES + 1]);
        assert!(!form.feedback.is_empty());
        assert_eq!(form.choices.len(), 2);
        form.choose_files(vec!["single.stl".into()]);
        assert_eq!(form.choices.len(), 1);
        assert_eq!(
            form.choices.selected().unwrap().path(),
            Path::new("single.stl")
        );
        assert!(form.feedback.is_empty());
        assert_eq!(form.plate, Some(2));
    }

    #[test]
    fn switching_sources_resets_the_file_and_listing_but_keeps_the_destination() {
        let mut form = Search::new_file(true);
        form.plate = Some(2);
        form.choose("first.stl".into());
        form.scale = 25.4;
        form.choose("other.stl".into());
        assert_eq!(form.scale, 1.);
        assert!(form.link("https://www.thingiverse.com/thing:42?tracking=private"));
        assert_eq!(form.tab.site(), Some(Catalog::Thingiverse));
        assert_eq!(form.source().url, "https://www.thingiverse.com/thing:42");
        assert!(form.choices.selected().is_none());
        form.switch(Tab::File);
        assert!(form.source().url.is_empty());
        assert_eq!(form.plate, Some(2));
    }

    #[test]
    fn changing_a_link_clears_the_previous_download() {
        let mut form = Search::default();
        assert!(form.link("https://makerworld.com/en/models/123"));
        form.choose("already selected.stl".into());
        assert!(form.link("https://makerworld.com/en/models/234"));
        assert!(form.choices.selected().is_none());
        assert!(form.link("https://makerworld.com/download/a.stl"));
        assert!(!form.link("https://other.invalid/file.stl"));
        assert!(form.query.is_empty() && form.download.is_none());
    }

    #[test]
    fn direct_links_exclude_temporary_query_data_from_the_form_and_clear_on_file_selection() {
        let url = "https://cdn.thingiverse.com/assets/12/clip.stl";
        let mut s = Search::default();
        assert!(s.link(&format!("{url}?temporary=value")));
        assert_eq!(s.query, url);
        assert_eq!(s.download.as_ref().unwrap().name, "clip.stl");
        assert_eq!(s.tab.site(), Some(Catalog::Thingiverse));
        s.choose("local.stl".into());
        assert!(s.query.is_empty() && s.download.is_none() && s.source().url.is_empty());
    }

    #[test]
    fn handles_browser_links_and_ignores_unrelated_content() {
        let url = "https://makerworld.com/en/models/123";
        let mut file = egui::DroppedFile {
            name: url.into(),
            ..Default::default()
        };
        assert_eq!(dropped_link(&file), Some(url));
        file.name.clear();
        file.bytes = Some(format!("# text/uri-list\r\n{url}\r\n").into_bytes().into());
        assert_eq!(dropped_link(&file), Some(url));
        file.bytes = Some(vec![0xff, 0].into());
        assert!(dropped_link(&file).is_none());
        assert!(!Search::default().link("https://www.thingiverse.com.evil.test/thing:77"));
    }
}
