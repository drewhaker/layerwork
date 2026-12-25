//! Portable one-project backups. Data files have content-derived names. A restore
//! reconstructs local paths and creates a new working tree and SQLite database.
use crate::{
    digest,
    evidence::read_photo,
    git, line,
    material_evidence::{insert_observation, insert_photo},
    materials::insert_members,
    write_atomic, FilamentStock, Library, LinkedRecord, MaterialObservation, PrinterRecord,
    ProfileRecord, Project, SlotConfirmation,
};
use anyhow::{ensure, Context, Result};
use rusqlite::{params, OptionalExtension};
use rustix::fs::{renameat_with, RenameFlags, CWD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
struct Draft {
    branch_key: String,
    scene: Option<String>,
    assets: Vec<String>,
}
#[derive(Serialize, Deserialize)]
struct Export {
    id: String,
    revision: String,
    artifact: String,
    manifest: Vec<u8>,
    state: String,
    date: String,
    events: Vec<(String, String, String)>,
}
#[derive(Serialize, Deserialize)]
struct Materials {
    profiles: Vec<ProfileRecord>,
    inventory: Option<Vec<FilamentStock>>, // required since backup format 3
    processes: Vec<(String, Vec<u8>, String)>,
    links: Vec<LinkedRecord>,
    #[serde(default)]
    tests: Vec<MaterialObservation>,
    #[serde(default)]
    media: Vec<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PrinterRegistry {
    revisions: Vec<PrinterRecord>,
    confirmations: Vec<SlotConfirmation>,
}
#[derive(Serialize, Deserialize)]
struct Manifest {
    version: u32,
    project: String,
    #[serde(default)]
    archived: bool,
    branch: String,
    bundle: String,
    drafts: Vec<Draft>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    profiles: Vec<(String, Vec<u8>, String)>, // backup format 1
    materials: Option<Materials>,
    slots: Vec<(String, Vec<u8>, String)>, // legacy plans with no hardware revision
    printers: Option<PrinterRegistry>,     // required since backup format 4
    exports: Vec<Export>,
}

fn checked_key(key: &str) -> Result<&str> {
    ensure!(
        key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid content identifier"
    );
    Ok(key)
}
fn checked_file(path: &Path) -> Result<File> {
    ensure!(
        path.symlink_metadata()?.is_file(),
        "Expected a regular backup file"
    );
    Ok(File::open(path)?)
}
pub(super) fn file_hash(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    io::copy(&mut checked_file(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}
fn blob(store: &Path, key: &str) -> Result<PathBuf> {
    let file = store.join(checked_key(key)?);
    ensure!(file_hash(&file)? == key, "Backup data failed its checksum");
    Ok(file)
}
fn store_file(store: &Path, file: &Path) -> Result<String> {
    let key = file_hash(file)?;
    let dest = store.join(&key);
    if !dest.exists() {
        fs::copy(file, &dest)?;
    }
    blob(store, &key)?;
    Ok(key)
}

fn backup_branch_keys(project: &Project) -> Result<BTreeSet<String>> {
    let keys: BTreeSet<_> = project
        .branches()?
        .into_iter()
        .map(|branch| digest(branch.as_bytes()))
        .collect();
    for dir in ["drafts", "imports"] {
        let path = project.root().join(".git/layerwork").join(dir);
        if !path.try_exists()? {
            continue;
        }
        for entry in fs::read_dir(path)? {
            let key = entry?.file_name();
            let key = key.to_string_lossy();
            // Ignore temporary files from an interrupted atomic write.
            if checked_key(&key).is_ok() && !keys.contains(key.as_ref()) {
                project.check_unowned_work(&key).context("Backup stopped")?;
            }
        }
    }
    Ok(keys)
}

pub(crate) fn build_new(
    destination: &Path,
    build: impl FnOnce(&Path, &Path) -> Result<()>,
) -> Result<()> {
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .canonicalize()?;
    let target = parent.join(
        destination
            .file_name()
            .context("Choose a new folder name")?,
    );
    ensure!(!target.try_exists()?, "Choose a new destination directory");
    let tmp = tempfile::tempdir_in(&parent)?;
    build(tmp.path(), &target)?;
    renameat_with(CWD, tmp.path(), CWD, &target, RenameFlags::NOREPLACE)?;
    File::open(parent)?.sync_all()?;
    Ok(())
}
impl Library {
    pub fn backup(&self, project: &Project, destination: &Path) -> Result<()> {
        self.backup_with_materials(project, destination, self)
    }

    /// Back up this project's history and the live filament library together.
    /// Recovered copies have their own export receipts, even when their project
    /// ID also exists in the shared library. Neither database is modified.
    pub fn backup_with_materials(
        &self,
        project: &Project,
        destination: &Path,
        shared: &Library,
    ) -> Result<()> {
        let pending: bool = self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM pending_operation WHERE project_id=?)",
            [project.id()],
            |row| row.get(0),
        )?;
        ensure!(
            !pending,
            "Reopen the project to reconcile interrupted exports before backup."
        );
        build_new(destination, |stage, _| {
            let store = stage.join("objects");
            fs::create_dir(&store)?;
            let bundle = stage.join("project.bundle");
            git(
                project.root(),
                &[
                    "bundle",
                    "create",
                    bundle.to_str().context("Backup path must be UTF-8")?,
                    // The short --branches/--tags forms can silently omit
                    // both refs when an older project used the same name.
                    "--glob=refs/heads/*",
                    "--glob=refs/tags/*",
                    "--glob=refs/layerwork/*",
                ],
            )?;
            let mut drafts = vec![];
            for branch_key in backup_branch_keys(project)? {
                let local = project.root().join(".git/layerwork");
                let draft = local.join("drafts").join(&branch_key);
                let scene = if draft.try_exists()? {
                    Some(store_file(&store, &draft)?)
                } else {
                    None
                };
                let queue = local.join("imports").join(&branch_key);
                let mut assets = vec![];
                if queue.try_exists()? {
                    for item in fs::read_dir(&queue)? {
                        let key = item?
                            .file_name()
                            .into_string()
                            .map_err(|_| anyhow::anyhow!("Invalid asset name"))?;
                        let file = project.queued_asset(&queue, checked_key(&key)?)?;
                        ensure!(store_file(&store, &file)? == key, "Source asset changed");
                        assets.push(key);
                    }
                }
                if scene.is_some() || !assets.is_empty() {
                    drafts.push(Draft {
                        branch_key,
                        scene,
                        assets,
                    });
                }
            }
            let snapshot = shared.connection.unchecked_transaction()?;
            let triples = |sql: &str| -> Result<Vec<(String, Vec<u8>, String)>> {
                let mut stmt = snapshot.prepare(sql)?;
                let rows = stmt
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                    .collect::<rusqlite::Result<_>>()?;
                Ok(rows)
            };
            let mut photos =
                snapshot.prepare("SELECT sha256 FROM material_media ORDER BY sha256")?;
            let media = photos
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()?;
            drop(photos);
            for hash in &media {
                let bytes = shared.material_photo(hash)?;
                write_atomic(&store.join(hash), &bytes)?;
            }
            let materials = Materials {
                profiles: shared.profile_records()?,
                inventory: Some(shared.inventory()?),
                processes: triples(
                    "SELECT revision_id,body,created_at FROM process_revision ORDER BY rowid",
                )?,
                links: shared.links()?,
                tests: shared.material_tests()?,
                media,
            };
            let mut slots = vec![];
            let mut confirmations = vec![];
            for row in
                triples("SELECT printer_id,plan,confirmed_at FROM slot_plan ORDER BY printer_id")?
            {
                if let Some(confirmation) = shared.slot_confirmation(&row.0)? {
                    confirmations.push(confirmation);
                } else {
                    slots.push(row);
                }
            }
            let printers = PrinterRegistry {
                revisions: shared.printer_revisions()?,
                confirmations,
            };
            // Keep the original single-transaction snapshot in the usual case.
            // A recovered project reads receipts and archive state locally.
            let tx = if std::ptr::eq(self, shared) {
                snapshot
            } else {
                snapshot.commit()?;
                self.connection.unchecked_transaction()?
            };
            let mut exports = vec![];
            for record in self.exports(project.id())? {
                let artifact = store_file(&store, &record.path)?;
                ensure!(artifact == record.digest, "An exported file has changed");
                let date = tx.query_row(
                    "SELECT created_at FROM export WHERE export_id=?",
                    [&record.id],
                    |r| r.get(0),
                )?;
                let mut stmt=tx.prepare("SELECT state,detail,occurred_at FROM export_event WHERE export_id=? ORDER BY event_id")?;
                let events = stmt
                    .query_map([&record.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                    .collect::<rusqlite::Result<_>>()?;
                exports.push(Export {
                    id: record.id,
                    revision: record.revision,
                    artifact,
                    manifest: record.manifest,
                    state: record.state,
                    date,
                    events,
                });
            }
            let archived = tx
                .query_row(
                    "SELECT archived FROM project_index WHERE project_id=?",
                    [project.id()],
                    |row| row.get(0),
                )
                .optional()?
                .unwrap_or(false);
            tx.commit()?;
            let manifest = Manifest {
                version: 4,
                project: project.id().into(),
                archived,
                branch: project.branch()?,
                bundle: file_hash(&bundle)?,
                drafts,
                profiles: Vec::new(),
                materials: Some(materials),
                slots,
                printers: Some(printers),
                exports,
            };
            let bytes = serde_json::to_vec(&manifest)?;
            ensure!(
                bytes.len() <= 64 * 1024 * 1024,
                "Backup manifest exceeds 64 MiB"
            );
            write_atomic(&stage.join("backup.json"), &bytes)?;
            Ok(())
        })
    }
}
pub fn restore(source: &Path, destination: &Path) -> Result<()> {
    build_new(destination, |stage, target| {
        let source = source.canonicalize()?;
        let manifest = checked_file(&source.join("backup.json"))?;
        ensure!(
            manifest.metadata()?.len() <= 64 * 1024 * 1024,
            "Backup manifest exceeds 64 MiB"
        );
        let m: Manifest = serde_json::from_reader(manifest)?;
        ensure!(matches!(m.version, 1..=4), "Unknown backup version");
        ensure!(
            m.materials.is_some() == (m.version >= 2) && (m.version == 1 || m.profiles.is_empty()),
            "Missing or incompatible material data"
        );
        ensure!(
            m.materials.as_ref().is_some_and(|m| m.inventory.is_some()) == (m.version >= 3),
            "Missing or incompatible inventory data"
        );
        ensure!(
            m.printers.is_some() == (m.version == 4),
            "Missing or incompatible printer registry"
        );
        let store = source.join("objects");
        ensure!(
            store.symlink_metadata()?.is_dir(),
            "Invalid backup object directory"
        );
        let bundle = source.join("project.bundle");
        ensure!(
            file_hash(&bundle)? == m.bundle,
            "Git bundle checksum mismatch"
        );
        let root = stage.join("project");
        fs::create_dir(&root)?;
        git(&root, &["init", "-b", "_restore"])?;
        let bundle = bundle.to_str().context("Backup path must be UTF-8")?;
        git(&root, &["bundle", "verify", bundle])?;
        git(
            &root,
            &[
                "fetch",
                "--update-head-ok",
                "--",
                bundle,
                "refs/heads/*:refs/heads/*",
                "refs/tags/*:refs/tags/*",
                "refs/layerwork/*:refs/layerwork/*",
            ],
        )?;
        git(&root, &["fsck", "--strict"])?;
        ensure!(!m.branch.starts_with('-'), "Invalid active branch");
        git(
            &root,
            &["check-ref-format", &format!("refs/heads/{}", m.branch)],
        )?;
        let branch_ref = format!("refs/heads/{}", m.branch);
        git(&root, &["show-ref", "--verify", &branch_ref])?;
        let tree = line(&root, &["ls-tree", "-r", &branch_ref])?;
        for row in tree.lines() {
            ensure!(
                row.starts_with("100644 blob "),
                "Unsupported entry in project tree"
            );
        }
        git(&root, &["symbolic-ref", "HEAD", &branch_ref])?;
        git(&root, &["reset", "--hard", "HEAD"])?;
        for draft in m.drafts {
            let local = root.join(".git/layerwork");
            let branch = checked_key(&draft.branch_key)?;
            if let Some(key) = draft.scene {
                write_atomic(
                    &local.join("drafts").join(branch),
                    &fs::read(blob(&store, &key)?)?,
                )?;
            }
            for key in draft.assets {
                let asset = blob(&store, &key)?;
                write_atomic(
                    &local.join("imports").join(branch).join(&key),
                    &fs::read(asset)?,
                )?;
            }
        }
        let p = Project::open(&root)?;
        ensure!(p.id() == m.project, "Project identity mismatch");
        let relative = Path::new("data-home/layerwork");
        let data = stage.join(relative);
        let library = Library::open_with_printers(
            &data.join("library.sqlite3"),
            m.printers.as_ref().map(|p| p.revisions.as_slice()),
        )?;
        let tx = library.connection.unchecked_transaction()?;
        let materials = m.materials.unwrap_or_else(|| Materials {
            inventory: None,
            profiles: m
                .profiles
                .into_iter()
                .map(|(id, profile, created_at)| ProfileRecord {
                    filament_id: id.clone(),
                    id,
                    profile,
                    created_at,
                    archived: false,
                    parent: None,
                })
                .collect(),
            processes: Vec::new(),
            links: Vec::new(),
            tests: Vec::new(),
            media: Vec::new(),
        });
        // Profile and link lists are newest-first. Replay parents before children.
        for p in materials.profiles.into_iter().rev() {
            tx.execute(
                "INSERT INTO filament(filament_id) VALUES(?) ON CONFLICT DO NOTHING",
                [&p.filament_id],
            )?;
            tx.execute("INSERT INTO profile_revision(revision_id,filament_id,parent_id,profile,archived,created_at)
                VALUES(?,?,?,?,?,?)",params![p.id,p.filament_id,p.parent,p.profile,p.archived,p.created_at])?;
        }
        // Earlier backups use the same initial defaults as an upgraded library.
        // Format 3 must account for every restored filament exactly once.
        if let Some(inventory) = materials.inventory {
            let count: usize = tx.query_row("SELECT COUNT(*) FROM filament", [], |r| r.get(0))?;
            ensure!(inventory.len() == count, "Incomplete filament inventory");
            let mut restored = BTreeSet::new();
            for stock in &inventory {
                ensure!(
                    restored.insert(&stock.filament_id),
                    "Duplicate filament inventory"
                );
                library.save_stock(stock)?;
            }
        }
        for (id, bytes, date) in materials.processes {
            tx.execute(
                "INSERT INTO process_revision(revision_id,body,created_at) VALUES(?,?,?)",
                params![id, bytes, date],
            )?;
        }
        for link in materials.links.into_iter().rev() {
            tx.execute(
                "INSERT INTO linked_revision(revision_id,process_id,body,created_at)
                VALUES(?,?,?,?)",
                params![link.id, link.process_id, link.body, link.created_at],
            )?;
            insert_members(&tx, &link.id, &link.members)?;
        }
        for hash in materials.media {
            let path = blob(&store, &hash)?;
            ensure!(
                insert_photo(&tx, &read_photo(&path)?)? == hash,
                "Invalid material media"
            );
        }
        for observation in materials.tests.into_iter().rev() {
            insert_observation(
                &tx,
                &observation.id,
                &observation.test,
                observation.photo_sha256.as_deref(),
                Some(&observation.recorded_at),
            )?;
        }
        for (printer, plan, time) in m.slots {
            tx.execute(
                "INSERT INTO slot_plan(printer_id,plan,confirmed_at) VALUES(?,?,?)",
                params![printer, plan, time],
            )?;
        }
        if let Some(printers) = m.printers {
            for confirmation in printers.confirmations {
                confirmation
                    .insert(&tx)
                    .context("Invalid printer, color or slot assignment in backup")?;
            }
        }
        fs::create_dir(data.join("exports"))?;
        for e in m.exports.into_iter().rev() {
            p.resolve(&e.revision)?;
            let artifact = blob(&store, &e.artifact)?;
            let filename = format!("{}.3mf", digest(e.id.as_bytes()));
            fs::copy(artifact, data.join("exports").join(&filename))?;
            let path = target.join(relative).join("exports").join(filename);
            tx.execute("INSERT INTO export(export_id,project_id,revision,path,digest,manifest,state,created_at) VALUES(?,?,?,?,?,?,?,?)",params![e.id,m.project,e.revision,path.as_os_str().as_bytes(),e.artifact,e.manifest,e.state,e.date])?;
            for (state, detail, date) in e.events {
                tx.execute(
                    "INSERT INTO export_event(export_id,state,detail,occurred_at) VALUES(?,?,?,?)",
                    params![e.id, state, detail, date],
                )?;
            }
        }
        tx.execute(
            "INSERT INTO project_index(project_id,root,last_known_head,display_name,archived) VALUES(?,?,?,?,?)",
            params![
                p.id(),
                target.join("project").as_os_str().as_bytes(),
                p.head()?,
                p.name(),
                m.archived,
            ],
        )?;
        tx.commit()?;
        Ok(())
    })
}
