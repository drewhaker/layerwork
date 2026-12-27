//! The user can plan physical inputs separately from target file metadata.
//! Prusa project tools remain in project order. Only Bambu receives AMS slots.
use super::*;
use crate::document::printers::{Feed, Instance};

fn key(m: &Instance) -> String {
    format!("physical/{}/{:?}/{:?}", m.id, m.model, m.feed)
}

fn check(feed: Feed, slots: &Slots) -> Result<()> {
    let mut used = BTreeSet::new();
    if feed == Feed::Single {
        anyhow::ensure!(
            slots.len() == 1 && slots.values().all(Option::is_none),
            "Select one filament for a single spool printer."
        );
    } else {
        for input in slots.values() {
            let number = input.context("Choose an input for each project filament.")?;
            anyhow::ensure!(
                (1..=feed.inputs()).contains(&number),
                "This input is unavailable on the selected printer."
            );
            anyhow::ensure!(
                used.insert(number),
                "Two filaments use the same input. Check the assignment."
            );
        }
    }
    Ok(())
}

impl Recalled {
    pub(super) fn for_instance(b: &Bench, machine: &Instance) -> Result<Self> {
        if machine.feed == Feed::Single {
            return Ok(Self::default());
        }
        let slots = b
            .materials()
            .lib
            .slot_plan(&key(machine))?
            .and_then(|data| serde_json::from_slice::<Slots>(&data).ok())
            .filter(|plan| check(machine.feed, plan).is_ok())
            .unwrap_or_default();
        Ok(Self {
            slots,
            ..Default::default()
        })
    }
}

pub(super) fn remember(b: &Bench, machine: &Instance, slots: &Slots) -> Result<()> {
    if machine.feed == Feed::Single || slots.keys().any(|id| sample::slot(id).is_some()) {
        return Ok(());
    }
    check(machine.feed, slots)?;
    b.materials()
        .lib
        .save_slot_plan(&key(machine), &serde_json::to_vec(slots)?)?;
    Ok(())
}

impl Handoff {
    pub(super) fn instance(&self) -> Option<&Instance> {
        self.design.instances.get(&self.printer)
    }

    pub(super) fn physical_plan(&self) -> Slots {
        if self.slicer() == Slicer::BambuStudio {
            return self.slots.clone();
        }
        let plan = &self.plans[self.index()];
        self.slots
            .keys()
            .map(|id| (id.clone(), plan.get(id).copied().flatten()))
            .collect()
    }

    pub(super) fn check_plan(&self) -> Result<()> {
        if let Some(m) = self.instance() {
            check(m.feed, &self.physical_plan())?;
        }
        Ok(())
    }

    pub(super) fn input_count(&self) -> u8 {
        self.instance().map_or(4, |m| m.feed.inputs())
    }

    pub(super) fn input_name(&self, n: u8) -> String {
        match self.instance().map(|m| m.feed) {
            Some(Feed::Mmu3) => format!("M{n}"),
            Some(Feed::Tools2 | Feed::Tools5) => format!("T{n}"),
            _ => format!("A{n}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use layerwork_domain::Scene;
    #[test]
    fn physical_plans_stay_scoped_to_the_instance_and_feed() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let b = Bench::create(&tmp.path().join("Test"), false, tmp.path())?;
        let mut a = Instance::new(Printer::A1, Default::default());
        a.feed = Feed::AmsLite;
        let other = a.duplicate();
        let plan = Slots::from([("white".into(), Some(3)), ("blue".into(), Some(4))]);
        remember(&b, &a, &plan)?;
        assert_eq!(Recalled::for_instance(&b, &a)?.slots, plan);
        assert!(Recalled::for_instance(&b, &other)?.slots.is_empty());
        assert!(Recalled::read(&b, Printer::A1)?.slots.is_empty());
        a.feed = Feed::Single;
        assert!(Recalled::for_instance(&b, &a)?.slots.is_empty());
        assert!(check(a.feed, &plan).is_err());
        assert!(check(
            Feed::AmsLite,
            &Slots::from([("white".into(), Some(1)), ("blue".into(), Some(1))])
        )
        .is_err());
        assert!(check(Feed::Tools2, &Slots::from([("white".into(), None)])).is_err());
        Ok(())
    }

    #[test]
    fn mmu_fifth_input_is_advisory_and_never_an_ams_tray() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let b = Bench::create(&tmp.path().join("Test"), false, tmp.path())?;
        let mut design = Design::new(Scene::pins());
        let machine = Instance::new(Printer::PrusaMk4SMmu3, Default::default());
        design.select_instance(machine.clone())?;
        let mut h = Handoff::new(&b, b.project.head()?, design, &AtomicBool::new(false))?;
        assert_eq!(h.input_count(), 5);
        let id = h.ordered_revisions()[0].clone();
        assert!(h.check_plan().is_err());
        h.assign_slot(&id, Some(5));
        h.check_plan()?;
        let plan = h.physical_plan();
        assert_eq!(plan[&id], Some(5));
        assert_eq!(h.slots[&id], None);
        h.design
            .resolve_plates(&[1], Some(machine.model), &h.slots)?;
        remember(&b, &machine, &plan)?;
        assert_eq!(Recalled::for_instance(&b, &machine)?.slots, plan);
        h.set_printer(Printer::A1);
        assert_eq!(h.slots[&id], None);
        h.set_printer(machine.model);
        assert_eq!(h.physical_plan(), plan);
        Ok(())
    }
}
