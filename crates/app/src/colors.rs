//! Manual stock and immutable material assignments are independent. Only
//! new choices consult the library. Old projects render from their snapshots.
use crate::workbench::{Bench, Design, Filament};
use anyhow::{ensure, Context, Result};
use layerwork_domain::{Axis, Mesh, Part};
use layerwork_storage::{FilamentStock, Library, ProfileRecord};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
mod tests;

/// The editable source remains one part. Store the recipe in the checkpoint
/// so duplicate, undo, transfer and replay all use the same cut planes.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ColorPlan {
    pub axis: Axis,
    pub offsets_mm: Vec<f64>,
    pub profiles: Vec<String>,
}

impl ColorPlan {
    pub fn meshes(&self, part: &Part, profiles: &BTreeMap<String, Filament>) -> Result<Vec<Mesh>> {
        ensure!(
            (2..=4).contains(&self.profiles.len())
                && self.profiles.len() == self.offsets_mm.len() + 1,
            "Choose one filament for each of two to four bands"
        );
        ensure!(
            self.profiles[0] == part.material,
            "The first band must match the part material"
        );
        ensure!(
            self.profiles.windows(2).all(|pair| pair[0] != pair[1]),
            "Choose different spools for neighboring bands"
        );
        for id in &self.profiles {
            let profile = profiles.get(id).context("Missing color revision")?;
            ensure!(profile.id == *id, "Mismatched band revision");
            profile.check()?;
        }
        part.color_bands(self.axis, &self.offsets_mm)
            .map_err(|reason| anyhow::anyhow!("{} · {reason}", part.name))
    }
}

pub(crate) struct Shelf {
    pub spools: BTreeMap<String, FilamentStock>,
    // Always show a representative in Inventory, even for spools whose
    // individual revisions were all archived.
    pub(crate) representatives: BTreeSet<String>,
    pub(crate) eligible: BTreeSet<String>,
}

impl Shelf {
    pub(crate) fn read(b: &Bench, revisions: &[ProfileRecord]) -> Result<Self> {
        Self::from_library(b.materials().lib, revisions)
    }

    pub(crate) fn from_library(lib: &Library, revisions: &[ProfileRecord]) -> Result<Self> {
        let spools: BTreeMap<_, _> = lib
            .inventory()?
            .into_iter()
            .map(|s| (s.filament_id.clone(), s))
            .collect();
        // profile_records() is ordered newest first. Prefer the newest active
        // revision over a more recent archived one.
        let mut heads = BTreeMap::<&str, &ProfileRecord>::new();
        for row in revisions {
            let head = heads.entry(&row.filament_id).or_insert(row);
            if head.archived && !row.archived {
                *head = row;
            }
        }
        let mut representatives = BTreeSet::new();
        let mut eligible = BTreeSet::new();
        for (id, row) in heads {
            let spool = spools
                .get(id)
                .context("Filament inventory is incomplete. Restore a library backup.")?;
            representatives.insert(row.id.clone());
            if !row.archived && spool.is_available() {
                eligible.insert(row.id.clone());
            }
        }
        Ok(Self {
            spools,
            representatives,
            eligible,
        })
    }
    pub(crate) fn status(&self, row: &ProfileRecord) -> &'static str {
        if row.archived {
            "Archived revision"
        } else if self.spools[&row.filament_id].archived {
            "Archived spool"
        } else if !self.representatives.contains(&row.id) {
            "Earlier revision"
        } else if !self.spools[&row.filament_id].is_available() {
            "Out of stock"
        } else {
            "In stock"
        }
    }
}

impl Design {
    /// Check the completed plate, including other parts in the same proposal.
    /// These trial positions never read or change the physical slot plan.
    pub fn check_color_process(&self) -> Result<()> {
        let used = self.used();
        ensure!(
            used.len() <= 4,
            "These changes would use more than four filaments on one plate"
        );
        let proposed = used
            .into_iter()
            .enumerate()
            .map(|(i, id)| (id, Some((i + 1) as u8)))
            .collect();
        self.resolve_materials(&proposed)?;
        Ok(())
    }
}

impl Bench {
    pub fn color_preview(&self, id: &str, plan: &ColorPlan) -> Result<crate::review::Review> {
        let mut next = self.design.clone();
        self.set_colors(&mut next, id, plan.axis, &plan.offsets_mm, &plan.profiles)?;
        let part = next
            .scene
            .parts
            .iter()
            .find(|p| p.id == id)
            .context("Select a part")?;
        let title = if plan.profiles.len() == 1 {
            format!("Recolor {}", part.name)
        } else {
            format!(
                "Split {} into {} color bands",
                part.name,
                plan.profiles.len()
            )
        };
        next.check_color_process()?;
        let mut review = crate::review::Review::new(self, title, next)?;
        review.require_stock(plan.profiles.iter().cloned());
        Ok(review)
    }

    /// Edit a candidate only. Geometry is verified with the whole project
    /// by Review::new before it can be shown or saved.
    pub fn set_colors(
        &self,
        d: &mut Design,
        id: &str,
        axis: Axis,
        offsets_mm: &[f64],
        profile_ids: &[String],
    ) -> Result<()> {
        ensure!(
            offsets_mm.len() <= 3 && profile_ids.len() == offsets_mm.len() + 1,
            "Choose one filament per region, up to four"
        );
        let part = d
            .scene
            .parts
            .iter_mut()
            .find(|part| part.id == id)
            .context("Select a part on this plate")?;
        let palette = self.available_colors()?;
        for key in profile_ids {
            let f = palette
                .iter()
                .find(|f| f.id == *key)
                .context("Choose an in-stock color compatible with the printer and process")?;
            f.compatible(d.scene.printer, d.wall_speed)?;
            ensure!(
                d.profiles.get(key).is_none_or(|old| old == f),
                "A different material uses this revision ID"
            );
            d.profiles.insert(key.clone(), f.clone());
        }
        part.material.clone_from(&profile_ids[0]);
        d.links.remove(id);
        if offsets_mm.is_empty() {
            d.colors.remove(id);
        } else {
            d.colors.insert(
                id.into(),
                ColorPlan {
                    axis,
                    offsets_mm: offsets_mm.to_vec(),
                    profiles: profile_ids.to_vec(),
                },
            );
        }
        Ok(())
    }

    /// One revision per physical spool, newest first. Preserve duplicate hex
    /// codes since they can have different process limits or materials.
    pub fn available_colors(&self) -> Result<Vec<Filament>> {
        let lib = self.materials().lib;
        let rows = lib.profile_records()?;
        let shelf = Shelf::from_library(lib, &rows)?;
        let mut colors = Vec::new();
        for row in rows {
            if !shelf.eligible.contains(&row.id) {
                continue;
            }
            let profile: Filament = serde_json::from_slice(&row.profile)?;
            ensure!(
                profile.id == row.id,
                "A library revision has the wrong identity"
            );
            if profile
                .compatible(self.design.scene.printer, self.design.wall_speed)
                .is_ok()
            {
                colors.push(profile);
            }
        }
        Ok(colors)
    }

    pub fn check_stock(
        &self,
        profiles: &BTreeMap<String, Filament>,
        required: &BTreeSet<String>,
    ) -> Result<()> {
        if required.is_empty() {
            return Ok(());
        }
        let lib = self.materials().lib;
        let rows = lib.profile_records()?;
        let shelf = Shelf::from_library(lib, &rows)?;
        for id in required {
            let pinned = profiles.get(id).context("Missing color profile")?;
            ensure!(
                shelf.eligible.contains(id),
                "Check {} in Filaments → Inventory. Choose its latest active revision on an available spool.",
                pinned.name
            );
            ensure!(
                pinned.id == *id
                    && *pinned == serde_json::from_slice::<Filament>(&lib.profile(id)?)?,
                "The saved color differs from the library. Check the revision before continuing."
            );
        }
        Ok(())
    }
}
