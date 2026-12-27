//! A revision owns every plate, its part assignments and their immutable profiles.
pub(crate) mod merge;
pub(crate) mod printers;
use crate::workbench::Filament;
use anyhow::{ensure, Context, Result};
use layerwork_domain::{Hardware, Printer, Scene};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

// Older releases must not silently discard physical printer snapshots.
pub const SCHEMA: u32 = 10;
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Concept {
    pub brief: String,
    pub layout: usize,
    pub width: f32,
    pub depth: f32,
    pub spacing: f32,
    // Existing rack briefs only documented the footprint. Never infer
    // an approved thickness when loading one of those checkpoints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bore: Option<f32>,
    pub confirmed: bool,
}
impl Default for Concept {
    fn default() -> Self {
        Self {
            brief: String::new(),
            layout: 1,
            width: 150.,
            depth: 90.,
            spacing: 0.,
            height: Some(6.),
            bore: None,
            confirmed: false,
        }
    }
}
impl Concept {
    pub const PLATE: usize = 3;
    pub const ENCLOSURE: usize = 4;
    pub const KNOB: usize = 5;
    pub fn valid(&self) -> bool {
        !self.brief.trim().is_empty()
            && self.brief.len() <= 4096
            && self.layout <= Self::KNOB
            && self.height.is_none_or(|h| (0.1..=1500.).contains(&h))
            && (self.layout < Self::PLATE || self.height.is_some())
            && (self.layout != Self::PLATE || (self.spacing > 0. && self.spacing < self.width))
            && if self.layout == Self::KNOB {
                self.spacing == 0.
                    && self.depth == self.width
                    && self.bore.is_some_and(|b| b >= 0.1 && b < self.width - 0.1)
            } else {
                self.bore.is_none()
            }
            && self.confirmed
            && (1.0..=2000.).contains(&self.width)
            && (1.0..=2000.).contains(&self.depth)
            && (0.0..=2000.).contains(&self.spacing)
    }
}
pub const MAX_PLATES: usize = 64;

// The two original fields keep their exact wire format. New machines are
// stored by name, so adding or reordering printers cannot move a saved setup.
mod additional_printers {
    use super::*;
    use serde::{Deserializer, Serializer};

    pub type Setups = [Hardware; Printer::ALL.len() - 2];

    pub fn is_empty(setups: &Setups) -> bool {
        setups.iter().all(Hardware::is_default)
    }

    pub fn serialize<S: Serializer>(setups: &Setups, serializer: S) -> Result<S::Ok, S::Error> {
        Printer::ALL[2..]
            .iter()
            .zip(setups)
            .filter(|(_, h)| !h.is_default())
            .collect::<BTreeMap<_, _>>()
            .serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Setups, D::Error> {
        let mut setups = Setups::default();
        for (p, hardware) in BTreeMap::<Printer, Hardware>::deserialize(d)? {
            let index = p.index().checked_sub(2).ok_or_else(|| {
                serde::de::Error::custom("Duplicate hardware entry for A1 series")
            })?;
            setups[index] = hardware;
        }
        Ok(setups)
    }
}

/// A checkpoint keeps all setups so a printer override in Studio is
/// reproducible even after the desktop's defaults have changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PrinterSetups {
    pub a1: Hardware,
    pub a1_mini: Hardware,
    #[serde(
        with = "additional_printers",
        skip_serializing_if = "additional_printers::is_empty"
    )]
    pub additional: additional_printers::Setups,
}

impl PrinterSetups {
    pub fn get(&self, printer: Printer) -> Hardware {
        match printer {
            Printer::A1 => self.a1,
            Printer::A1Mini => self.a1_mini,
            _ => self.additional[printer.index() - 2],
        }
    }

    pub fn get_mut(&mut self, printer: Printer) -> &mut Hardware {
        match printer {
            Printer::A1 => &mut self.a1,
            Printer::A1Mini => &mut self.a1_mini,
            _ => &mut self.additional[printer.index() - 2],
        }
    }

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn validate(&self) -> Result<()> {
        for printer in Printer::ALL {
            let hardware = self.get(printer);
            ensure!(
                printer.supports_nozzle(hardware.nozzle),
                "Unsupported nozzle for {}",
                printer.studio_name()
            );
            let surface = hardware.surface;
            ensure!(
                surface.supports(printer),
                "{} is unavailable for {}",
                surface.label(),
                crate::workbench::printer_name(&printer)
            );
        }
        Ok(())
    }
}

#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Source {
    pub file_name: String,
    pub scale_mm: Option<f64>,
    pub warnings: Vec<String>,
    pub author: String,
    pub license: String,
    pub url: String,
    pub retrieved: String,
    pub restrictions: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub printer: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub filament: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub process: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Design {
    pub schema: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concept: Option<Concept>,
    #[serde(default, skip_serializing_if = "PrinterSetups::is_default")]
    pub hardware: PrinterSetups,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub instances: BTreeMap<Printer, printers::Instance>,
    // Keep the 0.1 scene as the active plate. Others are stored in plate order.
    pub scene: Scene,
    #[serde(default)]
    other_plates: Vec<Scene>,
    #[serde(default)]
    active: usize,
    pub profiles: BTreeMap<String, Filament>,
    // Source bytes are content-addressed. The same bytes can arrive twice
    // with different licenses, attribution, retrieval dates or STL scales.
    pub sources: BTreeMap<String, String>,
    // Archival text only. Geometry is always evaluated from the typed recipe.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub cad_sources: BTreeMap<String, String>,
    #[serde(default)]
    origins: BTreeMap<String, Source>,
    // One immutable attribution record per import, referenced by each part
    // from that import. A 512-piece assembly still stores its notes once.
    #[serde(default)]
    origin_refs: BTreeMap<String, String>,
    #[serde(default)]
    pub process: Option<crate::materials::Process>,
    #[serde(default)]
    pub links: BTreeMap<String, crate::materials::Inlay>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub colors: BTreeMap<String, crate::colors::ColorPlan>,
    pub wall_speed: f64,
    #[serde(default)]
    pub clearance: layerwork_domain::FitOptions,
}

impl Design {
    pub fn new(mut scene: Scene) -> Self {
        let filament = Filament::default();
        for part in &mut scene.parts {
            part.material = filament.id.clone();
        }
        Self {
            schema: SCHEMA,
            concept: None,
            hardware: PrinterSetups::default(),
            instances: BTreeMap::new(),
            scene,
            other_plates: vec![],
            active: 0,
            profiles: BTreeMap::from([(filament.id.clone(), filament)]),
            sources: BTreeMap::new(),
            cad_sources: BTreeMap::new(),
            origins: BTreeMap::new(),
            origin_refs: BTreeMap::new(),
            process: None,
            links: BTreeMap::new(),
            colors: BTreeMap::new(),
            wall_speed: 40.0,
            clearance: Default::default(),
        }
    }

    /// New geometry inherits the project's original fallback. An old
    /// model and a newly added part must share one manual tray assignment.
    pub fn starter_material(&self) -> String {
        if self.profiles.contains_key(Filament::LEGACY_ID) {
            Filament::LEGACY_ID.into()
        } else {
            Filament::GENERIC_ID.into()
        }
    }

    pub fn read(bytes: &[u8]) -> Result<Self> {
        let mut design: Self = serde_json::from_slice(bytes)?;
        ensure!(design.schema > 0, "Invalid design schema");
        // Upgrading the in-memory representation never rewrites the checkpoint.
        if design.schema < 4 {
            // Older files used the byte hash as the only attribution key.
            // Keep those records and bind every existing part before edits.
            design.origin_refs = design
                .sources
                .iter()
                .filter(|(_, hash)| design.origins.contains_key(*hash))
                .map(|(id, hash)| (id.clone(), hash.clone()))
                .collect();
        }
        if design.schema < 6 {
            ensure!(
                design.links.values().all(|inlay| inlay.number.is_none()),
                "Number inlays require design schema 6"
            );
        }
        ensure!(
            design.schema >= 8 || design.hardware.is_default(),
            "Printer defaults require design schema 8"
        );
        ensure!(
            design.schema >= 9 || design.instances.is_empty(),
            "Printer instances require design schema 9"
        );
        design.schema = design.schema.max(SCHEMA);
        design.validate()?;
        Ok(design)
    }

    /// A newer file may contain unknown regions or constraints. Inspection can
    /// use the known fields, but edits, transfers and exports must be lossless.
    pub fn supported(&self) -> Result<()> {
        ensure!(
            self.schema <= SCHEMA,
            "Design schema {} requires a newer Layerwork. Only inspection is available.",
            self.schema
        );
        Ok(())
    }

    pub fn read_supported(bytes: &[u8]) -> Result<Self> {
        let d = Self::read(bytes)?;
        d.supported()?;
        Ok(d)
    }

    pub fn source(&self, id: &str) -> Option<&Source> {
        self.origins.get(self.origin_refs.get(id)?)
    }

    pub fn register_source(&mut self, source: Source) -> String {
        let key = uuid::Uuid::new_v4().to_string();
        self.origins.insert(key.clone(), source);
        key
    }

    pub fn set_source(&mut self, id: &str, hash: Option<String>, key: Option<String>) {
        if let Some(hash) = hash {
            self.sources.insert(id.into(), hash);
        } else {
            self.sources.remove(id);
        }
        let previous = if let Some(key) = key {
            self.origin_refs.insert(id.into(), key)
        } else {
            self.origin_refs.remove(id)
        };
        if let Some(old) = previous {
            if !self.origin_refs.values().any(|key| *key == old) {
                self.origins.remove(&old);
            }
        }
    }

    pub fn copy_source(&mut self, original: &str, copy: &str) {
        self.set_source(
            copy,
            self.sources.get(original).cloned(),
            self.origin_refs.get(original).cloned(),
        );
    }

    pub fn validate(&self) -> Result<()> {
        self.hardware.validate()?;
        ensure!(
            self.cad_sources.len() <= 512 * MAX_PLATES
                && self.cad_sources.values().all(|s| s.len() <= 2048),
            "CadQuery source exceeds project limits"
        );
        ensure!(
            self.concept.as_ref().is_none_or(Concept::valid),
            "Invalid concept dimensions or description"
        );
        for (printer, instance) in &self.instances {
            instance.validate()?;
            ensure!(
                instance.model == *printer && instance.hardware == self.hardware.get(*printer),
                "Printer snapshot disagrees with the configured hardware"
            );
        }
        ensure!(
            self.origin_refs
                .iter()
                .all(|(id, key)| self.sources.contains_key(id) && self.origins.contains_key(key)),
            "A part has an incomplete source record"
        );
        ensure!(
            self.active < self.count() && self.count() <= MAX_PLATES,
            "Invalid plate index"
        );
        if let Some(process) = &self.process {
            process.validate()?;
        }
        let mut ids = BTreeSet::new();
        let mut triangles = 0usize;
        for (index, scene) in self.plates().enumerate() {
            ensure!(scene.parts.len() <= 512, "Too many parts on one plate");
            for part in &scene.parts {
                ensure!(
                    !part.id.is_empty() && ids.insert(&part.id),
                    "Duplicate or missing part ID for {}",
                    part.name
                );
                ensure!(
                    self.profiles.contains_key(&part.material),
                    "Plate {} · Missing material for {}",
                    index + 1,
                    part.name
                );
                triangles += if let Some(inlay) = self.links.get(&part.id) {
                    let link = &inlay.profile;
                    ensure!(
                        matches!(part.shape, layerwork_domain::Shape::Pin(_))
                            && part.material == link.members[0],
                        "Assign a single material before changing the pin into another shape"
                    );
                    ensure!(
                        !self.colors.contains_key(&part.id),
                        "A part cannot have both an inlay and color bands"
                    );
                    link.validate_snapshot(&self.profiles)?;
                    let (body, insert) = inlay.meshes(part)?;
                    body.triangles.len() + insert.triangles.len()
                } else if let Some(plan) = self.colors.get(&part.id) {
                    plan.meshes(part, &self.profiles)?
                        .iter()
                        .map(|mesh| mesh.triangles.len())
                        .sum::<usize>()
                } else {
                    part.placed_mesh()
                        .map_err(anyhow::Error::msg)?
                        .triangles
                        .len()
                };
                ensure!(
                    triangles <= layerwork_domain::MAX_PROJECT_TRIANGLES,
                    "The project exceeds 1,000,000 triangles across all plates. Remove parts or import into a separate project."
                );
            }
        }
        ensure!(
            self.links.keys().all(|id| ids.contains(id)),
            "Missing linked pin"
        );
        ensure!(
            self.colors.keys().all(|id| ids.contains(id)),
            "Color bands reference a missing part"
        );
        Ok(())
    }

    pub fn bytes(&self) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(self)?)
    }

    pub fn fit(&self) -> layerwork_domain::Fit {
        self.check_plate(&self.scene)
    }

    pub fn check_plate(&self, scene: &Scene) -> layerwork_domain::Fit {
        let mut fit = scene.fit_with(&self.clearance_for(scene.printer, &self.clearance));
        for part in &scene.parts {
            if let layerwork_domain::Shape::Mesh(mesh) = &part.shape {
                for issue in mesh.surface_issues().unwrap_or_else(|reason| vec![reason]) {
                    fit.errors.push(format!("{}: {issue}", part.name));
                    fit.offending.insert(part.id.clone());
                }
            }
        }
        fit
    }

    pub fn validation_summary(&self) -> String {
        let count = self
            .plates()
            .filter(|scene| !scene.parts.is_empty())
            .map(|scene| self.check_plate(scene).errors.len())
            .sum::<usize>();
        if count == 0 {
            "Passed".into()
        } else {
            format!("Review ({count} findings)")
        }
    }
    pub fn effective_clearance(
        &self,
        base: &layerwork_domain::FitOptions,
    ) -> layerwork_domain::FitOptions {
        self.clearance_for(self.scene.printer, base)
    }
    pub fn clearance_for(
        &self,
        printer: Printer,
        base: &layerwork_domain::FitOptions,
    ) -> layerwork_domain::FitOptions {
        let mut areas = base.clone();
        if self
            .process
            .as_ref()
            .is_some_and(|p| p.settings.prime_tower)
        {
            let depth = printer.bed_mm()[1];
            // Leave 15 mm of clearance left of the configured tower origin.
            let x = if printer.dual_nozzle() { 25. } else { 0. };
            areas.reserved.push(([x, depth - 64.], [x + 64., depth]));
        }
        areas
    }
    pub fn pin_variants(&mut self, id: &str) -> Result<()> {
        let original = self
            .scene
            .parts
            .iter()
            .find(|p| p.id == id && matches!(p.shape, layerwork_domain::Shape::Pin(_)))
            .context("Choose an editable pin")?;
        let mut source = self.scene.clone();
        source.parts = vec![original.clone()];
        let template =
            layerwork_domain::Proposal::pin_plate(&source).map_err(anyhow::Error::msg)?;
        let rotation = original.placement.rotation_deg;
        let link = self.links.get(id).cloned();
        let colors = self.colors.get(id).cloned();
        for part in &self.scene.parts {
            self.links.remove(&part.id);
            self.colors.remove(&part.id);
        }
        let mut after = template.preview().clone();
        for (i, part) in after.parts.iter_mut().enumerate() {
            if self
                .other_plates
                .iter()
                .flat_map(|s| &s.parts)
                .any(|p| p.id == part.id)
            {
                part.id = uuid::Uuid::new_v4().to_string();
            }
            if let Some(mut inlay) = link.clone() {
                if inlay.number.is_some() {
                    inlay.number = Some(i as u8 + 1);
                    part.placement.rotation_deg = rotation;
                }
                self.links.insert(part.id.clone(), inlay);
            }
            if let Some(plan) = &colors {
                self.colors.insert(part.id.clone(), plan.clone());
            }
            self.copy_source(id, &part.id);
        }
        self.scene = after;
        Ok(())
    }

    /// Preserve the original Studio order for historical exports. Links
    /// specify their own material order, followed by remaining revisions in
    /// key order. New banded objects use their physical low-to-high order.
    pub fn material_order(&self, scene: &Scene) -> Vec<String> {
        let mut linked = Vec::new();
        let mut remaining = Vec::new();
        let mut banded = false;
        for part in &scene.parts {
            if let Some(link) = self.link(&part.id) {
                linked.extend(link.members.iter().cloned());
            } else if let Some(plan) = self.colors.get(&part.id) {
                banded = true;
                remaining.extend(plan.profiles.iter().cloned());
            } else {
                remaining.push(part.material.clone());
            }
        }
        if !banded {
            remaining.sort_unstable();
        }
        let mut seen = BTreeSet::new();
        linked
            .into_iter()
            .chain(remaining)
            .filter(|id| seen.insert(id.clone()))
            .collect()
    }

    pub fn used(&self) -> BTreeSet<String> {
        self.material_order(&self.scene).into_iter().collect()
    }

    pub fn count(&self) -> usize {
        self.other_plates.len() + 1
    }
    pub fn plate(&self) -> usize {
        self.active + 1
    }

    pub fn plates(&self) -> impl Iterator<Item = &Scene> {
        self.other_plates[..self.active]
            .iter()
            .chain(std::iter::once(&self.scene))
            .chain(&self.other_plates[self.active..])
    }

    pub fn select(&mut self, number: usize) -> Result<()> {
        ensure!(
            (1..=self.count()).contains(&number),
            "Select a plate from 1 to {}",
            self.count()
        );
        let new_index = number - 1;
        if new_index != self.active {
            let index = if new_index > self.active {
                new_index - 1
            } else {
                new_index
            };
            let next = self.other_plates.remove(index);
            let old = std::mem::replace(&mut self.scene, next);
            let old_position = self.active - usize::from(new_index < self.active);
            self.other_plates.insert(old_position, old);
            self.active = new_index;
        }
        Ok(())
    }

    pub fn arrange(
        &mut self,
        spacing_mm: f64,
        clearance: layerwork_domain::FitOptions,
    ) -> Result<()> {
        let mut input = self.scene.clone();
        input.spacing_mm = spacing_mm;
        let mut plates = input
            .pack_plates(&self.effective_clearance(&clearance))
            .map_err(anyhow::Error::msg)?
            .into_iter();
        ensure!(
            self.other_plates.len() + plates.len() <= MAX_PLATES,
            "More than {MAX_PLATES} plates needed"
        );
        self.scene = plates.next().context("Arrange at least one part")?;
        self.other_plates.extend(plates);
        self.clearance = clearance;
        Ok(())
    }

    /// Resize one part by a relative multiplier. The immutable source, recipe,
    /// plate membership and stock assignments are unchanged.
    pub fn scale_part(&mut self, id: &str, factor: f64) -> Result<()> {
        let part = self
            .scene
            .parts
            .iter()
            .find(|part| part.id == id)
            .context("Select a part on the active plate")?;
        let placement = part.scaled_placement(factor).map_err(anyhow::Error::msg)?;
        self.apply_edit(layerwork_domain::Edit::Transform {
            id: id.into(),
            placement,
        })
    }

    fn inherit_part(&mut self, original: &str, copy: &str) {
        self.copy_source(original, copy);
        if let Some(source) = self.cad_sources.get(original).cloned() {
            self.cad_sources.insert(copy.into(), source);
        }
        if let Some(plan) = self.colors.get(original).cloned() {
            self.colors.insert(copy.into(), plan);
        }
        if let Some(link) = self.links.get(original).cloned() {
            self.links.insert(copy.into(), link);
        }
    }

    /// Copy into the selected plate, without changing the source selection or
    /// applying a printer-dependent transform.
    pub fn copy_part_from(
        &mut self,
        source_plate: usize,
        id: &str,
        new_id: String,
        offset_mm: [f64; 3],
    ) -> Result<()> {
        ensure!(
            (1..=self.count()).contains(&source_plate),
            "Choose a source plate"
        );
        let mut part = self
            .plates()
            .nth(source_plate - 1)
            .and_then(|s| s.parts.iter().find(|p| p.id == id))
            .context("Choose a part on the source plate")?
            .clone();
        part.id = new_id.clone();
        part.name.push_str(" copy");
        for (value, offset) in part.placement.xyz.iter_mut().zip(offset_mm) {
            *value += offset;
        }
        self.apply_edit(layerwork_domain::Edit::Add(part))?;
        self.inherit_part(id, &new_id);
        Ok(())
    }

    fn check_single_color(&self, id: &str) -> bool {
        !self.colors.contains_key(id) && !self.links.contains_key(id)
    }

    pub fn union_pattern(
        &mut self,
        target: &str,
        tool: &str,
        offsets_mm: &[[f64; 3]],
        budget: layerwork_domain::SolidBudget,
    ) -> Result<()> {
        ensure!(
            self.check_single_color(target) && self.check_single_color(tool),
            "Assign one color to each part before combining solids"
        );
        let index = |id: &str| {
            self.scene
                .parts
                .iter()
                .position(|p| p.id == id)
                .context("Choose two parts on the active plate")
        };
        let (base, operand) = (index(target)?, index(tool)?);
        let shape = self.scene.parts[base]
            .union_pattern_with_budget(&self.scene.parts[operand], offsets_mm, budget)
            .map_err(anyhow::Error::msg)?;
        self.apply_edit(layerwork_domain::Edit::Reshape {
            id: target.into(),
            shape,
        })?;
        // As for a single Boolean, retain attribution for the consumed operand.
        self.scene.parts.remove(operand);
        Ok(())
    }

    pub fn apply_edit(&mut self, edit: layerwork_domain::Edit) -> Result<()> {
        self.apply_edit_with_budget(edit, Default::default())
    }

    pub(crate) fn apply_edit_with_budget(
        &mut self,
        edit: layerwork_domain::Edit,
        budget: layerwork_domain::SolidBudget,
    ) -> Result<()> {
        use layerwork_domain::{Edit, Proposal};
        // A modeling split or boolean changes topology and part identity.
        // Require a deliberate choice before discarding an existing layout.
        match &edit {
            Edit::Split { id, .. } => ensure!(
                self.check_single_color(id),
                "Assign one color before splitting this part into separate objects"
            ),
            Edit::Boolean { target, tool, .. } => ensure!(
                self.check_single_color(target) && self.check_single_color(tool),
                "Assign one color to each part before combining solids"
            ),
            _ => {}
        }
        let inherit = match &edit {
            Edit::Duplicate { id, new_id, .. } | Edit::Split { id, new_id, .. } => {
                Some((id.clone(), new_id.clone()))
            }
            _ => None,
        };
        let obsolete = match &edit {
            Edit::Reshape { id, .. } | Edit::Remove { id } | Edit::Split { id, .. } => {
                vec![id.clone()]
            }
            Edit::Boolean { target, tool, .. } => vec![target.clone(), tool.clone()],
            _ => Vec::new(),
        };
        let removed = match &edit {
            Edit::Assign { id, .. } => Some((id.clone(), false)),
            Edit::Remove { id } => Some((id.clone(), true)),
            _ => None,
        };
        let rescaled = match &edit {
            Edit::Transform { id, placement } => self
                .scene
                .parts
                .iter()
                .find(|part| part.id == *id && part.placement.scale != placement.scale)
                .map(|part| (id.clone(), placement.scale / part.placement.scale)),
            _ => None,
        };
        Proposal::edit_with_budget(
            &self.scene,
            edit,
            &self.effective_clearance(&self.clearance),
            budget,
        )
        .map_err(anyhow::Error::msg)?
        .apply(&mut self.scene)
        .map_err(anyhow::Error::msg)?;
        for id in obsolete {
            self.cad_sources.remove(&id);
        }
        if let Some((id, factor)) = rescaled {
            if let Some(plan) = self.colors.get_mut(&id) {
                // Cut offsets are measured from the minimum of the placed
                // part, so each plane moves proportionally along its axis.
                for offset in &mut plan.offsets_mm {
                    *offset *= factor;
                }
            }
        }
        if let Some((id, deleted)) = removed {
            self.links.remove(&id);
            self.colors.remove(&id);
            if deleted {
                self.set_source(&id, None, None);
            }
        }
        if let Some((original, copy)) = inherit {
            self.inherit_part(&original, &copy);
        }
        Ok(())
    }

    pub fn add_plate(&mut self) -> Result<()> {
        ensure!(
            self.count() < MAX_PLATES,
            "Use up to {MAX_PLATES} plates per project"
        );
        self.other_plates.push(Scene {
            printer: self.scene.printer,
            spacing_mm: self.scene.spacing_mm,
            parts: vec![],
        });
        self.select(self.count())
    }

    /// Append a complete copy without rearranging either plate. Source records
    /// and profile snapshots are immutable, while all per-part bindings need
    /// their own keys so edits on one plate cannot affect its sibling.
    pub fn duplicate_plate(&mut self) -> Result<()> {
        ensure!(
            self.count() < MAX_PLATES,
            "Use up to {MAX_PLATES} plates per project"
        );
        let mut copy = self.scene.clone();
        for part in &mut copy.parts {
            let source = std::mem::replace(&mut part.id, uuid::Uuid::new_v4().to_string());
            self.inherit_part(&source, &part.id);
        }
        self.other_plates.push(copy);
        self.select(self.count())
    }

    /// The desktop requires explicit approval before dropping populated plates.
    pub fn remove_plate(&mut self) -> Result<()> {
        ensure!(self.count() > 1, "Keep at least one plate");
        for part in std::mem::take(&mut self.scene.parts) {
            self.links.remove(&part.id);
            self.colors.remove(&part.id);
            self.cad_sources.remove(&part.id);
            self.set_source(&part.id, None, None);
        }
        self.remove_empty()
    }

    pub fn move_part(&mut self, id: &str, target: usize) -> Result<()> {
        ensure!(
            self.plate() != target && (1..=self.count()).contains(&target),
            "Choose another plate"
        );
        let pos = self
            .scene
            .parts
            .iter()
            .position(|p| p.id == id)
            .context("Select a part")?;
        let part = self.scene.parts.remove(pos);
        self.select(target)?;
        self.scene.parts.push(part);
        Ok(())
    }

    pub fn remove_empty(&mut self) -> Result<()> {
        ensure!(
            self.count() > 1 && self.scene.parts.is_empty(),
            "Only an empty extra plate can be removed"
        );
        self.active = self.active.min(self.other_plates.len() - 1);
        self.scene = self.other_plates.remove(self.active);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn previous_designs_default_to_actual_size_and_scaled_designs_record_their_schema() -> Result<()>
    {
        let mut original = Design::new(Scene::rack());
        original.schema = 6;
        let before = original.bytes()?;
        let mut design = Design::read_supported(&before)?;
        let part = &design.scene.parts[0];
        assert_eq!(part.placement.scale, 1.);
        let old = part.bounds().map_err(anyhow::Error::msg)?.size();
        assert!(design.scale_part("rack", 0.).is_err());
        assert!(design.scale_part("rack", f64::NAN).is_err());
        assert!(design.scale_part("missing", 0.5).is_err());
        design.scale_part("rack", 0.5)?;
        design.schema = 7;
        let scaled = design.bytes()?;
        // Schema 7 recorded scaling before projects carried printer setups.
        assert!(!String::from_utf8_lossy(&scaled).contains("\"hardware\""));
        let half = Design::read_supported(&scaled)?;
        assert_eq!(half.schema, SCHEMA);
        assert!(half.hardware.is_default());
        assert_eq!(design.bytes()?, scaled);
        design.hardware.a1.nozzle = layerwork_domain::Nozzle::Mm06;
        assert!(Design::read_supported(&design.bytes()?).is_err());
        let part = &half.scene.parts[0];
        assert_eq!(part.placement.scale, 0.5);
        assert_eq!(
            part.bounds().map_err(anyhow::Error::msg)?.size(),
            old.map(|v| v / 2.)
        );
        let mut invalid = serde_json::to_value(&half)?;
        invalid["scene"]["parts"][0]["placement"]["scale"] = serde_json::json!(-1.);
        assert!(Design::read_supported(&serde_json::to_vec(&invalid)?).is_err());
        assert_eq!(before, original.bytes()?);
        Ok(())
    }

    #[test]
    fn legacy_records_follow_the_control_pin_into_new_variants() -> Result<()> {
        let mut before = Design::new(Scene::pins());
        let hash = "a".repeat(64);
        let origin = Source {
            author: "Fixture Author".into(),
            ..Source::default()
        };
        before.sources.insert("pin-3".into(), hash.clone());
        before.origins.insert(hash.clone(), origin.clone());
        let mut legacy = serde_json::to_value(&before)?;
        legacy["schema"] = serde_json::json!(3);
        legacy.as_object_mut().unwrap().remove("origin_refs");
        let mut next = Design::read(&serde_json::to_vec(&legacy)?)?;
        assert!(next.source("pin-3") == Some(&origin));
        next.pin_variants("pin-3")?;
        let next = Design::read(&next.bytes()?)?;
        assert_eq!(next.origins.len(), 1);
        for part in &next.scene.parts {
            assert_eq!(next.sources[&part.id], hash);
            assert!(next.source(&part.id) == Some(&origin));
        }
        let mut broken = next.clone();
        broken.origins.clear();
        assert!(Design::read(&broken.bytes()?).is_err());
        Ok(())
    }

    #[test]
    fn deleting_a_part_releases_only_its_own_source_reference() -> Result<()> {
        use layerwork_domain::Edit;
        let mut d = Design::new(Scene::pins());
        let id = d.scene.parts[0].id.clone();
        let key = d.register_source(Source::default());
        d.set_source(&id, Some("b".repeat(64)), Some(key.clone()));
        d.apply_edit(Edit::Duplicate {
            id: id.clone(),
            new_id: "copy".into(),
            offset_mm: [0., 35., 0.],
        })?;
        d.add_plate()?;
        d.select(1)?;
        d.move_part("copy", 2)?;
        d.select(1)?;
        d.apply_edit(Edit::Remove { id: id.clone() })?;
        let mut d = Design::read(&d.bytes()?)?;
        assert!(!d.sources.contains_key(&id));
        assert!(d.source(&id).is_none());
        assert_eq!(d.origin_refs["copy"], key);
        assert!(d.source("copy").is_some());
        d.select(2)?;
        d.apply_edit(Edit::Remove { id: "copy".into() })?;
        assert!(d.sources.is_empty());
        assert!(d.origins.is_empty());
        Ok(())
    }

    #[test]
    fn selecting_a_plate_preserves_order_and_stable_ids() -> Result<()> {
        let mut d = Design::new(Scene::pins());
        let original = d.scene.clone();
        d.add_plate()?;
        d.add_plate()?;
        d.select(1)?;
        d.move_part("pin-1", 2)?;
        assert_eq!(d.plate(), 2);
        let mut d = Design::read(&d.bytes()?)?;
        assert_eq!(
            d.plates().map(|s| s.parts.len()).collect::<Vec<_>>(),
            [4, 1, 0]
        );
        assert_eq!(d.scene.parts[0], original.parts[0]);
        d.select(3)?;
        d.remove_empty()?;
        assert_eq!(d.plate(), 2);
        assert!(d.select(0).is_err());
        Ok(())
    }
}
