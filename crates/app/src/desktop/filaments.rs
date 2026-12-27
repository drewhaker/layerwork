mod inventory;
mod library;
mod profile;
pub(super) mod spool;
mod trays;
mod wizard;
use super::*;
#[cfg(test)]
use crate::materials::{example_filaments, Joint, Observation, SURFACE};
use crate::materials::{Link, MaterialStore, Process, Properties};
use layerwork_domain::{BedDecision, BuildSurface, Hardware, Range};
#[cfg(test)]
use layerwork_storage::MaterialTest;
use layerwork_storage::ProfileRecord;

pub(super) struct Stock {
    shelf: inventory::Shelf,
    trays: BTreeMap<&'static str, Result<trays::Plan>>,
    profiles: BTreeMap<String, Filament>,
    revisions: Vec<ProfileRecord>,
    pub(super) processes: Vec<Process>,
    links: Vec<Link>,
}
impl Stock {
    pub(super) fn links(&self) -> &[Link] {
        &self.links
    }

    /// Lookup by profile revision. Historical tray confirmations can refer to
    /// older, unavailable or archived revisions that are absent from palette().
    pub(super) fn profile(&self, id: &str) -> Option<&Filament> {
        self.profiles.get(id)
    }

    pub(super) fn stock_label(&self, id: &str) -> Option<&str> {
        let row = self.revisions.iter().find(|r| r.id == id)?;
        self.spool_label(row)
    }

    fn spool_label(&self, row: &ProfileRecord) -> Option<&str> {
        let label = self.shelf.spools.get(&row.filament_id)?.spool_label.trim();
        (!label.is_empty()).then_some(label)
    }

    pub(super) fn read(b: &Bench) -> Result<Self> {
        Self::load(b.materials())
    }

    fn load(b: MaterialStore<'_>) -> Result<Self> {
        let revisions = b.lib.profile_records()?;
        let profiles = revisions
            .iter()
            .map(|p| Ok((p.id.clone(), serde_json::from_slice(&p.profile)?)))
            .collect::<Result<_>>()?;
        let processes = b
            .lib
            .processes()?
            .into_iter()
            .map(|(_, body)| serde_json::from_slice(&body))
            .collect::<Result<_, _>>()?;
        let links = b
            .lib
            .links()?
            .into_iter()
            .map(|l| serde_json::from_slice(&l.body))
            .collect::<Result<_, _>>()?;
        let mut stock = Self {
            shelf: inventory::Shelf::from_library(b.lib, &revisions)?,
            trays: trays::read(b),
            profiles,
            revisions,
            processes,
            links,
        };
        if stock.profiles.contains_key(Filament::LEGACY_ID)
            && !b.lib.managed_stock()?.contains(Filament::LEGACY_ID)
            && !b
                .lib
                .material_tests()?
                .iter()
                .any(|t| t.test.profile_id.as_deref() == Some(Filament::LEGACY_ID))
        {
            stock.hide_unused_placeholder();
        }
        Ok(stock)
    }
    fn name(&self, id: &str) -> String {
        self.profile(id)
            .map(|f| format!("{} · {}", f.name, short(id)))
            .unwrap_or_else(|| "Choose revision".into())
    }
    fn choose(&self, ui: &mut egui::Ui, label: &str, id: &mut String) {
        ui.label(label);
        egui::ComboBox::from_id_salt(label)
            .width(ui.available_width().min(330.))
            .wrap()
            .selected_text(self.name(id))
            .show_ui(ui, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                if self.palette().next().is_none() {
                    ui.label("Add a filament or restore a color in Colors & trays first.");
                }
                for (f, spool) in self.palette() {
                    ui.horizontal(|ui| {
                        swatch(ui, f);
                        let label = spool.spool_label.trim();
                        let detail = if label.is_empty() { &f.color } else { label };
                        ui.selectable_value(
                            id,
                            f.id.clone(),
                            format!("{} · {detail} · {}", f.name, short(&f.id)),
                        );
                    });
                }
            });
        if !id.is_empty() && !self.is_available(id) {
            ui.label("Choose a current revision from an available spool.");
        }
    }
    /// A template is editable but cannot be recorded as the seed revision.
    pub(super) fn process_for(&self, hardware: Hardware, pinned: Option<&Process>) -> Process {
        let template = Process::template(hardware);
        pinned
            .filter(|p| self.processes.contains(p) && p.validate_for(hardware).is_ok())
            .or_else(|| self.processes.iter().find(|p| **p == template))
            .or_else(|| {
                self.processes
                    .iter()
                    .find(|p| p.validate_for(hardware).is_ok())
            })
            .cloned()
            .unwrap_or(template)
    }

    fn choose_process(&self, ui: &mut egui::Ui, process: &mut Process, hardware: Hardware) {
        ui.label("Process revision");
        let revision = if self.processes.contains(process) {
            short(&process.id)
        } else {
            "Unsaved"
        };
        egui::ComboBox::from_id_salt("choose-process")
            .width(ui.available_width().min(319.))
            .wrap()
            .selected_text(format!("{} · {revision}", process.name))
            .show_ui(ui, |ui| {
                for p in self
                    .processes
                    .iter()
                    .filter(|p| p.validate_for(hardware).is_ok())
                {
                    ui.selectable_value(
                        process,
                        p.clone(),
                        format!("{} · {}", p.name, short(&p.id)),
                    );
                }
                let template = Process::template(hardware);
                if !self.processes.contains(&template) {
                    let label = format!("{} · New", template.name);
                    ui.selectable_value(process, template, label);
                }
            });
    }
}

pub(super) enum Saved {
    Stock(String),
    Trays(Printer),
    Profile(String),
    LabelPhoto(Result<layerwork_media::Photo, String>),
    Process(Process),
    Link(Link),
}
#[derive(Default, PartialEq, Clone, Copy, Hash)]
enum Tab {
    #[default]
    Library,
    Revisions,
    Inventory,
    Profile,
    Process,
    Pair,
}
#[derive(Default)]
pub(super) struct Editor {
    browser: library::Browser,
    inventory: inventory::State,
    trays: trays::State,
    tab: Tab,
    archived: bool,
    wizard: wizard::Wizard,
    profile: Filament,
    properties: Properties,
    parent: Option<String>,
    pub labels: Vec<PathBuf>,
    scans: Vec<Vec<u8>>,
    duplicate: bool,
    process: Option<Process>,
    link: Link,
    link_target: usize,
    separate_bed: bool,
    link_filter: String,
}

pub(super) fn short(id: &str) -> &str {
    if id == crate::materials::EXAMPLE_PROCESS {
        "Built-in"
    } else {
        id.get(..8).unwrap_or(id)
    }
}
pub(super) fn swatch(ui: &mut egui::Ui, f: &Filament) {
    let color = Color32::from_hex(&f.color).unwrap_or(Color32::GRAY);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(22., 22.), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 10., color);
    ui.painter().circle_stroke(
        rect.center(),
        10.,
        egui::Stroke::new(1., Color32::from_black_alpha(55)),
    );
}

fn number<T: egui::emath::Numeric>(ui: &mut egui::Ui, label: &str, n: &mut T, unit: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.label(label);
        ui.add(
            egui::DragValue::new(n)
                .speed(if T::INTEGRAL { 1. } else { 0.01 })
                .suffix(unit),
        );
    });
}
fn optional(ui: &mut egui::Ui, label: &str, value: &mut Option<f64>, seed: f64, unit: &str) {
    ui.horizontal_wrapped(|ui| {
        let mut known = value.is_some();
        if ui.checkbox(&mut known, label).changed() {
            *value = known.then_some(seed);
        }
        if let Some(n) = value {
            ui.add(egui::DragValue::new(n).speed(0.01).suffix(unit));
        } else {
            ui.weak("Unknown");
        }
    });
}
pub(super) fn two_cards(ui: &mut egui::Ui, mut draw: impl FnMut(&mut egui::Ui, bool)) {
    let w = ui.available_width();
    if w >= 820. {
        ui.horizontal_top(|ui| {
            let width = (w - ui.spacing().item_spacing.x) / 2.;
            card(ui, width, |ui| draw(ui, false));
            card(ui, width, |ui| draw(ui, true));
        });
    } else {
        card(ui, w, |ui| draw(ui, false));
        card(ui, w, |ui| draw(ui, true));
    }
}

impl Editor {
    pub(super) fn start_link(&mut self, id: &str, printer: Printer, process: Process) {
        self.tab = Tab::Pair;
        self.link_target = usize::from(!id.is_empty());
        self.separate_bed = false;
        self.link_filter.clear();
        self.link = Link {
            members: [id.to_owned(), String::new()],
            printer,
            process,
            ..Link::default()
        };
    }

    pub(super) fn edit_link(&mut self, link: &Link) {
        self.tab = Tab::Pair;
        self.link_target = 0;
        self.separate_bed = false;
        self.link_filter.clear();
        self.link = link.clone();
        self.link.confirmed = false;
    }

    pub(super) fn show_inventory(&mut self) {
        self.tab = Tab::Inventory;
    }

    pub(super) fn saved(&mut self, saved: Saved) {
        match saved {
            Saved::Stock(id) => {
                self.inventory.drafts.remove(&id);
            }
            Saved::Trays(printer) => self.trays.saved(printer),
            Saved::LabelPhoto(photo) => self.wizard.loaded(photo),
            Saved::Profile(id) => {
                self.wizard = Default::default();
                self.browser.select(&id);
                self.tab = Tab::Library;
                self.parent = Some(id);
                self.labels.clear();
                self.scans.clear();
                self.duplicate = false;
            }
            Saved::Process(p) => {
                self.link.process = p;
                self.link.confirmed = false;
            }
            Saved::Link(link) => {
                self.tab = Tab::Library;
                self.browser.open_link(&link);
                self.link = link;
                self.link.confirmed = false;
            }
        }
    }
    fn edit(&mut self, f: Filament, parent: Option<String>) {
        self.tab = Tab::Profile;
        self.wizard = if parent.is_some() {
            wizard::Wizard::manual()
        } else {
            wizard::Wizard::default()
        };
        self.properties = f.properties();
        self.profile = f;
        self.labels.clear();
        self.scans.clear();
        self.duplicate = false;
        self.parent = parent;
    }
}

/// The shelf is independent of the editor. Only actions that work on a
/// selection or change a plate need a writable design.
struct LibraryView<'a> {
    stock: &'a Stock,
    design: Option<&'a Design>,
    printer: Printer,
    hardware: crate::document::PrinterSetups,
}

impl LibraryView<'_> {
    fn part(&self, index: usize) -> Option<&layerwork_domain::Part> {
        self.design?.scene.parts.get(index)
    }

    fn process(&self) -> Process {
        self.stock.process_for(
            self.hardware.get(self.printer),
            self.design.and_then(|d| d.process.as_ref()),
        )
    }
}

impl App {
    /// Serialize writes with project changes and always reload the committed
    /// inventory. A project already reloads its stock through View::read.
    fn library_job(
        &mut self,
        action: &'static str,
        op: impl FnOnce(MaterialStore<'_>) -> Result<Notice> + Send + 'static,
    ) {
        self.submit(
            action,
            Box::new(move |bench| {
                if let Some(bench) = bench {
                    return op(bench.materials());
                }
                let lib = crate::materials::open_library(&data_dir()?)?;
                let store = MaterialStore { lib: &lib };
                let mut notice = op(store)?;
                notice.standalone_stock = Some(Arc::new(Stock::load(store)?));
                Ok(notice)
            }),
        );
    }

    pub(super) fn refresh_library(&mut self) {
        self.library_job("Load filament library", |_| Ok(Notice::default()));
    }

    pub(super) fn filament_workspace(&mut self, ui: &mut egui::Ui) {
        let view = self.view.clone();
        let shelf = self.standalone_stock.clone();
        let Some(stock) = view.as_ref().map(|v| &v.stock).or(shelf.as_deref()) else {
            ui.add_space(24.);
            ui.vertical_centered(|ui| {
                if self.busy {
                    ui.spinner();
                } else if ui.button("Reload filament library").clicked() {
                    self.refresh_library();
                }
            });
            return;
        };
        let library = LibraryView {
            stock,
            hardware: view
                .as_ref()
                .map_or(self.defaults.hardware, |v| v.design.hardware),
            printer: view
                .as_ref()
                .map_or(self.defaults.printer, |v| v.design.scene.printer),
            design: view.as_ref().filter(|v| !v.readonly).map(|v| &v.design),
        };
        self.materials(ui, &library);
        if self.filaments.tab == Tab::Profile {
            self.profile_ui(ui.ctx(), &library);
        }
    }

    fn assign_actions(&mut self, ui: &mut egui::Ui, f: &Filament) {
        if ui.button("Assign selection").clicked() {
            let id = f.id.clone();
            let i = self.selected;
            self.act("Assign filament", move |b| {
                b.assign(i, &id)?;
                Ok(note("Material assigned to selection"))
            });
        }
        if ui.button("Assign plate").clicked() {
            let f = f.clone();
            self.stage("Preview filament on plate", move |b| {
                let mut d = b.design.clone();
                for part in &mut d.scene.parts {
                    part.material = f.id.clone();
                    d.links.remove(&part.id);
                    d.colors.remove(&part.id);
                }
                f.compatible(d.scene.printer, &d.effective_process())?;
                anyhow::ensure!(
                    d.profiles.get(&f.id).is_none_or(|old| old == &f),
                    "A different material uses this revision ID"
                );
                d.profiles.insert(f.id.clone(), f.clone());
                let mut review = Review::new(
                    b,
                    format!(
                        "Assign {} to the whole plate and remove existing color regions",
                        f.name
                    ),
                    d,
                )?;
                review.require_stock([f.id]);
                Ok(review)
            });
        }
    }
    fn revisions_ui(&mut self, ui: &mut egui::Ui, v: &LibraryView<'_>) {
        let stock = v.stock;
        let part = v.part(self.selected);
        ui.horizontal_wrapped(|ui| {
            ui.heading("Filament library");
            if primary(ui, "Add manually") {
                self.filaments.edit(
                    Filament {
                        name: String::new(),
                        ..Default::default()
                    },
                    None,
                );
                self.filaments.wizard = wizard::Wizard::manual();
            }
            if ui.button("Scan box photo").clicked() {
                self.start_library_scan();
            }
            ui.checkbox(&mut self.filaments.archived, "Show archived revisions");
        });
        if let (Some(p), Some(design)) = (part, v.design) {
            ui.label(format!(
                "Assign to {} on plate {}. A single profile replaces all color regions.",
                p.name,
                design.plate()
            ));
        }
        ui.label("Manage color labels and archives in Colors & trays. Assign colors from the latest active revisions.");
        for row in &stock.revisions {
            if row.archived && !self.filaments.archived {
                continue;
            }
            let f = &stock.profiles[&row.id];
            let can_assign = stock.is_available(&row.id) && part.is_some();
            ui.push_id(&row.id,|ui|card(ui,ui.available_width(),|ui|{
                ui.horizontal_wrapped(|ui|{
                    swatch(ui,f);
                    ui.strong(&f.name);
                    ui.label(format!("{} · {} · {} °C nozzle · {} °C bed",f.family,f.color,f.nozzle_c,f.bed_c));
                    if part.is_some_and(|p|p.material==row.id){ui.colored_label(ACTION,"Assigned");}
                    let spool = &stock.shelf.spools[&row.filament_id];
                    ui.add(egui::Label::new(stock.shelf.status(row)).extend());
                    if !spool.spool_label.trim().is_empty() {
                        ui.weak(&spool.spool_label);
                    }
                });
                let x=f.properties();
                ui.weak(format!("{}  ·  {}  ·  {}  ·  {} label photos",short(&row.id),row.parent.as_deref().map(|p|format!("from {}",short(p))).unwrap_or_else(||"First revision".into()),row.created_at,x.labels.len()));
                ui.horizontal_wrapped(|ui|{
                    if can_assign { self.assign_actions(ui, f); }
                    if stock.is_available(&row.id) && ui.button("Link filaments").clicked() {self.filaments.start_link(&row.id, v.printer, v.process());}
                    if ui.button("View or revise").clicked(){self.filaments.edit(f.clone(),Some(row.id.clone()));}
                    if ui.button(if row.archived {"Unarchive revision"}else{"Archive revision"}).clicked() {
                        let id=row.id.clone();let archive=!row.archived;
                        self.library_job(if archive { "Archive filament" } else { "Restore filament" }, move|b|{b.lib.set_profile_archived(&id,archive)?;Ok(note("Updated the library. Existing checkpoints keep their profiles."))});
                    }
                });
            }));
        }
    }

    fn process_ui(&mut self, ui: &mut egui::Ui, v: &LibraryView<'_>) {
        two_cards(ui, |ui, right| {
            if !right {
                ui.heading("Saved processes");
                ui.label("Process settings apply to every plate in the project.");
                for p in &v.stock.processes {
                    ui.separator();
                    ui.strong(&p.name);
                    ui.label(format!(
                        "{} · {} mm layer · {} mm/s outer · {} mm/s inner · {} mm/s first",
                        short(&p.id),
                        p.settings.layer_height_mm,
                        p.outer_mm_s,
                        p.settings.inner_wall_mm_s,
                        p.settings.first_layer_mm_s
                    ));
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Revise").clicked() {
                            self.filaments.process = Some(p.clone());
                        }
                        if v.design.and_then(|d| d.process.as_ref()) == Some(p) {
                            ui.colored_label(ACTION, "In use");
                        } else if v.design.is_some() && ui.button("Preview on project").clicked() {
                            let p = p.clone();
                            self.stage("Preview print process on all plates", move |b| {
                                let mut d = b.design.clone();
                                d.use_process(p.clone())?;
                                Review::new(b, format!("Apply {} on every plate", p.name), d)
                            });
                        }
                    });
                }
                return;
            }
            ui.heading("New process revision");
            let hardware = v.hardware.get(v.printer);
            let p = self
                .filaments
                .process
                .get_or_insert_with(|| Process::template(hardware));
            field(ui, "Process name", &mut p.name);
            ui.label(format!(
                "{} mm nozzle · {}",
                hardware.nozzle.mm(),
                hardware.surface.label()
            ));
            number(ui, "Layer height", &mut p.settings.layer_height_mm, " mm");
            let layers = hardware.nozzle.layer_heights_mm();
            if !layers.contains(&p.settings.layer_height_mm) {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!(
                        "Choose a layer height between {} and {} mm.",
                        layers.start(),
                        layers.end()
                    ),
                );
            }
            number(ui, "Outer wall", &mut p.outer_mm_s, " mm/s");
            number(ui, "Inner wall", &mut p.settings.inner_wall_mm_s, " mm/s");
            number(ui, "First layer", &mut p.settings.first_layer_mm_s, " mm/s");
            if let Some(design) = v.design {
                if let Err(reason) = design.check_process_speeds(p) {
                    ui.colored_label(ui.visuals().warn_fg_color, reason.to_string());
                }
            }
            number(ui, "Brim", &mut p.settings.brim_mm, " mm");
            ui.checkbox(&mut p.settings.support, "Generate supports");
            ui.checkbox(
                &mut p.settings.prime_tower,
                "Use prime tower for color changes",
            );
            if primary(ui, "Save process") {
                let mut p = p.clone();
                p.surface = hardware.surface.into();
                self.library_job("Save print process", move |b| {
                    p.validate_for(hardware)?;
                    Ok(Notice {
                        saved: Some(Saved::Process(b.save_process(p)?)),
                        ..note("Process saved. Preview to apply it to the project.")
                    })
                });
            }
        });
    }

    fn save_process_revision(&mut self, process: Process, hardware: Hardware) {
        self.library_job("Save print process", move |b| {
            process.validate_for(hardware)?;
            Ok(Notice {
                saved: Some(Saved::Process(b.save_process(process)?)),
                ..note("New process revision saved")
            })
        });
    }
}
