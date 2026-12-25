//! A fresh export updates this machine's local tray plan. A replay must
//! never change the inventory or the plan, even for a transferred project.
use super::{Bench, Filament, PrinterRevision};
use crate::materials::MaterialStore;
use anyhow::{Context, Result};
use layerwork_storage::SlotAssignment;
use std::collections::BTreeMap;

impl Bench {
    pub(super) fn remember_slots(
        &self,
        printer: &PrinterRevision,
        profiles: &BTreeMap<String, Filament>,
        slots: &BTreeMap<String, Option<u8>>,
    ) -> Result<()> {
        let materials = self.materials();
        let mut snapshots = Vec::with_capacity(slots.len());
        let mut plan = Vec::new();
        for (id, &slot) in slots {
            // Use the exported checkpoint, even if the active draft has since
            // changed color or the source project came from another machine.
            let pinned = profiles.get(id).context("Missing material revision")?;
            snapshots.push((id.as_str(), serde_json::to_vec(pinned)?));
            plan.push(SlotAssignment {
                slot,
                profile_revision_id: id.clone(),
                color: pinned.color.clone(),
            });
        }

        // The external spool replaces the AMS configuration. In AMS mode,
        // release moved materials and displace only the newly occupied trays.
        if slots.values().all(Option::is_some) {
            let previous = match materials.lib.slot_confirmation(&printer.printer_id)? {
                Some(saved) => saved.slots,
                None => materials.legacy_assignments(&printer.printer_id)?,
            };
            plan.extend(previous.into_iter().filter(|old| {
                old.slot.is_some()
                    && !slots.contains_key(&old.profile_revision_id)
                    && !slots.values().any(|s| *s == old.slot)
            }));
        }
        materials.lib.import_profile_snapshots(&snapshots)?;
        materials.lib.confirm_slots(&printer.revision_id, &plan)?;
        Ok(())
    }

    pub(crate) fn legacy_assignments(&self, printer: &str) -> Result<Vec<SlotAssignment>> {
        self.materials().legacy_assignments(printer)
    }
}

impl MaterialStore<'_> {
    // Earlier plans were unvalidated JSON and could refer to missing profiles.
    // Preserve a tray only when there is one unambiguous, known occupant.
    pub(crate) fn legacy_assignments(&self, printer: &str) -> Result<Vec<SlotAssignment>> {
        let mut saved = Vec::new();
        let Some(bytes) = self.lib.slot_plan(printer)? else {
            return Ok(saved);
        };
        let Ok(serde_json::Value::Object(plan)) = serde_json::from_slice(&bytes) else {
            return Ok(saved);
        };
        let profiles: BTreeMap<_, _> = self.lib.profiles()?.into_iter().collect();
        for n in 1..=4 {
            let mut candidates = plan.iter().filter(|(_, slot)| slot.as_u64() == Some(n));
            let (Some((id, _)), None) = (candidates.next(), candidates.next()) else {
                continue;
            };
            let Some(profile) = profiles
                .get(id)
                .and_then(|bytes| serde_json::from_slice::<Filament>(bytes).ok())
                .filter(|f| !id.trim().is_empty() && &f.id == id && f.check().is_ok())
            else {
                continue;
            };
            saved.push(SlotAssignment {
                slot: Some(n as u8),
                profile_revision_id: profile.id,
                color: profile.color,
            });
        }
        Ok(saved)
    }
}
