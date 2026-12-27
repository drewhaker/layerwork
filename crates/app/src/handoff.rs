//! Resolve exactly the same material and process rules in review and export.
use crate::workbench::{printer_name, Design};
use anyhow::{ensure, Context, Result};
use layerwork_domain::Printer;
use layerwork_studio as studio;
use std::collections::{BTreeMap, BTreeSet};
type Slots = BTreeMap<String, Option<u8>>;

const MULTIPLE: &str =
    "Multiple filaments. Confirm material compatibility and purge settings in Studio.";
const UNASSIGNED: &str = "Some trays are unassigned. Map the filaments in Studio. Your saved tray plan will stay unchanged.";
const BED: &str = "Filaments use different bed temperatures. Check the first and later layers in Studio before slicing.";

fn material_warnings(slots: &Slots, different_beds: bool) -> Vec<String> {
    let mut messages = Vec::new();
    if slots.len() > 1 {
        messages.push(MULTIPLE.to_owned());
        if slots.values().any(Option::is_none) {
            messages.push(UNASSIGNED.to_owned());
        }
        if different_beds {
            messages.push(BED.to_owned());
        }
    }
    messages
}

pub struct Handoff {
    pub materials: Vec<studio::Material>,
    pub settings: Option<studio::ExportSettings>,
    pub warnings: Vec<String>,
}

impl Design {
    pub fn nonempty_plates(&self) -> Vec<usize> {
        self.plates()
            .enumerate()
            .filter_map(|(i, scene)| (!scene.parts.is_empty()).then_some(i + 1))
            .collect()
    }

    /// Borrow each selected scene as the active plate without copying potentially
    /// large meshes. Always restore the editor's plate and saved printer, even
    /// when a validation error interrupts the review.
    fn visit_plates<T>(
        &mut self,
        numbers: &[usize],
        printer: Option<Printer>,
        mut visit: impl FnMut(&Self, usize) -> Result<T>,
    ) -> Result<Vec<T>> {
        let active = self.plate();
        let result = numbers
            .iter()
            .map(|&n| {
                self.select(n)?;
                let saved = self.scene.printer;
                self.scene.printer = printer.unwrap_or(saved);
                let result = visit(self, n);
                self.scene.printer = saved;
                result
            })
            .collect();
        self.select(active)?;
        result
    }

    /// Source numbers are one-based. The caller's order determines the order
    /// in Studio. Empty plates are never silently skipped.
    pub fn selected_materials(&mut self, numbers: &[usize]) -> Result<BTreeSet<String>> {
        ensure!(
            (1..=36).contains(&numbers.len()),
            "Choose 1–36 nonempty plates"
        );
        let available = self.nonempty_plates();
        let mut seen = BTreeSet::new();
        for &n in numbers {
            ensure!(
                (1..=self.count()).contains(&n),
                "Plate {n} is outside 1–{}",
                self.count()
            );
            ensure!(seen.insert(n), "Plate {n} was selected twice");
            ensure!(available.contains(&n), "Plate {n} is empty");
        }
        let used: BTreeSet<_> = self
            .visit_plates(numbers, None, |d, _| Ok(d.used()))?
            .into_iter()
            .flatten()
            .collect();
        ensure!(
            used.len() <= studio::MAX_PROJECT_FILAMENTS,
            "Choose at most {} filament revisions across all selected plates",
            studio::MAX_PROJECT_FILAMENTS
        );
        Ok(used)
    }

    /// Validate one project-wide slot plan, then resolve every local plate
    /// against its own subset. Different materials keep both of their bed
    /// settings. A repeated revision has one set of values across the file.
    pub fn resolve_plates(
        &mut self,
        numbers: &[usize],
        override_printer: Option<Printer>,
        slots: &Slots,
    ) -> Result<Vec<Handoff>> {
        let used = self.selected_materials(numbers)?;
        validate_slots(&used, slots)?;
        let printer = override_printer.unwrap_or(
            self.plates()
                .nth(numbers[0] - 1)
                .context("Missing plate")?
                .printer,
        );
        let slicer = studio::Slicer::for_printer(printer);
        let mut limit = studio::Slicer::material_limit(printer);
        if let Some(m) = self.instances.get(&printer) {
            limit = limit.min(usize::from(m.feed.inputs()));
            if m.feed.inputs() == 1 {
                ensure!(
                    slots.values().all(Option::is_none),
                    "Clear tray assignments on a single spool printer."
                );
            }
        }
        ensure!(
            numbers.len() <= slicer.max_plates(),
            "{} supports up to {} plates",
            slicer.name(),
            slicer.max_plates()
        );
        ensure!(used.len()<=limit,"{} supports up to {limit} filament(s). Choose a compatible printer or fewer filaments.", printer.studio_name());
        if slicer == studio::Slicer::PrusaSlicer {
            ensure!(
                slots.values().all(Option::is_none),
                "Clear AMS assignments before exporting to PrusaSlicer"
            );
        }
        let mut machine = None;
        let mut by_revision = BTreeMap::new();
        let mut plans = self.visit_plates(numbers, override_printer, |d, n| {
            let printer = d.scene.printer;
            ensure!(
                machine.replace(printer).is_none_or(|old| old == printer),
                "Plate {n} uses a different printer. Choose one printer for this handoff."
            );
            let local = d
                .used()
                .into_iter()
                .map(|id| {
                    let slot = slots[&id];
                    (id, slot)
                })
                .collect();
            let handoff = d
                .resolve_materials(&local)
                .map_err(|e| anyhow::anyhow!("Plate {n} · {e:#}"))?;
            let settings = handoff
                .settings
                .as_ref()
                .context("Missing process settings")?;
            for (material, profile) in handoff.materials.iter().zip(&settings.filaments) {
                let stages = (profile.first_bed_c, material.bed_c);
                ensure!(
                    by_revision.insert(material.revision.clone(), stages)
                        .is_none_or(|saved| saved == stages),
                    "Plate {n} uses different bed settings for the same filament revision. Review linked profiles or export the plates separately."
                );
            }
            Ok(handoff)
        })?;

        // Two single-material plates can still need a project-wide warning.
        let different_beds = by_revision.values().copied().collect::<BTreeSet<_>>().len() > 1;
        if slicer == studio::Slicer::PrusaSlicer {
            if different_beds {
                plans[0].warnings.push(
                    "Check the differing bed temperatures in PrusaSlicer before slicing.".into(),
                );
            }
            return Ok(plans);
        }
        for message in material_warnings(slots, different_beds) {
            if !plans.iter().any(|plan| plan.warnings.contains(&message)) {
                plans[0].warnings.push(message);
            }
        }
        Ok(plans)
    }

    /// Inspect the final color proposal without assuming which physical
    /// trays will be used. Actual slot warnings belong to the export review.
    pub fn check_color_process(&self) -> Result<Vec<String>> {
        let slots = self.used().into_iter().map(|id| (id, None)).collect();
        let mut warnings = self.resolve_materials(&slots)?.warnings;
        warnings.retain(|message| message != UNASSIGNED);
        Ok(warnings)
    }

    pub fn resolve_materials(&self, slots: &Slots) -> Result<Handoff> {
        let order = self.material_order(&self.scene);
        validate_slots(&order.iter().cloned().collect(), slots)?;
        let mut overrides = BTreeMap::new();
        let mut warnings = vec![];
        let hardware = self.hardware.get(self.scene.printer);
        ensure!(
            hardware.surface.supports(self.scene.printer),
            "Review the build plate for this printer"
        );

        let process = self.effective_process();
        if self.process.is_some() {
            ensure!(self.wall_speed == process.outer_mm_s && self.clearance.brim_mm==process.settings.brim_mm,"The saved process and draft settings differ. Apply a matching process or save a new one.");
        }
        process.validate_for(hardware)?;
        let mut checked = BTreeSet::new();
        for link in self.active_links() {
            if !checked.insert(&link.id) {
                continue;
            }
            ensure!(
                link.printer == self.scene.printer,
                "The linked test uses {}. Make a new link for this printer.",
                printer_name(&link.printer)
            );
            ensure!(
                self.process.as_ref() == Some(&link.process),
                "The pinned process changed. Review a new link for this plate."
            );
            if link.validate(&self.profiles)? {
                warnings
                    .push("Incomplete bed ranges. Material compatibility remains unknown.".into());
            }
            for id in &link.members {
                let values = (link.first_bed, link.bed);
                ensure!(
                    overrides.insert(id, values).is_none_or(|old| old == values),
                    "Links disagree on the bed settings"
                );
            }
        }
        let mut materials = vec![];
        let mut filaments = vec![];
        let mut temperatures = BTreeSet::new();
        for id in order {
            let f = self
                .profiles
                .get(&id)
                .context("Missing material revision")?;
            ensure!(id == f.id, "Mismatched material revision");
            if f.settings.is_some() || self.process.is_some() {
                f.compatible(self.scene.printer, &process)?;
            } else {
                f.check()?;
            }

            let properties = f.properties();
            if properties.nozzle_mm != hardware.nozzle.mm()
                || properties.surface != hardware.surface.studio_name()
            {
                warnings.push(format!(
                    "{} · Check temperatures and flow for the {} mm nozzle and {}.",
                    f.name,
                    hardware.nozzle.mm(),
                    hardware.surface.label()
                ));
            }
            let mut tuning = properties.tuning;
            if tuning.measured_k.take().is_some() {
                warnings.push(format!(
                    "{} · K is evidence only. Review printer calibration separately.",
                    f.name
                ));
            }
            let stages = overrides
                .get(&id)
                .copied()
                .unwrap_or((tuning.first_bed_c, f.bed_c));
            temperatures.insert(stages);
            tuning.first_bed_c = stages.0;
            let material = studio::Material {
                slot: slots[&id],
                revision: id,
                name: f.name.clone(),
                family: f.family.clone(),
                color: f.color.clone(),
                nozzle_c: f.nozzle_c,
                bed_c: stages.1,
            };
            materials.push(material);
            filaments.push(tuning);
        }
        if studio::Slicer::for_printer(self.scene.printer) == studio::Slicer::BambuStudio {
            warnings.extend(material_warnings(slots, temperatures.len() > 1));
        } else {
            warnings.push("Select your installed Prusa printer preset and check the sheet before slicing. The project omits manufacturer start and end G-code.".into());
        }
        if process.settings.prime_tower || process.settings.support {
            warnings.push("Check actual support and purge footprints after slicing. Reserve clearance on this plate before handoff.".into());
        }
        let settings = Some(studio::ExportSettings {
            hardware,
            filaments,
            process: process.settings,
            groups: vec![],
        });
        Ok(Handoff {
            materials,
            settings,
            warnings,
        })
    }

    pub fn studio_plate(
        &self,
        project_id: &str,
        revision: &str,
        resolved: &mut Handoff,
    ) -> Result<studio::Plate> {
        let indices: BTreeMap<_, _> = resolved
            .materials
            .iter()
            .enumerate()
            .map(|(i, f)| (&f.revision, i))
            .collect();
        let mut parts = vec![];
        let mut push = |id: String,
                        name: String,
                        mesh: layerwork_domain::Mesh,
                        material: &String|
         -> Result<()> {
            parts.push(studio::Part {
                id,
                name,
                vertices: mesh.vertices,
                triangles: mesh.triangles,
                material: *indices.get(material).context("Missing extruder index")?,
            });
            Ok(())
        };
        for p in &self.scene.parts {
            if let Some(plan) = self.colors.get(&p.id) {
                let meshes = plan.meshes(p, &self.profiles)?;
                let mut group = Vec::with_capacity(meshes.len());
                for (i, (mesh, material)) in meshes.into_iter().zip(&plan.profiles).enumerate() {
                    let number = i + 1;
                    let id = if i == 0 {
                        p.id.clone()
                    } else {
                        format!("{}-band-{number}", p.id)
                    };
                    let name = format!(
                        "{} · {:?} band {number} · {}",
                        p.name, plan.axis, self.profiles[material].name
                    );
                    push(id.clone(), name, mesh, material)?;
                    group.push(id);
                }
                resolved
                    .settings
                    .as_mut()
                    .context("Missing band settings")?
                    .groups
                    .push(group);
            } else if let Some(link) = self.links.get(&p.id) {
                let (body, inlay) = link.meshes(p)?;
                let ring_id = format!("{}-inlay", p.id);
                push(
                    p.id.clone(),
                    format!("{} · body", p.name),
                    body,
                    &p.material,
                )?;
                push(
                    ring_id.clone(),
                    match link.number {
                        Some(n) => format!("{} · number {n} inlay", p.name),
                        None => format!("{} · inlay", p.name),
                    },
                    inlay,
                    &link.profile.members[1],
                )?;
                resolved
                    .settings
                    .as_mut()
                    .context("Missing linked export settings")?
                    .groups
                    .push(vec![p.id.clone(), ring_id]);
            } else {
                push(
                    p.id.clone(),
                    p.name.clone(),
                    p.placed_mesh().map_err(anyhow::Error::msg)?,
                    &p.material,
                )?;
            }
        }
        Ok(studio::Plate {
            project_id: project_id.into(),
            revision: revision.into(),
            printer: printer_name(&self.scene.printer).into(),
            materials: std::mem::take(&mut resolved.materials),
            parts,
            outer_wall_mm_s: self.wall_speed,
        })
    }
}

fn validate_slots(used: &BTreeSet<String>, slots: &Slots) -> Result<()> {
    ensure!(!used.is_empty(), "The plate is empty");
    ensure!(
        used.len() <= studio::MAX_PROJECT_FILAMENTS,
        "Choose at most {} filament revisions",
        studio::MAX_PROJECT_FILAMENTS
    );
    ensure!(
        used.len() == slots.len() && used.iter().all(|id| slots.contains_key(id)),
        "Confirm a spool or slot for each material"
    );
    let mut assigned = BTreeSet::new();
    for &n in slots.values().flatten() {
        ensure!(
            (1..=4).contains(&n) && assigned.insert(n),
            "Choose a different tray for each revision"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        materials::{example_filaments, Link, Process},
        workbench::Bench,
    };
    use layerwork_domain::Printer;

    #[test]
    fn maximum_printing_speed_applies_to_each_process_stage() -> Result<()> {
        use layerwork_domain::{Range, Scene};
        let mut design = Design::new(Scene::pins());
        let id = design.scene.parts[0].material.clone();
        let slots = BTreeMap::from([(id.clone(), None)]);
        let f = design.profiles.get_mut(&id).unwrap();
        let mut settings = f.properties();
        settings.claims.speed = Some(Range { min: 30., max: 80. });
        settings.wall_limit_mm_s = Some(40.);
        f.settings = Some(settings);

        // A first layer below the legacy minimum and inner walls faster
        // than the outer-wall limit are both intentional.
        let handoff = design.resolve_materials(&slots)?;
        let settings = handoff.settings.unwrap().process;
        assert_eq!(settings.first_layer_mm_s, 20.);
        assert_eq!(settings.inner_wall_mm_s, 80.);
        for stage in ["Outer wall", "Inner wall", "First layer"] {
            let mut process = Process::default();
            match stage {
                "Outer wall" => process.outer_mm_s = 81.,
                "Inner wall" => process.settings.inner_wall_mm_s = 81.,
                _ => process.settings.first_layer_mm_s = 81.,
            }
            let mut draft = design.clone();
            let failure = draft.use_process(process.clone()).unwrap_err();
            assert!(failure.to_string().contains(stage));
            assert_eq!(draft.wall_speed, 40.);
            assert!(draft.process.is_none());

            // A previously saved process still has to pass handoff.
            draft.wall_speed = process.outer_mm_s;
            draft.process = Some(process);
            let failure = draft
                .resolve_materials(&slots)
                .err()
                .context("Overspeed handoff")?;
            assert!(failure.to_string().contains(stage));
            assert!(failure.to_string().contains("80 mm/s"));
        }
        design.wall_speed = 25.;
        assert!(design.resolve_materials(&slots).is_err());
        design.wall_speed = 41.;
        assert!(design.resolve_materials(&slots).is_err());
        Ok(())
    }

    #[test]
    fn low_speed_stock_checks_unpinned_processes_and_preserves_old_link_evidence() -> Result<()> {
        use crate::materials::Inlay;
        use layerwork_domain::{Range, Scene};
        let mut design = Design::new(Scene::pins());
        let id = design.scene.parts[0].material.clone();
        let f = design.profiles.get_mut(&id).unwrap();
        let mut settings = f.properties();
        settings.claims.speed = Some(Range { min: 0., max: 45. });
        f.settings = Some(settings);
        let mut slots = BTreeMap::from([(id.clone(), None)]);
        assert!(design.resolve_materials(&slots).is_err());
        let mut slow = Process::default();
        slow.settings.inner_wall_mm_s = 45.;
        design.use_process(slow)?;
        assert_eq!(
            design
                .resolve_materials(&slots)?
                .settings
                .unwrap()
                .process
                .inner_wall_mm_s,
            45.
        );

        let mut second = example_filaments()[1].clone();
        second.id = "second".into();
        design.profiles.insert(second.id.clone(), second.clone());
        let old = Link {
            id: "original-link".into(),
            members: [id.clone(), second.id.clone()],
            rationale: "Saved before inner-wall speed validation".into(),
            confirmed: true,
            ..Default::default()
        };
        design.process = Some(old.process.clone());
        design.links.insert(
            "pin-1".into(),
            Inlay {
                profile: old.clone(),
                number: None,
            },
        );
        design.schema = 6;
        let reopened = Design::read_supported(&design.bytes()?)?;
        assert_eq!(reopened.link("pin-1"), Some(&old));
        assert!(old.validate(&reopened.profiles).is_err());
        slots.insert(id, Some(1));
        slots.insert(second.id, Some(2));
        let failure = reopened
            .resolve_materials(&slots)
            .err()
            .context("Overspeed link")?;
        assert!(failure.to_string().contains("Inner wall"));
        Ok(())
    }

    #[test]
    fn numbering_is_local_to_each_pin_and_survives_profile_changes() -> Result<()> {
        let t = tempfile::tempdir()?;
        let mut b = Bench::create(&t.path().join("pins"), true, t.path())?;
        let [a, c] = example_filaments();
        let link = b.save_link(Link {
            members: [b.save_profile(a)?, b.save_profile(c)?],
            rationale: "Trial".into(),
            confirmed: true,
            ..Link::default()
        })?;
        b.accept(b.link_preview(&link.id, 0, false, false)?)?;
        let mut old = b.design.clone();
        old.schema = 5;
        assert_eq!(Design::read_supported(&old.bytes()?)?.links, b.design.links);
        old.links.get_mut("pin-3").unwrap().number = Some(3);
        assert!(Design::read_supported(&old.bytes()?).is_err());
        let mut d = b.design.clone();
        d.scene.parts[0].placement.rotation_deg = 70.;
        d.links.get_mut("pin-3").unwrap().number = Some(8);
        assert!(d.validate().is_err());
        d.links.get_mut("pin-3").unwrap().number = Some(3);
        b.draft(d)?;
        b.pins()?;
        let other = b.save_link(Link {
            rationale: "Second test".into(),
            ..link.clone()
        })?;
        b.accept(b.link_preview(&other.id, 0, false, true)?)?;
        let rev = b.commit("Number the fit test")?;
        let saved = Design::read_supported(&b.project.scene(&rev)?)?;
        for (i, part) in saved.scene.parts.iter().enumerate() {
            assert_eq!(saved.number(part), Some(i as u8 + 1));
            assert_eq!(part.placement.rotation_deg, 70.);
            assert_eq!(saved.link(&part.id), Some(&other));
        }
        let review = b.link_preview(&link.id, 2, true, false)?;
        assert_eq!(review.next.plate(), 2);
        let copy = &review.next.scene.parts[0];
        assert_eq!(review.next.number(copy), Some(3));
        assert_eq!(review.next.link(&copy.id), Some(&link));
        assert_eq!(review.next.links["pin-3"], saved.links["pin-3"]);
        Ok(())
    }

    #[test]
    fn joint_test_reopens_with_the_original_pair_and_process() -> Result<()> {
        let t = tempfile::tempdir()?;
        let path = t.path().join("pins");
        let mut b = Bench::create(&path, true, t.path())?;
        let [a, c] = example_filaments();
        let body = b.save_profile(a.clone())?;
        let inlay = b.save_profile(c)?;
        let process = b.save_process(Process::default())?;
        let link = b.save_link(Link {
            members: [body.clone(), inlay.clone()],
            process,
            rationale: "Joint test".into(),
            confirmed: true,
            ..Link::default()
        })?;
        b.accept(b.link_preview(&link.id, 0, true, false)?)?;
        assert_eq!(b.design.plate(), 2);
        assert_eq!(b.design.scene.parts.len(), 1);
        assert_eq!(b.design.links.len(), 1);
        // Schema 5 stored the shared profile directly as the pin assignment.
        let assignment = b.design.links.values().next().unwrap();
        let original = serde_json::to_vec(&link)?;
        assert_eq!(serde_json::to_vec(assignment)?, original);
        assert_eq!(
            &serde_json::from_slice::<crate::materials::Inlay>(&original)?,
            assignment
        );
        let pin = &b.design.scene.parts[0];
        assert_eq!(
            assignment.meshes(pin)?,
            pin.inlaid_pin().map_err(anyhow::Error::msg)?
        );
        let plan = BTreeMap::from([(body.clone(), Some(1)), (inlay.clone(), Some(3))]);
        let rev = b.commit("Add joint test")?;
        let output = b.export(&rev, 2, None, &plan, t.path())?;
        let receipt: serde_json::Value =
            serde_json::from_slice(&b.lib.exports(b.project.id())?[0].manifest)?;
        assert_eq!(receipt["studio"]["materials"][0]["slot"], 1);
        assert_eq!(receipt["studio"]["materials"][1]["slot"], 3);
        assert_eq!(
            receipt["studio"]["settings"]["groups"][0]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert!(b
            .export(&rev, 2, Some(Printer::A1Mini), &plan, t.path())
            .is_err());
        assert!(b
            .design
            .resolve_materials(&BTreeMap::from([(body.clone(), Some(1)), (inlay, Some(1))]))
            .is_err());
        let child = b.save_revision(
            crate::workbench::Filament { nozzle_c: 209, ..a },
            Some(&body),
            &[],
        )?;
        b.lib.set_profile_archived(&body, true)?;
        drop(b);
        let b = Bench::open(&path, t.path())?;
        assert_eq!(b.design.profiles[&body].nozzle_c, 205);
        assert!(!b.design.profiles.contains_key(&child));
        assert_eq!(b.reproduce(&output.id, t.path())?.digest, output.digest);
        Ok(())
    }
}
