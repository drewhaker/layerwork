//! Validate application payloads inside the storage layer's recovery snapshot.
use super::*;
use std::collections::BTreeSet;

impl MaterialStore<'_> {
    pub(crate) fn import_missing(&self, source: &Library) -> Result<usize> {
        self.lib.import_missing_materials(source, validate)
    }
}

fn validate(source: &Library, missing: &BTreeSet<String>) -> Result<BTreeSet<String>> {
    let mut labels = BTreeSet::new();
    let mut profiles = BTreeMap::new();
    for row in source.profile_records()? {
        let f: Filament = serde_json::from_slice(&row.profile)?;
        ensure!(
            f.id == row.id,
            "Recovered filament ID does not match its revision"
        );
        f.check()?;
        if missing.contains(&row.id) {
            labels.extend(f.properties().labels);
        }
        profiles.insert(row.id, f);
    }

    let mut processes = BTreeMap::new();
    for (id, body) in source.processes()? {
        let process: Process = serde_json::from_slice(&body)?;
        ensure!(
            process.id == id,
            "Recovered process ID does not match its revision"
        );
        process.validate()?;
        processes.insert(id, process);
    }

    let mut links = BTreeSet::new();
    for row in source.links()? {
        if !row.members.iter().any(|id| missing.contains(id)) {
            continue;
        }
        let link: Link = serde_json::from_slice(&row.body)?;
        ensure!(
            row.id == link.id
                && row.members == link.members
                && row.process_id == link.process.id
                && processes.get(&row.process_id) == Some(&link.process),
            "Recovered link does not match its filaments or process"
        );
        link.validate_snapshot(&profiles)?;
        links.insert(row.id);
    }
    for record in source.material_tests()? {
        let test = record.test;
        if test
            .profile_id
            .as_ref()
            .is_some_and(|id| missing.contains(id))
            || test.link_id.as_ref().is_some_and(|id| links.contains(id))
        {
            let details: Observation = serde_json::from_slice(&test.details)?;
            details.validate()?;
        }
    }
    Ok(labels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_preserves_existing_stock_and_only_recovers_valid_missing_spools() -> Result<()> {
        let home = tempfile::tempdir()?;
        let live = open_library(&home.path().join("live"))?;
        let old = open_library(&home.path().join("old"))?;
        let store = MaterialStore { lib: &live };
        let old_store = MaterialStore { lib: &old };
        let seed = Filament::legacy_placeholder();
        live.save_profile(&seed.id, &serde_json::to_vec(&seed)?)?;
        let mut existing = live.stock(&seed.id)?;
        existing.spool_label = "Label added after backup".into();
        live.save_stock(&existing)?;
        let [a, b] = example_filaments();
        let ids = [old_store.save_profile(a)?, old_store.save_profile(b)?];
        let link = old_store.save_link(
            Link {
                members: ids.clone(),
                confirmed: true,
                rationale: "Tested on PLA".into(),
                ..Default::default()
            },
            Default::default(),
        )?;
        assert_eq!(store.import_missing(&old)?, 2);
        assert_eq!(store.import_missing(&old)?, 0);
        assert_eq!(live.stock(&existing.filament_id)?, existing);
        assert_eq!(live.links()?[0].id, link.id);
        for row in live.profile_records()? {
            if ids.contains(&row.id) {
                assert!(!live.stock(&row.filament_id)?.is_available());
            }
        }
        let invalid = Filament {
            id: "other".into(),
            ..Default::default()
        };
        old.save_profile("bad-source-id", &serde_json::to_vec(&invalid)?)?;
        let valid = old_store.save_profile(Filament::default())?;
        assert!(store.import_missing(&old).is_err());
        assert!(live.profile(&valid).is_err());
        assert_eq!(live.inventory()?.len(), 3);
        Ok(())
    }
}
