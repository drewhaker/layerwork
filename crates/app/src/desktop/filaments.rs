mod inventory;
mod library;
pub(super) mod spool;
mod trays;
use super::*;
use crate::materials::{
    example_filaments, Joint, Link, MaterialStore, Observation, Process, Properties, SURFACE,
};
use layerwork_domain::{BedDecision, Range};
use layerwork_storage::{MaterialObservation, MaterialTest, ProfileRecord};

pub(super) struct Stock {
    shelf: inventory::Shelf,
    trays: BTreeMap<&'static str, Result<trays::Plan>>,
    profiles: BTreeMap<String, Filament>,
    revisions: Vec<ProfileRecord>,
    processes: Vec<Process>,
    links: Vec<Link>,
    tests: Vec<MaterialObservation>,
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
        Ok(Self {
            shelf: inventory::Shelf::from_library(b.lib, &revisions)?,
            trays: trays::read(b),
            profiles,
            revisions,
            processes,
            links,
            tests: b.lib.material_tests()?,
        })
    }
    fn name(&self, id: &str) -> String {
        self.profile(id)
            .map(|f| format!("{} · {}", f.name, short(id)))
            .unwrap_or_else(|| "Choose revision".into())
    }
    fn choose(&self, ui: &mut egui::Ui, label: &str, id: &mut String, palette_only: bool) {
        ui.label(label);
        egui::ComboBox::from_id_salt(label)
            .width(ui.available_width().min(330.))
            .wrap()
            .selected_text(self.name(id))
            .show_ui(ui, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                if palette_only && self.palette().next().is_none() {
                    ui.label("Mark a spool in stock in Inventory first.");
                }
                for row in self
                    .revisions
                    .iter()
                    .filter(|r| !r.archived && (!palette_only || self.is_available(&r.id)))
                {
                    ui.horizontal(|ui| {
                        let f = &self.profiles[&row.id];
                        swatch(ui, f);
                        let detail = self.spool_label(row).unwrap_or(&f.color);
                        ui.selectable_value(
                            id,
                            row.id.clone(),
                            format!(
                                "{} · {detail}
{} · {}",
                                f.name,
                                short(&row.id),
                                self.shelf.status(row)
                            ),
                        );
                    });
                }
            });
        if palette_only && !id.is_empty() && !self.is_available(id) {
            ui.label("Choose a current revision from an available spool.");
        }
    }
    fn choose_process(&self, ui: &mut egui::Ui, process: &mut Process) {
        ui.label("Process revision");
        egui::ComboBox::from_id_salt("choose-process")
            .width(ui.available_width().min(319.))
            .wrap()
            .selected_text(format!("{} · {}", process.name, short(&process.id)))
            .show_ui(ui, |ui| {
                for p in &self.processes {
                    ui.selectable_value(
                        process,
                        p.clone(),
                        format!("{} · {}", p.name, short(&p.id)),
                    );
                }
            });
    }
}

pub(super) enum Saved {
    Stock(String),
    Trays(Printer),
    Profile(String),
    Process(Process),
    Pair([String; 2]),
    Link(Link),
    Observation,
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
    Tests,
}
#[derive(Default)]
pub(super) struct Editor {
    browser: library::Browser,
    inventory: inventory::State,
    trays: trays::State,
    tab: Tab,
    archived: bool,
    profile: Filament,
    properties: Properties,
    parent: Option<String>,
    pub labels: Vec<PathBuf>,
    scans: Vec<Vec<u8>>,
    duplicate: bool,
    process: Process,
    link: Link,
    link_target: usize,
    link_filter: String,
    test_profile: String,
    test_process: Process,
    test_link: Option<String>,
    outcome: String,
    notes: String,
    pub photo: String,
    observation: Observation,
    candidates: String,
}

pub(super) fn short(id: &str) -> &str {
    id.get(..8).unwrap_or(id)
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
fn range(ui: &mut egui::Ui, label: &str, value: &mut Option<Range>, seed: [f64; 2], unit: &str) {
    ui.horizontal_wrapped(|ui| {
        let mut known = value.is_some();
        if ui.checkbox(&mut known, label).changed() {
            *value = known.then_some(Range {
                min: seed[0],
                max: seed[1],
            });
        }
        if let Some(r) = value {
            ui.add(egui::DragValue::new(&mut r.min).suffix(unit));
            ui.label("to");
            ui.add(egui::DragValue::new(&mut r.max).suffix(unit));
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
    fn follow_up(&mut self, stock: &Stock, row: &MaterialObservation, details: Observation) {
        let t = &row.test;
        self.tab = Tab::Tests;
        self.photo.clear();
        self.outcome.clear();
        self.candidates = details
            .candidates_c
            .iter()
            .map(u16::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        self.test_link = None;
        self.test_profile = t.profile_id.clone().unwrap_or_default();
        self.observation = details;
        self.notes = format!("Follow-up to {} · {}", short(&row.id), t.notes);
        if let Some(p) = stock.processes.iter().find(|p| p.id == t.process_id) {
            self.test_process = p.clone();
        }
    }

    pub(super) fn project_changed(&mut self) {
        // A bond result is tied to a particular pin on a particular plate.
        if self.test_link.take().is_some() {
            self.notes.clear();
            self.photo.clear();
            self.outcome.clear();
        }
    }

    pub(super) fn start_link(&mut self, id: &str, printer: Printer, process: Process) {
        self.tab = Tab::Pair;
        self.link_target = usize::from(!id.is_empty());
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
        self.link_filter.clear();
        self.link = link.clone();
        self.link.confirmed = false;
    }

    pub(super) fn show_inventory(&mut self) {
        self.tab = Tab::Inventory;
    }

    pub(super) fn load_scan(&mut self, claims: crate::materials::Claims, images: Vec<Vec<u8>>) {
        let name = claims.product.clone();
        self.edit(
            Filament {
                name,
                family: String::new(),
                ..Default::default()
            },
            None,
        );
        self.properties.claims = claims;
        self.scans = images;
    }

    pub(super) fn saved(&mut self, saved: Saved) {
        match saved {
            Saved::Stock(id) => {
                self.inventory.drafts.remove(&id);
            }
            Saved::Trays(printer) => self.trays.saved(printer),
            Saved::Profile(id) => {
                self.browser.select(&id);
                self.tab = Tab::Library;
                self.parent = Some(id.clone());
                self.test_profile = id;
                self.labels.clear();
                self.scans.clear();
                self.duplicate = false;
            }
            Saved::Process(p) => {
                self.link.process = p.clone();
                self.link.confirmed = false;
                self.test_process = p;
            }
            Saved::Pair(members) => {
                self.tab = Tab::Pair;
                self.link = Link {
                    members,
                    rationale: "Use the lower end of the shared range and the slower wall limit"
                        .into(),
                    ..Default::default()
                };
            }
            Saved::Link(link) => {
                self.tab = Tab::Library;
                self.browser.open_link(&link);
                self.test_link = Some(link.id.clone());
                self.link = link;
                self.link.confirmed = false;
            }
            Saved::Observation => {
                self.notes.clear();
                self.photo.clear();
                self.observation.confirmed_c = None;
                self.outcome.clear();
            }
        }
    }
    fn edit(&mut self, f: Filament, parent: Option<String>) {
        self.tab = Tab::Profile;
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
}

impl LibraryView<'_> {
    fn part(&self, index: usize) -> Option<&layerwork_domain::Part> {
        self.design?.scene.parts.get(index)
    }

    fn process(&self) -> Process {
        self.design
            .and_then(|d| d.process.clone())
            .unwrap_or_default()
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
            printer: view
                .as_ref()
                .map_or(self.defaults.printer, |v| v.design.scene.printer),
            design: view.as_ref().filter(|v| !v.readonly).map(|v| &v.design),
        };
        self.materials(ui, &library);
    }

    fn example_pair(&mut self) {
        self.library_job("Add example filaments", |b| {
            let [a, c] = example_filaments();
            let pair = [b.save_profile(a)?, b.save_profile(c)?];
            Ok(Notice {
                saved: Some(Saved::Pair(pair)),
                ..note("Saved two example revisions. Review them before linking.")
            })
        });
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
                f.compatible(d.scene.printer, d.wall_speed)?;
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
            }
            if ui.button("Scan box photo").clicked() {
                self.start_library_scan();
            }
            if ui.button("Try PLA+ and Silk PLA").clicked() {
                self.example_pair();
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
        ui.label("Manage spool availability and labels in Inventory. Assign colors from the latest active revisions.");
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
                    if part.is_some_and(|p|p.material==row.id){ui.colored_label(TEAL,"Assigned");}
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
                    if ui.button("Tower test").clicked(){
                        self.filaments.tab=Tab::Tests;self.filaments.test_link=None;self.filaments.test_profile=row.id.clone();
                        self.filaments.test_process=v.process();
                    }
                    if ui.button(if row.archived {"Unarchive revision"}else{"Archive revision"}).clicked() {
                        let id=row.id.clone();let archive=!row.archived;
                        self.library_job(if archive { "Archive filament" } else { "Restore filament" }, move|b|{b.lib.set_profile_archived(&id,archive)?;Ok(note("Updated the library. Existing checkpoints keep their profiles."))});
                    }
                });
            }));
        }
    }

    fn profile_ui(&mut self, ui: &mut egui::Ui, v: &LibraryView<'_>) {
        let mut pick = false;
        let mut show = None;
        let mut save = None;
        let e = &mut self.filaments;
        if let Some(id) = &e.parent {
            ui.label(format!(
                "Based on {}. Saving creates a revision.",
                v.stock.name(id)
            ));
        }
        two_cards(ui, |ui, right| {
            if !right {
                ui.heading("Printed label");
                ui.label("Leave missing ranges unknown. Keep the box wording separate from your settings.");
                let c = &mut e.properties.claims;
                field(ui, "Manufacturer", &mut c.manufacturer);
                field(ui, "Line", &mut c.line);
                field(ui, "Printed product name", &mut c.product);
                field(ui, "Printed material", &mut c.material);
                field(ui, "Color on label", &mut c.color);
                field(ui, "Lot (optional)", &mut c.lot);
                optional(ui, "Printed diameter", &mut c.diameter_mm, 1.75, " mm");
                range(
                    ui,
                    "Nozzle · first",
                    &mut c.first_nozzle,
                    [190., 220.],
                    " °C",
                );
                range(ui, "Nozzle · later", &mut c.nozzle, [190., 220.], " °C");
                range(ui, "Bed · first", &mut c.first_bed, [50., 60.], " °C");
                range(ui, "Bed · later", &mut c.bed, [50., 60.], " °C");
                range(ui, "Speed", &mut c.speed, [20., 80.], " mm/s");
                ui.label("Local evidence · stored with the library");
                if ui.button("Attach label photo").clicked() {
                    pick = true;
                }
                for hash in &e.properties.labels {
                    if ui.button(format!("View label · {}", short(hash))).clicked() {
                        show = Some(hash.clone());
                    }
                }
                if !e.scans.is_empty() {
                    ui.label(format!("Saving will attach {} reviewed JPEG crop(s) to the library. Confirm your own print settings.",e.scans.len()));
                    if ui.button("Remove crops").clicked() {
                        e.scans.clear();
                    }
                }
                e.labels.retain(|path| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(path.file_name().unwrap_or_default().to_string_lossy());
                        !ui.button("Remove").clicked()
                    })
                    .inner
                });
                return;
            }
            ui.heading("My settings");
            let f = &mut e.profile;
            field(ui, "Profile name", &mut f.name);
            field(ui, "Studio family (such as PLA)", &mut f.family);
            ui.horizontal(|ui| {
                swatch(ui, f);
                ui.label("Studio color · #RRGGBB");
            });
            ui.add(line(&mut f.color, 220.));
            ui.label("0.4 mm nozzle · 1.75 mm filament · Textured PEI");
            egui::ComboBox::from_id_salt("hardware-scope")
                .selected_text(
                    e.properties
                        .printer
                        .as_ref()
                        .map_or("A1 and A1 mini", printer_name),
                )
                .show_ui(ui, |ui| {
                    for value in [None, Some(Printer::A1), Some(Printer::A1Mini)] {
                        ui.selectable_value(
                            &mut e.properties.printer,
                            value,
                            value.as_ref().map_or("A1 and A1 mini", printer_name),
                        );
                    }
                });
            let t = &mut e.properties.tuning;
            number(ui, "First nozzle", &mut t.first_nozzle_c, " °C");
            number(ui, "Later nozzle", &mut f.nozzle_c, " °C");
            number(ui, "First bed", &mut t.first_bed_c, " °C");
            number(ui, "Later bed", &mut f.bed_c, " °C");
            number(ui, "Cooling", &mut t.cooling_percent, "%");
            number(ui, "Flow ratio", &mut t.flow_ratio, "");
            number(
                ui,
                "Max volumetric flow",
                &mut t.max_volumetric_mm3_s,
                " mm³/s",
            );
            optional(
                ui,
                "Outer-wall limit",
                &mut e.properties.wall_limit_mm_s,
                40.,
                " mm/s",
            );
            optional(
                ui,
                "Measured K · evidence only",
                &mut t.measured_k,
                0.02,
                "",
            );
            let dup = v.stock.revisions.iter().find(|row| {
                let other = &v.stock.profiles[&row.id];
                Some(&row.id) != e.parent.as_ref()
                    && (f.name.trim().eq_ignore_ascii_case(other.name.trim())
                        || (!e.properties.claims.product.is_empty()
                            && e.properties
                                .claims
                                .product
                                .eq_ignore_ascii_case(&other.properties().claims.product)
                            && f.color.eq_ignore_ascii_case(&other.color)))
            });
            if let Some(row) = dup {
                ui.label(format!("Possible duplicate · {}", v.stock.name(&row.id)));
                if ui.button("Save as its next revision").clicked() {
                    e.parent = Some(row.id.clone());
                }
                ui.checkbox(&mut e.duplicate, "I intend to save a separate revision");
            }
            if ui
                .add_enabled(
                    dup.is_none() || e.duplicate,
                    egui::Button::new("Save reviewed profile"),
                )
                .clicked()
            {
                f.settings = Some(e.properties.clone());
                save = Some((
                    f.clone(),
                    e.parent.clone(),
                    e.labels.clone(),
                    e.scans.clone(),
                ));
            }
        });
        if pick {
            self.pick(ui.ctx(), Pick::Label);
        }
        if let Some(id) = show {
            self.material_evidence(id);
        }
        if let Some((mut profile, parent, labels, scans)) = save {
            self.library_job("Save filament profile", move |b| {
                profile.check()?;
                if let Some(properties) = &mut profile.settings {
                    anyhow::ensure!(
                        properties.labels.len() + labels.len() + scans.len() <= 8,
                        "Use up to eight label photos"
                    );
                    for bytes in scans {
                        let id = b.lib.save_reviewed_label(&bytes)?;
                        if !properties.labels.contains(&id) {
                            properties.labels.push(id);
                        }
                    }
                }
                let id = b.save_revision(profile, parent.as_deref(), &labels)?;
                Ok(Notice {
                    saved: Some(Saved::Profile(id)),
                    ..note("Profile revision saved")
                })
            });
        }
    }
}

impl App {
    fn material_evidence(&mut self, hash: String) {
        self.library_job("Open material test photo", move |b| {
            let photo =
                layerwork_media::decode_photo(&b.lib.material_photo(&hash)?, &Default::default())?;
            Ok(Notice {
                assistant: Some(assist::Update::Evidence(photo)),
                ..note("Local evidence loaded above the editor")
            })
        });
    }
    fn process_ui(&mut self, ui: &mut egui::Ui, v: &LibraryView<'_>) {
        two_cards(ui, |ui, right| {
            if !right {
                ui.heading("Saved processes");
                ui.label(
                    "A process controls the whole project. Changing it requires a new joint test.",
                );
                for p in &v.stock.processes {
                    ui.separator();
                    ui.strong(&p.name);
                    ui.label(format!(
                        "{} · {} mm layer · {} mm/s outer wall",
                        short(&p.id),
                        p.settings.layer_height_mm,
                        p.outer_mm_s
                    ));
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Revise").clicked() {
                            self.filaments.process = p.clone();
                        }
                        if v.design.and_then(|d| d.process.as_ref()) == Some(p) {
                            ui.colored_label(TEAL, "In use");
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
            let p = &mut self.filaments.process;
            field(ui, "Process name", &mut p.name);
            ui.label(SURFACE);
            number(ui, "Layer height", &mut p.settings.layer_height_mm, " mm");
            number(ui, "Outer wall", &mut p.outer_mm_s, " mm/s");
            number(ui, "Inner wall", &mut p.settings.inner_wall_mm_s, " mm/s");
            number(ui, "First layer", &mut p.settings.first_layer_mm_s, " mm/s");
            number(ui, "Brim", &mut p.settings.brim_mm, " mm");
            ui.checkbox(&mut p.settings.support, "Generate supports");
            ui.checkbox(
                &mut p.settings.prime_tower,
                "Use prime tower for color changes",
            );
            if primary(ui, "Save process") {
                let p = p.clone();
                self.library_job("Save print process", move |b| {
                    Ok(Notice {
                        saved: Some(Saved::Process(b.save_process(p)?)),
                        ..note("Process saved. Preview to apply it to the project.")
                    })
                });
            }
        });
    }
}

fn parse_candidates(value: &str) -> Result<Vec<u16>> {
    value
        .split([',', ' ', ';'])
        .filter(|x| !x.is_empty())
        .map(|s| {
            s.parse()
                .context("Enter nozzle candidates as whole numbers separated by commas")
        })
        .collect()
}

impl App {
    fn observation_ui(&mut self, ui: &mut egui::Ui, v: &LibraryView<'_>) {
        let stock = v.stock;
        let mut show = None;
        let mut choose = false;
        let mut record = None;
        let e = &mut self.filaments;
        two_cards(ui, |ui, right| {
            if right {
                ui.heading("Test log");
                if stock.tests.is_empty() {
                    ui.weak("Your test photos, conditions and results will appear here.");
                }
                for row in &stock.tests {
                    let t = &row.test;
                    ui.separator();
                    let name = t
                        .profile_id
                        .as_deref()
                        .map(|id| stock.name(id))
                        .unwrap_or_else(|| {
                            format!("Joint {}", short(t.link_id.as_deref().unwrap_or_default()))
                        });
                    ui.strong(format!("{} · {}", name, t.outcome));
                    ui.label(format!(
                        "{} · {} · {} mm · {} · process {}",
                        row.recorded_at,
                        t.printer,
                        t.nozzle_mm,
                        t.surface,
                        short(&t.process_id)
                    ));
                    if let Ok(details) = serde_json::from_slice::<Observation>(&t.details) {
                        ui.label(format!("{} · {}", details.author, t.notes));
                        if let Some(j) = details.joint {
                            ui.label(format!(
                                "{} mm shank · {}° · {}",
                                j.pin.shank_mm, j.rotation_deg, j.order
                            ));
                        } else {
                            ui.label(format!(
                                "Bands · {}   Speed strip · {}",
                                details.band_map, details.speed_strip
                            ));
                            ui.label(format!(
                                "Candidates · {:?} °C · {}",
                                details.candidates_c,
                                details.confirmed_c.map_or_else(
                                    || "Unresolved".into(),
                                    |n| format!("Confirmed {n} °C")
                                )
                            ));
                            if details.confirmed_c.is_none()
                                && !details.candidates_c.is_empty()
                                && ui.button("Review these candidates").clicked()
                            {
                                e.follow_up(stock, row, details);
                            }
                        }
                    }
                    if let Some(key) = &row.photo_sha256 {
                        if ui.button(format!("View photo · {}", short(key))).clicked() {
                            show = Some(key.clone());
                        }
                    }
                }
                return;
            }
            ui.heading("Record a print test");
            if v.design.is_none() {
                e.test_link = None;
            }
            let current = v.part(self.selected);
            let attached = current
                .and_then(|p| v.design?.link(&p.id))
                .filter(|link| stock.links().contains(link));
            ui.horizontal_wrapped(|ui| {
                if ui
                    .selectable_label(e.test_link.is_none(), "Temperature tower")
                    .clicked()
                {
                    e.test_link = None;
                }
                if let Some(link) = attached {
                    if ui
                        .selectable_label(e.test_link.is_some(), "Selected joint")
                        .clicked()
                    {
                        e.test_link = Some(link.id.clone());
                    }
                }
            });
            let mut details;
            let printer = v.printer;
            let plate = v
                .design
                .map_or_else(String::new, |d| format!(" · plate {}", d.plate()));
            ui.label(format!(
                "{} · 0.4 mm nozzle · Textured PEI{plate}",
                printer_name(&printer)
            ));
            let (profile_id, link_id, process_id) = if let Some(id) = &e.test_link {
                let Some(link) = attached.filter(|l| {
                    &l.id == id
                        && Some(&l.process) == v.design.and_then(|d| d.process.as_ref())
                        && l.printer == printer
                }) else {
                    ui.label("Apply the one-pin preview and select that pin before recording a result for this link.");
                    return;
                };
                ui.strong(format!(
                    "{} + {}",
                    stock.name(&link.members[0]),
                    stock.name(&link.members[1])
                ));
                ui.label(format!(
                    "{} · {} °C bed · {} mm/s",
                    link.process.name, link.bed, link.process.outer_mm_s
                ));
                details = Observation {
                    joint: current.and_then(|p| Joint::from_part(p, v.design?.number(p)).ok()),
                    ..Default::default()
                };
                (None, Some(id.clone()), link.process.id.clone())
            } else {
                stock.choose(ui, "Tested profile", &mut e.test_profile, false);
                stock.choose_process(ui, &mut e.test_process);
                if ui.button("Load Insignia example").clicked() {
                    e.observation.band_map = "205 °C band, 210 °C crossbar".into();
                    e.candidates = "205, 210".into();
                    e.observation.confirmed_c = None;
                }
                field(ui, "Tower band map", &mut e.observation.band_map);
                field(
                    ui,
                    "Speed strip and observations",
                    &mut e.observation.speed_strip,
                );
                ui.label("Candidate temperatures in °C");
                if ui.add(line(&mut e.candidates, 282.)).changed() {
                    e.observation.confirmed_c = None;
                }
                let Ok(values) = parse_candidates(&e.candidates) else {
                    ui.colored_label(
                        Color32::DARK_RED,
                        "Enter whole °C values separated by commas",
                    );
                    return;
                };
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut e.observation.confirmed_c, None, "Unresolved");
                    for n in &values {
                        ui.selectable_value(
                            &mut e.observation.confirmed_c,
                            Some(*n),
                            format!("Confirm {n} °C"),
                        );
                    }
                });
                ui.weak("Confirming a reading records evidence. Revise your profile separately to use it.");
                details = e.observation.clone();
                details.candidates_c = values;
                (
                    Some(e.test_profile.clone()),
                    None,
                    e.test_process.id.clone(),
                )
            };
            field(ui, "Observer", &mut e.observation.author);
            details.author = e.observation.author.clone();
            if e.outcome.is_empty() {
                e.outcome = "inconclusive".into();
            }
            ui.horizontal_wrapped(|ui| {
                for o in ["inconclusive", "success", "failure"] {
                    ui.selectable_value(&mut e.outcome, o.to_owned(), o);
                }
            });
            field(ui, "Result and notes", &mut e.notes);
            field(ui, "Photo (optional)", &mut e.photo);
            if ui.button("Choose test photo").clicked() {
                choose = true;
            }
            if primary(ui, "Save observation") {
                let test = MaterialTest {
                    profile_id,
                    link_id,
                    process_id,
                    printer: printer_name(&printer).into(),
                    nozzle_mm: 0.4,
                    surface: SURFACE.into(),
                    outcome: e.outcome.clone(),
                    notes: e.notes.clone(),
                    details: vec![],
                };
                record = Some((
                    test,
                    details,
                    (!e.photo.trim().is_empty()).then(|| PathBuf::from(&e.photo)),
                ));
            }
        });
        if let Some(key) = show {
            self.material_evidence(key);
        }
        if choose {
            self.pick(ui.ctx(), Pick::MaterialTest);
        }
        if let Some((mut test, details, photo)) = record {
            self.library_job("Record material test", move |b| {
                details.validate()?;
                if let Some(id) = &test.profile_id {
                    anyhow::ensure!(!id.is_empty(), "Choose the tested profile");
                }
                test.details = serde_json::to_vec(&details)?;
                b.lib.record_material_test(&test, photo.as_deref())?;
                Ok(Notice {
                    saved: Some(Saved::Observation),
                    ..note("Recorded this result with its test conditions")
                })
            });
        }
    }
}
