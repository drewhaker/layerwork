//! Explicit recovery of missing physical spools. Project restores and normal
//! opens must never replace today's inventory or change a confirmed tray.
use crate::{
    canonical,
    evidence::validate_photo,
    material_evidence::{insert_observation, insert_photo},
    materials::insert_members,
    Library, ProfileRecord,
};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, Connection, Transaction, TransactionBehavior};
use std::collections::{BTreeMap, BTreeSet};

/// A transferred checkpoint can already have brought a revision into the
/// live library under a new physical identity. Never duplicate that spool
/// or attach its ancestry to a different physical identity.
fn missing_profiles(live: &Library, source: &Library) -> Result<Vec<ProfileRecord>> {
    let mut existing: BTreeSet<_> = live
        .inventory()?
        .into_iter()
        .map(|s| s.filament_id)
        .collect();
    let known: BTreeMap<_, _> = live.profiles()?.into_iter().collect();
    let mut profiles = source.profile_records()?;
    for row in &profiles {
        if let Some(bytes) = known.get(&row.id) {
            ensure!(
                bytes == &row.profile || canonical(bytes)? == canonical(&row.profile)?,
                "A local filament revision has different settings. No spools were imported."
            );
            existing.insert(row.filament_id.clone());
        }
    }
    profiles.retain(|p| !existing.contains(&p.filament_id));
    Ok(profiles)
}

fn copy_processes(live: &Library, source: &Connection, mut needed: BTreeSet<&str>) -> Result<()> {
    if needed.is_empty() {
        return Ok(());
    }
    let mut stmt = source
        .prepare("SELECT revision_id,body,created_at FROM process_revision ORDER BY rowid")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let id: String = row.get(0)?;
        if !needed.remove(id.as_str()) {
            continue;
        }
        ensure!(!id.trim().is_empty(), "Missing process identifier");
        let body = canonical(&row.get::<_, Vec<u8>>(1)?)?;
        let added = live.connection.execute(
            "INSERT INTO process_revision(revision_id,body,created_at)
             VALUES(?,?,?) ON CONFLICT(revision_id) DO NOTHING",
            params![id, body, row.get::<_, String>(2)?],
        )?;
        if added == 0 {
            ensure!(
                canonical(&live.process(&id)?)? == body,
                "A local process revision has different settings. No spools were imported."
            );
        }
    }
    ensure!(
        needed.is_empty(),
        "The recovered library is missing a process revision"
    );
    Ok(())
}

impl Library {
    /// Copy absent spool identities, their complete revision trees, and the
    /// links, observations and photos that depend on them. New spools start
    /// out of stock. The source library and existing rows remain untouched.
    ///
    /// `validate` receives a consistent view of the source and the incoming
    /// profile revision IDs. It must check application-specific payloads
    /// and return the label photo hashes referenced by these revisions.
    /// Returns the number of new spool identities. Any failure rolls back
    /// the entire import, including dependent media.
    pub fn import_missing_materials(
        &self,
        source: &Library,
        validate: impl FnOnce(&Library, &BTreeSet<String>) -> Result<BTreeSet<String>>,
    ) -> Result<usize> {
        if std::ptr::eq(self, source) {
            return Ok(0);
        }
        let snapshot = source.connection.unchecked_transaction()?;
        let tx = Transaction::new_unchecked(&self.connection, TransactionBehavior::Immediate)?;
        let profiles = missing_profiles(self, source)?;
        if profiles.is_empty() {
            return Ok(0);
        }
        let missing: BTreeSet<_> = profiles.iter().map(|row| row.id.clone()).collect();
        let mut photos = validate(source, &missing)?;
        let mut spools = BTreeSet::new();
        // Replay parents first, preserving archive flags, labels and dates.
        for row in profiles.into_iter().rev() {
            ensure!(
                !row.id.trim().is_empty(),
                "Missing profile revision identifier"
            );
            if spools.insert(row.filament_id.clone()) {
                let mut stock = source.stock(&row.filament_id)?;
                stock.available = false;
                tx.execute(
                    "INSERT INTO filament(filament_id,available) VALUES(?,0)",
                    [&row.filament_id],
                )?;
                self.save_stock(&stock)?;
            }
            tx.execute(
                "INSERT INTO profile_revision(
                    revision_id,filament_id,parent_id,profile,archived,created_at
                 ) VALUES(?,?,?,?,?,?)",
                params![
                    row.id,
                    row.filament_id,
                    row.parent,
                    canonical(&row.profile)?,
                    row.archived,
                    row.created_at,
                ],
            )
            .context("Cannot recover the full filament revision history")?;
        }

        let links: Vec<_> = source
            .links()?
            .into_iter()
            .filter(|link| link.members.iter().any(|id| missing.contains(id)))
            .collect();
        let link_ids: BTreeSet<_> = links.iter().map(|l| &l.id).collect();
        let tests: Vec<_> = source
            .material_tests()?
            .into_iter()
            .filter(|t| {
                t.test
                    .profile_id
                    .as_ref()
                    .is_some_and(|id| missing.contains(id))
                    || t.test
                        .link_id
                        .as_ref()
                        .is_some_and(|id| link_ids.contains(id))
            })
            .collect();
        let needed = links
            .iter()
            .map(|l| l.process_id.as_str())
            .chain(tests.iter().map(|t| t.test.process_id.as_str()))
            .collect();
        copy_processes(self, &snapshot, needed)?;
        for link in links.into_iter().rev() {
            ensure!(
                !link.id.trim().is_empty(),
                "Missing material link identifier"
            );
            tx.execute(
                "INSERT INTO linked_revision(revision_id,process_id,body,created_at)
                 VALUES(?,?,?,?)",
                params![
                    link.id,
                    link.process_id,
                    canonical(&link.body)?,
                    link.created_at
                ],
            )
            .context(
                "A recovered link conflicts with a local revision. No spools were imported.",
            )?;
            insert_members(&tx, &link.id, &link.members).context(
                "A linked revision is missing from the local library. No spools were imported.",
            )?;
        }
        photos.extend(tests.iter().filter_map(|t| t.photo_sha256.clone()));
        for hash in photos {
            let image = source.material_photo(&hash)?;
            validate_photo(&image)?;
            insert_photo(&tx, &image)?;
        }
        for observation in tests.into_iter().rev() {
            ensure!(!observation.id.trim().is_empty(), "Missing test identifier");
            insert_observation(
                &tx,
                &observation.id,
                &observation.test,
                observation.photo_sha256.as_deref(),
                Some(&observation.recorded_at),
            )?;
        }
        // Only the live library is ever committed, even if the application
        // validator inadvertently tried to change the recovery snapshot.
        snapshot.rollback()?;
        tx.commit()?;
        Ok(spools.len())
    }
}
