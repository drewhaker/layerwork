//! Immutable material settings travel with the design. The library owns identity,
//! ancestry and evidence. A confirmed link only overrides shared print settings.
pub(crate) mod inheritance;
mod recovery;
use crate::{
    review::Review,
    workbench::{printer_name, Bench, Design, Filament},
};
use anyhow::{ensure, Context, Result};
use layerwork_domain::{
    outer_wall_limit, resolve_bed, BedDecision, BuildSurface, Hardware, Mesh, Nozzle, Part,
    PinRecipe, Printer, Range, Shape,
};
use layerwork_storage::Library;
use layerwork_studio::{FilamentSettings, ProcessSettings};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub const SURFACE: &str = BuildSurface::Textured.studio_name();
pub const EXAMPLE_PROCESS: &str = "example-04-pei-v1";
pub const STUDIO_FAMILIES: [&str; 8] = ["PLA", "PETG", "TPU", "PVA", "ABS", "ASA", "PA", "PC"];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Claims {
    pub manufacturer: String,
    pub line: String,
    pub product: String,
    pub material: String,
    pub color: String,
    pub lot: String,
    pub diameter_mm: Option<f64>,
    pub first_nozzle: Option<Range>,
    pub nozzle: Option<Range>,
    pub first_bed: Option<Range>,
    pub bed: Option<Range>,
    pub speed: Option<Range>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Properties {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inheritance: Option<Box<inheritance::Inheritance>>,
    pub claims: Claims,
    pub labels: Vec<String>,
    pub printer: Option<Printer>,
    pub surface: String,
    pub nozzle_mm: f64,
    pub diameter_mm: f64,
    pub wall_limit_mm_s: Option<f64>,
    pub tuning: FilamentSettings,
}
impl Default for Properties {
    fn default() -> Self {
        Self {
            inheritance: None,
            claims: Claims::default(),
            labels: vec![],
            printer: None,
            surface: SURFACE.into(),
            nozzle_mm: 0.4,
            diameter_mm: 1.75,
            wall_limit_mm_s: None,
            tuning: FilamentSettings {
                first_nozzle_c: 210,
                first_bed_c: 55,
                flow_ratio: 1.,
                cooling_percent: 100,
                max_volumetric_mm3_s: 12.,
                measured_k: None,
            },
        }
    }
}

impl Claims {
    pub fn validate(&self) -> Result<()> {
        for (label, range) in [
            ("First nozzle", self.first_nozzle),
            ("Nozzle", self.nozzle),
            ("First bed", self.first_bed),
            ("Bed", self.bed),
            ("Speed", self.speed),
        ] {
            if let Some(r) = range {
                ensure!(
                    r.min.is_finite() && r.min >= 0. && r.min <= r.max && r.max <= 5000.,
                    "{label} range is invalid"
                );
            }
        }
        if let Some(d) = self.diameter_mm {
            ensure!(
                (0.1..=10.).contains(&d),
                "Check the printed filament diameter"
            );
        }
        for text in [
            &self.manufacturer,
            &self.line,
            &self.product,
            &self.material,
            &self.color,
            &self.lot,
        ] {
            ensure!(
                text.len() <= 256 && !text.chars().any(char::is_control),
                "Use a short single line for each label field"
            );
        }
        Ok(())
    }
}

impl Filament {
    pub fn properties(&self) -> Properties {
        self.settings.clone().unwrap_or_else(|| {
            let mut x = Properties::default();
            x.tuning.first_nozzle_c = self.nozzle_c;
            x.tuning.first_bed_c = self.bed_c;
            x
        })
    }
    pub fn validate_settings(&self) -> Result<()> {
        let x = self.properties();
        x.claims.validate()?;
        ensure!(
            x.labels.len() <= 8
                && x.labels
                    .iter()
                    .all(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())),
            "Use up to eight label photos"
        );
        Nozzle::try_from(x.nozzle_mm).map_err(anyhow::Error::msg)?;
        let surface = BuildSurface::try_from(x.surface.clone()).map_err(anyhow::Error::msg)?;
        ensure!(
            x.printer.map_or_else(
                || Printer::ALL.into_iter().any(|p| surface.supports(p)),
                |p| surface.supports(p)
            ),
            "The selected printer does not support this build plate"
        );
        ensure!(x.diameter_mm == 1.75, "This printer uses 1.75 mm filament");
        ensure!(
            x.claims.diameter_mm.is_none_or(|d| d == x.diameter_mm),
            "Printed diameter differs from 1.75 mm"
        );
        let t = x.tuning;
        for (stage, actual, range, limit) in [
            ("First nozzle", t.first_nozzle_c, x.claims.first_nozzle, 300),
            ("Nozzle", self.nozzle_c, x.claims.nozzle, 300),
            ("First bed", t.first_bed_c, x.claims.first_bed, 100),
            ("Bed", self.bed_c, x.claims.bed, 100),
        ] {
            ensure!(
                (1..=limit).contains(&actual),
                "{stage} temperature is outside the supported limits"
            );
            ensure!(
                range.is_none_or(|r| (r.min..=r.max).contains(&f64::from(actual))),
                "{stage} temperature is outside the printed range"
            );
        }
        ensure!(
            t.flow_ratio > 0.
                && t.flow_ratio <= 2.
                && t.cooling_percent <= 100
                && t.max_volumetric_mm3_s > 0.
                && t.max_volumetric_mm3_s <= 200.,
            "Check flow ratio, cooling and maximum volumetric flow"
        );
        ensure!(
            t.measured_k.is_none_or(|k| (0.0..=1.0).contains(&k)),
            "Check the measured K value"
        );
        outer_wall_limit(&[x.wall_limit_mm_s]).map_err(anyhow::Error::msg)?;
        Ok(())
    }
    /// The printed minimum and the separate outer-wall limit have always
    /// applied to the outer wall. Slower first layers remain valid.
    fn compatible_outer(&self, printer: Printer, speed: f64) -> Result<()> {
        self.check()?;
        let x = self.properties();
        ensure!(
            x.printer.is_none_or(|p| p == printer),
            "{} needs a different printer profile",
            self.name
        );
        ensure!(
            x.wall_limit_mm_s.is_none_or(|limit| speed <= limit),
            "{} exceeds the outer-wall limit. Choose a slower process.",
            self.name
        );
        ensure!(
            x.claims
                .speed
                .is_none_or(|range| (range.min..=range.max).contains(&speed)),
            "{} outer wall is outside the printed speed range",
            self.name
        );
        ensure!(
            STUDIO_FAMILIES.contains(&self.family.as_str()),
            "{} needs a supported Studio family. Keep the printed product name separately.",
            self.name
        );
        Ok(())
    }

    pub fn check_print_speeds(&self, process: &Process) -> Result<()> {
        let Some(range) = self.settings.as_ref().and_then(|p| p.claims.speed) else {
            return Ok(());
        };
        for (stage, speed) in [
            ("Outer wall", process.outer_mm_s),
            ("Inner wall", process.settings.inner_wall_mm_s),
            ("First layer", process.settings.first_layer_mm_s),
        ] {
            ensure!(
                speed <= range.max,
                "{} · {stage} at {speed} mm/s exceeds the maximum printing speed of {} mm/s. Choose a slower process in Filaments.",
                self.name, range.max
            );
        }
        Ok(())
    }

    pub fn compatible(&self, printer: Printer, process: &Process) -> Result<()> {
        self.check_print_speeds(process)?;
        self.compatible_outer(printer, process.outer_mm_s)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Process {
    pub id: String,
    pub name: String,
    pub outer_mm_s: f64,
    pub settings: ProcessSettings,
    pub surface: String,
}
impl Default for Process {
    fn default() -> Self {
        Self {
            id: EXAMPLE_PROCESS.into(),
            name: "Standard · 0.20 mm".into(),
            outer_mm_s: 40.,
            surface: SURFACE.into(),
            settings: ProcessSettings {
                layer_height_mm: 0.2,
                inner_wall_mm_s: 80.,
                first_layer_mm_s: 20.,
                brim_mm: 0.,
                support: false,
                prime_tower: false,
            },
        }
    }
}
impl Process {
    /// An unsaved starting point for a new process or an unpinned handoff.
    /// Saving a process always creates its own immutable revision.
    pub fn template(hardware: Hardware) -> Self {
        let mut process = Self::default();
        let layer = hardware.nozzle.mm() / 2.;
        process.settings.layer_height_mm = layer;
        process.name = format!("Standard · {layer:.2} mm");
        process.surface = hardware.surface.into();
        process
    }

    pub fn validate_for(&self, hardware: Hardware) -> Result<()> {
        self.validate()?;
        let range = hardware.nozzle.layer_heights_mm();
        ensure!(
            range.contains(&self.settings.layer_height_mm),
            "For the {} mm nozzle choose a process with {}–{} mm layers",
            hardware.nozzle.mm(),
            range.start(),
            range.end()
        );
        ensure!(
            self.surface == hardware.surface.studio_name(),
            "Choose a process saved for {}.",
            hardware.surface.label()
        );
        Ok(())
    }

    pub fn validate(&self) -> Result<()> {
        let p = &self.settings;
        ensure!(
            !self.name.trim().is_empty()
                && !self.id.is_empty()
                && BuildSurface::try_from(self.surface.clone())
                    .is_ok_and(|s| Printer::ALL.into_iter().any(|p| s.supports(p))),
            "Name the process and choose a supported build plate"
        );
        ensure!(
            (0.04..=0.56).contains(&p.layer_height_mm) && (0.0..=100.).contains(&p.brim_mm),
            "Use 0.04–0.56 mm layers and 0–100 mm brim"
        );
        ensure!(
            [self.outer_mm_s, p.inner_wall_mm_s, p.first_layer_mm_s]
                .iter()
                .all(|s| *s > 0. && *s <= 500.),
            "Process speeds must be positive and at most 500 mm/s"
        );
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Link {
    pub id: String,
    pub members: [String; 2],
    pub process: Process,
    pub printer: Printer,
    pub first_bed: u16,
    pub bed: u16,
    pub rationale: String,
    pub confirmed: bool,
}
/// A pin's assignment belongs to the design. Material records stay shared
/// between pins. Keep the on-disk keys of existing shoulder inlays.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Inlay {
    #[serde(flatten)]
    pub profile: Link,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<u8>,
}

#[derive(Clone, Copy)]
pub enum InlayEdit {
    Shape(Option<u8>),
    NumberPlate,
    Remove,
}
impl Inlay {
    pub fn label(&self) -> String {
        inlay_name(self.number)
    }
    pub fn meshes(&self, part: &Part) -> Result<(Mesh, Mesh)> {
        pin_meshes(part, self.number)
    }
}

fn inlay_name(number: Option<u8>) -> String {
    match number {
        Some(n) => format!("number {n} inlay"),
        None => "shoulder inlay".into(),
    }
}

pub fn pin_meshes(part: &Part, number: Option<u8>) -> Result<(Mesh, Mesh)> {
    match number {
        Some(n) => part.numbered_pin(n),
        None => part.inlaid_pin(),
    }
    .map_err(anyhow::Error::msg)
    .with_context(|| format!("{} · {}", part.name, inlay_name(number)))
}
impl Default for Link {
    fn default() -> Self {
        Self {
            id: String::new(),
            members: Default::default(),
            process: Process::default(),
            printer: Printer::A1,
            first_bed: 55,
            bed: 55,
            rationale: String::new(),
            confirmed: false,
        }
    }
}
impl Link {
    pub fn sources<'a>(
        &self,
        profiles: &'a BTreeMap<String, Filament>,
    ) -> Result<[&'a Filament; 2]> {
        ensure!(
            self.members[0] != self.members[1],
            "Choose distinct body and inlay revisions"
        );
        let lookup = |i: usize| {
            profiles
                .get(&self.members[i])
                .context("Choose both body and inlay profiles")
        };
        Ok([lookup(0)?, lookup(1)?])
    }
    pub fn ranges(
        &self,
        profiles: &BTreeMap<String, Filament>,
        first: bool,
        choice: Option<u16>,
    ) -> Result<BedDecision> {
        let ranges = self.sources(profiles)?.map(|f| {
            let c = f.properties().claims;
            if first {
                c.first_bed
            } else {
                c.bed
            }
        });
        resolve_bed(&ranges, choice.map(f64::from)).map_err(anyhow::Error::msg)
    }
    pub fn limit(&self, profiles: &BTreeMap<String, Filament>) -> Result<Option<f64>> {
        outer_wall_limit(&self.sources(profiles)?.map(|f| {
            let x = f.properties();
            x.wall_limit_mm_s
                .into_iter()
                .chain(x.claims.speed.map(|r| r.max))
                .reduce(f64::min)
        }))
        .map_err(anyhow::Error::msg)
    }
    pub fn validate(&self, profiles: &BTreeMap<String, Filament>) -> Result<bool> {
        for profile in self.sources(profiles)? {
            profile.check_print_speeds(&self.process)?;
        }
        self.validate_snapshot(profiles)
    }

    /// A legacy link may have recorded a faster inner wall than its printed
    /// range. Keep the original evidence readable. New links and handoff
    /// additionally check all printing speeds in validate().
    pub fn validate_snapshot(&self, profiles: &BTreeMap<String, Filament>) -> Result<bool> {
        self.process.validate()?;
        ensure!(
            self.confirmed && !self.rationale.trim().is_empty(),
            "Review both nozzles and shared settings, then confirm and add a reason"
        );
        ensure!(
            (1..=100).contains(&self.first_bed) && (1..=100).contains(&self.bed),
            "Shared bed settings must be 1–100 °C"
        );
        for profile in self.sources(profiles)? {
            profile.compatible_outer(self.printer, self.process.outer_mm_s)?;
        }
        let mut unknown = false;
        for (first, value) in [(true, self.first_bed), (false, self.bed)] {
            unknown |= matches!(
                self.ranges(profiles, first, Some(value))?,
                BedDecision::Unknown { .. }
            );
        }
        Ok(unknown)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Joint {
    pub pin: PinRecipe,
    pub rotation_deg: f64,
    pub order: String,
}
#[cfg(test)]
impl Joint {
    pub fn from_part(part: &Part, number: Option<u8>) -> Result<Self> {
        let Shape::Pin(pin) = part.shape else {
            anyhow::bail!("Select an upright pin")
        };
        let scale = part.placement.scale;
        let depth = (0.6 * scale * 10000.).round() / 10000.;
        Ok(Self {
            pin: pin.scaled_dimensions(scale),
            rotation_deg: part.placement.rotation_deg,
            order: format!("Body then {depth} mm {}", inlay_name(number)),
        })
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Observation {
    pub author: String,
    pub band_map: String,
    pub speed_strip: String,
    pub candidates_c: Vec<u16>,
    pub confirmed_c: Option<u16>,
    pub joint: Option<Joint>,
}
impl Observation {
    pub fn validate(&self) -> Result<()> {
        ensure!(!self.author.trim().is_empty(), "Enter the observer's name");
        ensure!(
            self.candidates_c.len() <= 64
                && self.candidates_c.iter().all(|v| (1..=300).contains(v)),
            "Use up to 64 nozzle candidates between 1 and 300 °C"
        );
        ensure!(
            self.confirmed_c
                .is_none_or(|v| self.candidates_c.contains(&v)),
            "Select a candidate or keep the temperature unresolved"
        );
        Ok(())
    }
}

impl Design {
    pub fn effective_process(&self) -> Process {
        self.process.clone().unwrap_or_else(|| {
            let mut p = Process::template(self.hardware.get(self.scene.printer));
            p.outer_mm_s = self.wall_speed;
            p.settings.brim_mm = self.clearance.brim_mm;
            p
        })
    }

    pub fn check_process_speeds(&self, process: &Process) -> Result<()> {
        for scene in self.plates() {
            for id in self.material_order(scene) {
                self.profiles
                    .get(&id)
                    .context("Missing material revision")?
                    .check_print_speeds(process)?;
            }
        }
        Ok(())
    }

    pub fn use_process(&mut self, process: Process) -> Result<()> {
        process.validate_for(self.hardware.get(self.scene.printer))?;
        self.check_process_speeds(&process)?;
        self.wall_speed = process.outer_mm_s;
        self.clearance.brim_mm = process.settings.brim_mm;
        self.process = Some(process);
        Ok(())
    }
    pub fn link(&self, id: &str) -> Option<&Link> {
        self.links.get(id).map(|inlay| &inlay.profile)
    }
    pub fn number(&self, part: &Part) -> Option<u8> {
        self.links.get(&part.id).and_then(|i| i.number)
    }
    pub fn active_links(&self) -> impl Iterator<Item = &Link> {
        self.scene.parts.iter().filter_map(|p| self.link(&p.id))
    }
}

/// A new library has a standard process and no spools. Generic PLA lives
/// in each new project until a tray assignment or stock action is saved.
pub(crate) fn open_library(data: &Path) -> Result<Library> {
    let lib = Library::open(&data.join("library.sqlite3"))?;
    if !lib.is_read_only() {
        let process = Process::default();
        lib.save_process(&process.id, &serde_json::to_vec(&process)?)?;
    }
    Ok(lib)
}

#[derive(Clone, Copy)]
pub(crate) struct MaterialStore<'a> {
    pub(crate) lib: &'a Library,
}

impl MaterialStore<'_> {
    pub fn save_profile(&self, f: Filament) -> Result<String> {
        self.save_revision(f, None, &[])
    }

    pub fn save_revision(
        &self,
        f: Filament,
        parent: Option<&str>,
        labels: &[PathBuf],
    ) -> Result<String> {
        self.save_revision_with_stock(f, parent, labels, None)
    }

    pub fn save_revision_with_stock(
        &self,
        mut f: Filament,
        parent: Option<&str>,
        labels: &[PathBuf],
        available: Option<bool>,
    ) -> Result<String> {
        f.check()?;
        let identity = if let Some(id) = parent {
            self.lib
                .profile_records()?
                .into_iter()
                .find(|p| p.id == id)
                .context("The source revision no longer exists")?
                .filament_id
        } else {
            Uuid::new_v4().to_string()
        };
        if !labels.is_empty() {
            let mut x = f.properties();
            ensure!(
                labels.len() + x.labels.len() <= 8,
                "Use up to eight label photos"
            );
            for path in labels {
                let hash = self.lib.save_label_photo(path)?;
                if !x.labels.contains(&hash) {
                    x.labels.push(hash);
                }
            }
            f.settings = Some(x);
        }
        if let Some(x) = &f.settings {
            for hash in &x.labels {
                self.lib.material_photo(hash)?;
            }
        }
        f.id = Uuid::new_v4().to_string();
        self.lib.save_profile_revision_with_stock(
            &f.id,
            &identity,
            parent,
            &serde_json::to_vec(&f)?,
            available,
        )?;
        Ok(f.id)
    }
    pub fn save_process(&self, mut process: Process) -> Result<Process> {
        process.id = Uuid::new_v4().to_string();
        process.validate()?;
        self.lib
            .save_process(&process.id, &serde_json::to_vec(&process)?)?;
        Ok(process)
    }
    fn check_process(&self, process: &Process, hardware: Hardware) -> Result<()> {
        process.validate_for(hardware)?;
        ensure!(
            serde_json::from_slice::<Process>(&self.lib.process(&process.id)?)? == *process,
            "Save this process revision before using it."
        );
        Ok(())
    }

    #[cfg(test)]
    pub fn record_test(
        &self,
        test: &layerwork_storage::MaterialTest,
        process: &Process,
        photo: Option<&Path>,
    ) -> Result<()> {
        let hardware = Hardware {
            nozzle: Nozzle::try_from(test.nozzle_mm).map_err(anyhow::Error::msg)?,
            surface: BuildSurface::try_from(test.surface.clone()).map_err(anyhow::Error::msg)?,
        };
        ensure!(
            test.process_id == process.id
                && Printer::ALL
                    .into_iter()
                    .any(|p| printer_name(&p) == test.printer && hardware.surface.supports(p)),
            "Review the tested printer, plate and process revision."
        );
        self.check_process(process, hardware)?;
        self.lib.record_material_test(test, photo)?;
        Ok(())
    }

    pub fn save_link(&self, mut link: Link, hardware: Hardware) -> Result<Link> {
        ensure!(
            hardware.surface.supports(link.printer),
            "Choose a build plate for this printer."
        );
        self.check_process(&link.process, hardware)?;
        let mut profiles = BTreeMap::new();
        for id in &link.members {
            profiles.insert(id.clone(), serde_json::from_slice(&self.lib.profile(id)?)?);
        }
        link.validate(&profiles)?;
        link.id = Uuid::new_v4().to_string();
        self.lib.save_link(
            &link.id,
            &link.members,
            &link.process.id,
            &serde_json::to_vec(&link)?,
        )?;
        Ok(link)
    }
}

impl Bench {
    /// These operations change the joint, with no new choice of stock. A
    /// transferred pin can always go back to its own solid body material.
    pub fn inlay_preview(&self, id: &str, edit: InlayEdit) -> Result<Review> {
        let mut d = self.design.clone();
        let pin = d
            .scene
            .parts
            .iter()
            .find(|p| p.id == id)
            .context("Select a pin on this plate")?;
        let selected = d.links.get_mut(id).context("Choose a linked pin")?;
        let title = match edit {
            InlayEdit::Shape(number) => {
                selected.number = number;
                format!("Use {} on {}", selected.label(), pin.name)
            }
            InlayEdit::NumberPlate => {
                let mut count = 0;
                for p in &d.scene.parts {
                    if let Some(inlay) = d.links.get_mut(&p.id) {
                        ensure!(count < 5, "Number up to five linked pins on a plate");
                        count += 1;
                        inlay.number = Some(count);
                    }
                }
                format!("Number {count} linked pins in plate order")
            }
            InlayEdit::Remove => {
                d.links.remove(id);
                format!("Remove inlay on {}", pin.name)
            }
        };
        ensure!(
            self.design.links != d.links,
            "Those inlays are already applied"
        );
        Review::new(self, title, d)
    }

    pub fn save_profile(&self, f: Filament) -> Result<String> {
        self.materials().save_profile(f)
    }
    #[cfg(test)]
    pub fn save_revision(
        &self,
        f: Filament,
        parent: Option<&str>,
        labels: &[PathBuf],
    ) -> Result<String> {
        self.materials().save_revision(f, parent, labels)
    }
    pub fn save_process(&self, process: Process) -> Result<Process> {
        self.materials().save_process(process)
    }
    pub fn save_link(&self, link: Link) -> Result<Link> {
        let hardware = self.design.hardware.get(link.printer);
        self.materials().save_link(link, hardware)
    }
    pub fn link_preview(&self, id: &str, selected: usize, test: bool, all: bool) -> Result<Review> {
        let mut d = self.design.clone();
        let lib = self.materials().lib;
        let row = lib
            .links()?
            .into_iter()
            .find(|l| l.id == id)
            .context("Choose a saved material link")?;
        let link: Link = serde_json::from_slice(&row.body)?;
        for id in &link.members {
            let profile = serde_json::from_slice(&lib.profile(id)?)?;
            ensure!(
                d.profiles.get(id).is_none_or(|p| *p == profile),
                "A different material uses this revision ID"
            );
            d.profiles.insert(id.clone(), profile);
        }
        self.check_stock(&d.profiles, &link.members.iter().cloned().collect())?;
        let unknown = link.validate(&d.profiles)?;
        ensure!(
            link.printer == d.scene.printer,
            "Switch the plate to {} first",
            printer_name(&link.printer)
        );
        if test {
            let mut pin = d.scene.parts.get(selected).context("Select a pin")?.clone();
            let original = pin.id.clone();
            pin.id = Uuid::new_v4().to_string();
            d.copy_source(&original, &pin.id);
            if let Some(assignment) = d.links.get(&original).cloned() {
                d.links.insert(pin.id.clone(), assignment);
            }
            d.add_plate()?;
            d.scene.parts.push(pin);
        }
        let mut count = 0;
        for (i, part) in d.scene.parts.iter_mut().enumerate() {
            if (test || all || i == selected) && matches!(part.shape, Shape::Pin(_)) {
                part.material = link.members[0].clone();
                d.colors.remove(&part.id);
                // Changing a material pair does not change an existing mark.
                d.links
                    .entry(part.id.clone())
                    .and_modify(|inlay| inlay.profile.clone_from(&link))
                    .or_insert_with(|| Inlay {
                        profile: link.clone(),
                        number: None,
                    });
                count += 1;
            }
        }
        ensure!(count > 0, "Choose an upright pin from the model");
        d.use_process(link.process.clone())?;
        let mut review = Review::new(
            self,
            format!(
                "{} · {count} pin(s) · {} °C bed · {} mm/s",
                if test { "New test plate" } else { "Add inlay" },
                link.bed,
                link.process.outer_mm_s
            ),
            d,
        )?;
        review.require_stock(link.members.iter().cloned());
        review.warnings.push(format!("{} becomes the project process. Check all plates. Physical adhesion requires a joint test.",link.process.name));
        if unknown {
            review
                .warnings
                .push("Missing printed bed ranges. Compatibility remains unknown.".into());
        }
        Ok(review)
    }
}

pub fn example_filaments() -> [Filament; 2] {
    [
        ("PLA+ · Lagoon", "#388B85", 205, 50., 80.),
        ("Silk PLA · Honey", "#F2B950", 220, 55., 40.),
    ]
    .map(|(name, color, nozzle_c, low, limit)| {
        let bed = Some(Range {
            min: low,
            max: low + 10.,
        });
        let mut x = Properties {
            claims: Claims {
                product: name.into(),
                material: "PLA".into(),
                diameter_mm: Some(1.75),
                first_bed: bed,
                bed,
                ..Default::default()
            },
            wall_limit_mm_s: Some(limit),
            ..Default::default()
        };
        x.tuning.first_nozzle_c = nozzle_c;
        Filament {
            name: name.into(),
            color: color.into(),
            nozzle_c,
            settings: Some(x),
            ..Default::default()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_process_layers_match_the_selected_nozzle() -> Result<()> {
        assert_eq!(Process::template(Hardware::default()), Process::default());
        for nozzle in Nozzle::ALL {
            let hardware = Hardware {
                nozzle,
                surface: BuildSurface::Smooth,
            };
            let process = Process::template(hardware);
            process.validate_for(hardware)?;
            assert_eq!(process.settings.layer_height_mm, nozzle.mm() / 2.);
            assert_eq!(process.surface, hardware.surface.studio_name());
        }
        Ok(())
    }

    #[test]
    fn a_fresh_library_starts_empty_and_preserves_prior_stock_on_reopen() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let data = tmp.path().join("layerwork");
        let library = open_library(&data)?;
        assert!(library.recent_projects()?.is_empty());
        assert!(library.profile_records()?.is_empty());
        let legacy = Filament::legacy_placeholder();
        library.save_profile(&legacy.id, &serde_json::to_vec(&legacy)?)?;
        let example = legacy.id;
        let mut stock = library.stock(&example)?;
        assert!(!stock.is_available());
        stock.available = true;
        stock.spool_label = "Shelf 2".into();
        library.save_stock(&stock)?;
        library.set_profile_archived(&example, true)?;
        let store = MaterialStore { lib: &library };
        let [first, second] = example_filaments();
        let parent = store.save_profile(first)?;
        let child = store.save_revision(second, Some(&parent), &[])?;
        let process = store.save_process(Process::default())?;
        drop(library);

        let reopened = open_library(&data)?;
        assert!(reopened.recent_projects()?.is_empty());
        assert_eq!(reopened.stock(&example)?, stock);
        assert_eq!(reopened.processes()?.len(), 2);
        assert_eq!(
            serde_json::from_slice::<Process>(&reopened.process(&process.id)?)?,
            process
        );
        let records = reopened.profile_records()?;
        assert_eq!(records.len(), 3);
        assert_eq!(records[0].id, child);
        assert_eq!(records[0].parent.as_ref(), Some(&parent));
        assert_eq!(records[0].filament_id, records[1].filament_id);
        assert!(records[2].archived);
        let shelf = crate::colors::Shelf::from_library(&reopened, &records)?;
        assert_eq!(shelf.eligible, std::collections::BTreeSet::from([child]));
        Ok(())
    }

    #[test]
    fn printed_claims_user_settings_and_observations_stay_separate() -> Result<()> {
        let mut obs = Observation {
            author: "Maker".into(),
            candidates_c: vec![205, 210],
            ..Default::default()
        };
        obs.validate()?;
        assert_eq!(obs.confirmed_c, None);
        obs.confirmed_c = Some(215);
        assert!(obs.validate().is_err());
        obs.confirmed_c = Some(205);
        obs.validate()?;
        let mut f = example_filaments()[0].clone();
        f.check()?;
        assert_eq!(f.properties().claims.nozzle, None);
        f.bed_c = 61;
        assert!(f.check().is_err());
        Ok(())
    }
    #[test]
    fn both_stages_require_confirmation_and_real_overlap() -> Result<()> {
        let [a, b] = example_filaments();
        let mut profiles = BTreeMap::from([("a".into(), a), ("b".into(), b)]);
        let mut link = Link {
            members: ["a".into(), "b".into()],
            rationale: "Lowest joint bed".into(),
            ..Link::default()
        };
        assert!(link.validate(&profiles).is_err());
        assert_eq!(link.limit(&profiles)?, Some(40.));
        assert_eq!(
            link.ranges(&profiles, true, None)?,
            BedDecision::Propose {
                overlap: Range { min: 55., max: 60. },
                celsius: 55.
            }
        );
        link.confirmed = true;
        assert!(!link.validate(&profiles)?);
        link.bed = 61;
        assert!(link.validate(&profiles).is_err());
        link.bed = 55;
        let b = profiles.get_mut("b").unwrap();
        b.settings.as_mut().unwrap().claims.first_bed = None;
        assert!(link.validate(&profiles)?);
        let b = profiles.get_mut("b").unwrap();
        b.settings.as_mut().unwrap().claims.bed = Some(Range { min: 65., max: 70. });
        b.bed_c = 67;
        assert!(link.validate(&profiles).is_err());
        Ok(())
    }
}
