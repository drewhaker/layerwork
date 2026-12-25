use super::*;
use crate::{
    discovery::{self, Catalog},
    document::Source,
};

pub(super) struct Search {
    pub site: Option<Catalog>,
    query: String,
    source: Source,
    confirmed: bool,
    selected_path: String,
}
impl Default for Search {
    fn default() -> Self {
        Self {
            site: None,
            query: String::new(),
            source: Source {
                retrieved: discovery::today(),
                ..Default::default()
            },
            confirmed: false,
            selected_path: String::new(),
        }
    }
}

impl App {
    pub(super) fn start_project(&mut self, panel: Panel) {
        let path = PathBuf::from(self.path.trim());
        self.submit(Box::new(move |b| {
            *b = Some(Bench::create(&path, false, &data_dir()?)?);
            Ok(Notice {
                destination: Some(panel),
                ..projects::recent("New blank project created")?
            })
        }));
    }
    pub(super) fn catalog_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Import a design");
        ui.label("Start with a local model or search a catalog in your browser.");
        let s = &mut self.catalog;
        let old = (s.site, s.source.clone(), s.selected_path.clone());
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut s.site, None, "My file");
            for site in [Catalog::MakerWorld, Catalog::Thingiverse] {
                ui.selectable_value(&mut s.site, Some(site), site.name());
            }
        });
        let mut search = None;
        let mut pick = false;
        let mut import = None;
        if let Some(site) = s.site {
            ui.label("Search opens the selected site in your browser. Download the model there and choose the file below.");
            field(ui, "Search terms", &mut s.query);
            if let Ok(url) = site.search_url(&s.query) {
                ui.weak(url);
            }
            if primary(ui, &format!("Search {}", site.name())) {
                search = Some((site, s.query.clone()));
            }
            ui.separator();
            ui.heading("Attribution");
            field(ui, "Creator", &mut s.source.author);
            field(ui, "Direct HTTPS listing link", &mut s.source.url);
            field(ui, "License name and version", &mut s.source.license);
            field(
                ui,
                "Modification and sharing restrictions",
                &mut s.source.restrictions,
            );
            field(ui, "Retrieved (UTC, YYYY-MM-DD)", &mut s.source.retrieved);
        }
        field(ui, "Local STL, 3MF or STEP file", &mut self.model_path);
        if ui.button("Browse files").clicked() {
            pick = true;
        }
        if self.model_path.to_lowercase().ends_with(".stl") {
            ui.horizontal_wrapped(|ui| {
                ui.label("Millimeters per STL unit");
                ui.add(egui::DragValue::new(&mut self.scale).speed(0.1));
            });
        }
        s.selected_path = self.model_path.clone();
        if (s.site, s.source.clone(), s.selected_path.clone()) != old {
            s.confirmed = false;
        }
        if s.site.is_some() {
            ui.checkbox(
                &mut s.confirmed,
                "I checked this file, its creator and the license for my intended use",
            );
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    s.site.is_none() || s.confirmed,
                    egui::Button::new("Review import"),
                )
                .clicked()
            {
                import = Some((
                    s.site,
                    s.source.clone(),
                    PathBuf::from(&self.model_path),
                    self.scale,
                ));
            }
            if ui.button("Return to Models").clicked() {
                self.panel = Panel::Model;
            }
        });
        if pick {
            self.pick(ui.ctx(), Pick::ModelFile);
        }
        if let Some((site, q)) = search {
            self.act(move |_| {
                site.open_search(&q)?;
                Ok(note("Choose the downloaded model and review its license"))
            });
        }
        if let Some((site, mut source, path, scale)) = import {
            self.stage_cancellable(move |b, cancel| {
                if let Some(site) = site {
                    site.validate(&source)?;
                } else {
                    source = Source::default();
                }
                b.import_preview(&path, scale, source, cancel)
            });
        }
    }
}
