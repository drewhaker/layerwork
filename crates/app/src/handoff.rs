//! Resolve exactly the same material and process rules in review and export.
use crate::workbench::{printer_name, Design};
use anyhow::{ensure, Context, Result};
use layerwork_studio as studio;
use std::collections::{BTreeMap, BTreeSet};
type Slots = BTreeMap<String, Option<u8>>;

pub struct Handoff {
    pub materials: Vec<studio::Material>,
    pub settings: Option<studio::ExportSettings>,
    pub warnings: Vec<String>,
}

impl Design {
    pub fn resolve_materials(&self, slots: &Slots) -> Result<Handoff> {
        let mut remaining = self.used();
        ensure!(!remaining.is_empty(), "The plate is empty");
        ensure!(remaining.len() <= 4, "Choose at most four materials");
        ensure!(
            remaining.len() == slots.len() && remaining.iter().all(|id| slots.contains_key(id)),
            "Confirm a spool or slot for each material"
        );
        let mut order = Vec::new();
        let mut overrides = BTreeMap::new();
        let mut warnings = vec![];

        let mut process = self.process.clone().unwrap_or_default();
        if self.process.is_some() {
            ensure!(self.wall_speed == process.outer_mm_s && self.clearance.brim_mm==process.settings.brim_mm,"The saved process and draft settings differ. Apply a matching process or save a new one.");
        } else {
            process.outer_mm_s = self.wall_speed;
            process.settings.brim_mm = self.clearance.brim_mm;
        }
        process.validate()?;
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
                if remaining.remove(id) {
                    order.push(id.clone());
                }
                let values = (link.first_bed, link.bed);
                ensure!(
                    overrides.insert(id, values).is_none_or(|old| old == values),
                    "Links disagree on the bed settings"
                );
            }
        }
        order.extend(remaining);
        let mut assigned = BTreeSet::new();
        let mut materials = vec![];
        let mut filaments = vec![];
        let mut bed = None;
        for id in order {
            let f = self
                .profiles
                .get(&id)
                .context("Missing material revision")?;
            ensure!(id == f.id, "Mismatched material revision");
            if f.settings.is_some() || self.process.is_some() {
                f.compatible(self.scene.printer, self.wall_speed)?;
            } else {
                f.check()?;
            }

            let slot = slots[&id];
            if let Some(n) = slot {
                ensure!(
                    (1..=4).contains(&n) && assigned.insert(n),
                    "Choose a different AMS Lite slot for each revision"
                );
            } else {
                ensure!(slots.len()==1,"Assign every material to an AMS Lite slot. External spool supports one material.");
            }
            let mut tuning = f.properties().tuning;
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
            ensure!(bed.replace(stages).is_none_or(|old|old==stages),"Profiles require different bed settings. Review both stages in a link or assign compatible revisions.");
            tuning.first_bed_c = stages.0;
            let material = studio::Material {
                revision: id,
                name: f.name.clone(),
                family: f.family.clone(),
                color: f.color.clone(),
                nozzle_c: f.nozzle_c,
                bed_c: stages.1,
                slot,
            };
            materials.push(material);
            filaments.push(tuning);
        }
        if process.settings.prime_tower || process.settings.support {
            warnings.push("Check actual support and purge footprints after slicing. Reserve clearance on this plate before handoff.".into());
        }
        let settings = Some(studio::ExportSettings {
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
            if let Some(link) = self.links.get(&p.id) {
                let (body, inlay) = p.inlaid_pin().map_err(anyhow::Error::msg)?;
                let ring_id = format!("{}-inlay", p.id);
                push(
                    p.id.clone(),
                    format!("{} · body", p.name),
                    body,
                    &p.material,
                )?;
                push(
                    ring_id.clone(),
                    format!("{} · inlay", p.name),
                    inlay,
                    &link.members[1],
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        materials::{example_filaments, Link, Process},
        workbench::Bench,
    };
    use layerwork_domain::Printer;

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
