//! Start imports over the current plate. Only external model files need a
//! picker. Choosing a destination here never changes the project location.
use super::widgets::{hit, item, popup, rect, rule, surface, text, zone};
use super::*;
use crate::{
    discovery::{self, Catalog, Download},
    document::Source,
    skin::{action, bold, paint_icon, regular, strong, GREEN, LINE, MUTED, PAPER, SELECTED},
};
use egui::{vec2, Align, Align2, Rect, Sense, Stroke, StrokeKind, Ui};

mod handoff;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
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
    query: String,
    download: Option<Download>,
    handoff: Option<handoff::Recent>,
    path: String,
    scale: f64,
    paste_deadline: Option<f64>,
    feedback: String,
    pub(super) plate: Option<usize>,
}
impl Default for Search {
    fn default() -> Self {
        Self {
            tab: Tab::default(),
            query: String::new(),
            download: None,
            handoff: None,
            path: String::new(),
            scale: 1.,
            paste_deadline: None,
            feedback: String::new(),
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
        if self.download.take().is_some() {
            self.query.clear();
        }
        self.path = path;
        self.scale = 1.;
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
                self.path.clear();
                self.scale = 1.;
            }
            self.query = url;
        } else if let Some(file) = Download::parse(input) {
            self.switch(Tab::Site(file.site));
            self.path.clear();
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
            (Tab::File, "Local file", "file"),
            (Tab::Site(Catalog::MakerWorld), "MakerWorld", "box"),
            (Tab::Site(Catalog::Thingiverse), "Thingiverse", "circle"),
        ];
        let w = (row.width() + 2.) / tabs.len() as f32;
        let small = w < 184.;
        for (i, (tab, label, symbol)) in tabs.into_iter().enumerate() {
            let r = rect(row, i as f32 * w, 0., w - 2., row.height());
            let btn = hit(ui, label, r, label);
            let selected = self.tab == tab;
            if btn.clicked() && !selected {
                self.switch(tab);
            }
            let base = if selected {
                Color32::from_rgb(0, 128, 90)
            } else if btn.hovered() || btn.has_focus() {
                SELECTED
            } else {
                Color32::from_rgb(246, 247, 250)
            };
            let edge = if btn.has_focus() || selected {
                ACTION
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
                bold((w * 0.145).clamp(11., 17.))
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
            if let Some(path) = file.path.as_ref().and_then(|p| p.to_str()) {
                if self.panel != Panel::Catalog {
                    self.catalog.switch(Tab::File);
                }
                self.panel = Panel::Catalog;
                self.catalog.choose(path.to_owned());
                trace.succeed("Model selected for import review");
                return;
            }
        }
        trace.blocked("Drop one model file or link at a time");
        self.error = true;
        self.status = "Drop one model file or link at a time".into();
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
        s.path.clear();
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
        let width = (size.x - 2. * pad as f32 - 20.).min(835.);
        let height =
            (size.y - if roomy { 120. } else { 65. }).min(if self.catalog.tab == Tab::File {
                515.
            } else {
                640.
            });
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
                        ACTION
                    } else {
                        INK
                    },
                );
                close = x.clicked();
                let tab_h = if roomy { 54. } else { 44. };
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
                egui::ScrollArea::vertical()
                    .id_salt(("import-form", self.catalog.tab.site().map(Catalog::name)))
                    .auto_shrink([false, false])
                    .show(&mut sheet, |ui| self.file_import(ui));
            });
        if !self.busy && self.picker.is_none() && (close || dialog.should_close()) {
            self.catalog = Default::default();
            self.panel = Panel::Model;
            self.status.clear();
            self.error = false;
        }
    }

    fn file_import(&mut self, ui: &mut Ui) {
        let s = &mut self.catalog;
        let site = s.tab.site();
        let mut search = false;
        let mut arrival = None;
        let w = ui.available_width();
        if let Some(site) = site {
            ui.label(strong(format!("Find a model on {}", site.name()), 23.));
            let label = if s.download.is_some() {
                "Get model"
            } else if s.query.contains("://") {
                "Open"
            } else {
                "Search"
            };
            ui.horizontal(|ui| {
                let response =
                    ui.add(line(&mut s.query, w - 175.).hint_text("Search models or paste a link"));
                if response.changed() {
                    s.download = None;
                    s.handoff = None;
                    s.feedback.clear();
                }
                let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let icon = if s.download.is_some() {
                    "download"
                } else {
                    "arrow-up-right"
                };
                search = action(ui, label, icon, 158., 44., true).clicked() || enter;
            });
            if let Some(file) = &s.download {
                ui.label(format!(
                    "Download {} to preview it on your plate.",
                    file.name
                ));
            } else if let Some(recent) = &mut s.handoff {
                arrival = recent.show(ui);
            } else {
                ui.label(
                    "Model pages open in your browser. You can also paste a direct file link.",
                );
            }
        }
        let file = Path::new(&s.path)
            .file_name()
            .and_then(|p| p.to_str())
            .unwrap_or_default();
        let filled = !file.is_empty();
        let h = if site.is_some() { 142. } else { 177. };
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
                SELECTED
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
            ACTION,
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
            ACTION,
        );
        if s.download
            .as_ref()
            .map_or(file, |d| d.name.as_str())
            .to_ascii_lowercase()
            .ends_with(".stl")
        {
            ui.collapsing("STL options", |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Millimeters per file unit");
                    ui.add(
                        egui::DragValue::new(&mut s.scale)
                            .range(0.001..=1000.)
                            .speed(0.1),
                    );
                });
            });
        }
        let mut review = false;
        ui.horizontal_wrapped(|ui| {
            if filled {
                review = action(ui, "Review import", "scan", 198., 44., true).clicked();
            }
            if action(ui, "Open copied link", "clipboard-paste", 211., 44., false)
                .on_hover_text("Open a MakerWorld or Thingiverse link from the clipboard")
                .clicked()
            {
                s.paste_deadline = Some(ui.input(|i| i.time) + 1.);
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(1100));
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }
        });
        if !s.feedback.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &s.feedback);
        }
        if r.clicked() {
            self.pick(ui.ctx(), Pick::ModelFile);
        } else if search {
            self.open_catalog();
        } else if review || arrival.is_some() {
            let path = PathBuf::from(&s.path);
            let scale = s.scale;
            let source = s.source();
            let plate = s.plate.unwrap_or(1);
            self.stage_cancellable("Import model", move |b, cancel| {
                let path = match arrival {
                    Some(file) => file.checked_path()?,
                    None => path,
                };
                let source = discovery::files::source(&path, source, site);
                b.import_on(plate, &path, scale, source, cancel)
            });
        }
    }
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
        assert!(form.path.is_empty());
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
        assert!(form.path.is_empty());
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
