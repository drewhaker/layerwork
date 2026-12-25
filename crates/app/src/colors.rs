//! Manual stock and immutable material assignments are independent. Only
//! new choices consult the library. Old projects render from their snapshots.
use crate::workbench::{Bench, Filament};
use anyhow::{ensure, Context, Result};
use layerwork_storage::{FilamentStock, ProfileRecord};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) struct Shelf {
    pub spools: BTreeMap<String, FilamentStock>,
    // Always show a representative in Inventory, even for spools whose
    // individual revisions were all archived.
    pub(crate) representatives: BTreeSet<String>,
    pub(crate) eligible: BTreeSet<String>,
}

impl Shelf {
    pub(crate) fn read(b: &Bench, revisions: &[ProfileRecord]) -> Result<Self> {
        let spools: BTreeMap<_, _> = b
            .lib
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

impl Bench {
    /// One revision per physical spool, newest first. Preserve duplicate hex
    /// codes since they can have different process limits or materials.
    pub fn available_colors(&self) -> Result<Vec<Filament>> {
        let rows = self.lib.profile_records()?;
        let shelf = Shelf::read(self, &rows)?;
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
        let rows = self.lib.profile_records()?;
        let shelf = Shelf::read(self, &rows)?;
        for id in required {
            let pinned = profiles.get(id).context("Missing color profile")?;
            ensure!(
                shelf.eligible.contains(id),
                "Check {} in Filaments → Inventory. Choose its latest active revision on an available spool.",
                pinned.name
            );
            ensure!(
                pinned.id == *id
                    && *pinned == serde_json::from_slice::<Filament>(&self.lib.profile(id)?)?,
                "The saved color differs from the library. Check the revision before continuing."
            );
        }
        Ok(())
    }
}
