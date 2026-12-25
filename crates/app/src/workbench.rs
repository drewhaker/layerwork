//! Local project workflows shared by the desktop and command-line entry points.
use anyhow::{bail, ensure, Context, Result};
use layerwork_domain::{import_stl, Mesh, Part, Placement, Printer, Scene, Shape};
use layerwork_storage::{Library, Project};
use layerwork_studio as studio;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub fn data_dir() -> Result<PathBuf> {
    let base = env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share")))
        .context("Set XDG_DATA_HOME or HOME to store the local library")?;
    Ok(base.join("layerwork"))
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Filament {
    pub id: String,
    pub name: String,
    pub family: String,
    pub color: String,
    pub nozzle_c: u16,
    pub bed_c: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<crate::materials::Properties>,
}
impl Default for Filament {
    fn default() -> Self {
        Self {
            id: "example-pla-v1".into(),
            name: "Example PLA · Lagoon".into(),
            family: "PLA".into(),
            color: "#388B85".into(),
            nozzle_c: 210,
            bed_c: 55,
            settings: None,
        }
    }
}
impl Filament {
    pub fn check(&self) -> Result<()> {
        ensure!(
            !self.name.trim().is_empty() && !self.family.trim().is_empty(),
            "Enter a profile name and material family"
        );
        ensure!(
            self.color.len() == 7
                && self.color.starts_with('#')
                && self.color.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit),
            "Enter a color as #RRGGBB"
        );
        ensure!(
            (1..=300).contains(&self.nozzle_c) && (1..=100).contains(&self.bed_c),
            "Check the nozzle (1–300 °C) and bed (1–100 °C) settings"
        );
        self.validate_settings()
    }
}

pub use crate::document::Design;
pub fn printer_name(p: &Printer) -> &'static str {
    match p {
        Printer::A1 => "A1",
        Printer::A1Mini => "A1 mini",
    }
}
pub fn mesh_part(mesh: Mesh, name: String, material: String) -> Part {
    Part {
        id: Uuid::new_v4().to_string(),
        name,
        shape: Shape::Mesh(mesh),
        placement: Placement::default(),
        material,
    }
}
pub struct Bench {
    pub recovery: Vec<String>,
    pub edits: crate::review::EditHistory,
    pub project: Project,
    pub lib: Library,
    pub design: Design,
    pub data: PathBuf,
}
impl Bench {
    pub fn create(path: &Path, demo: bool, data: &Path) -> Result<Self> {
        let mut scene = Scene::rack();
        scene.parts.clear();
        let mut design = Design::new(scene);
        let source = include_bytes!("../../../fixtures/spice-rack.stl");
        if demo {
            let mesh = import_stl(source, 1.0).map_err(anyhow::Error::msg)?;
            let mut part = mesh_part(mesh, "Pull-out rack".into(), Filament::default().id);
            part.id = "rack".into();
            design.scene.parts.push(part);
        }
        let name = if demo {
            "Spice rack"
        } else {
            path.file_name()
                .and_then(|v| v.to_str())
                .unwrap_or("Untitled")
        };
        let project = Project::create(path, name, &design.bytes()?)?;
        if demo {
            design
                .sources
                .insert("rack".into(), project.put_asset(source)?);
            let main = project.commit(&design.bytes()?, "Import spice rack · millimeters")?;
            project.fork("end-clips", &main)?;
            let mut clips = Design::new(Scene::clips());
            clips.sources = design.sources.clone();
            project.commit(&clips.bytes()?, "Arrange six clip samples")?;
            project.fork("wide-base", &main)?;
            project.fork("pivot-pin", &main)?;
            let mut baseline = Design::new(Scene::pins());
            let control = baseline
                .scene
                .parts
                .get(2)
                .context("The sample needs a control pin")?
                .clone();
            baseline.scene.parts = vec![control];
            baseline.sources = design.sources.clone();
            let rev = project.commit(&baseline.bytes()?, "Connector v2 · control pin")?;
            project.tag("v2-baseline", &rev)?;
        }
        Self::load(project, data)
    }
    pub fn open(path: &Path, data: &Path) -> Result<Self> {
        let project = Project::open(path)?;
        let restored = project
            .root()
            .parent()
            .filter(|_| project.root().ends_with("project"))
            .map(|p| p.join("data-home/layerwork"))
            .filter(|dir| dir.join("library.sqlite3").is_file());
        Self::load(project, restored.as_deref().unwrap_or(data))
    }
    fn load(project: Project, data: &Path) -> Result<Self> {
        fs::create_dir_all(data)?;
        let lib = Library::open(&data.join("library.sqlite3"))?;
        if !lib.is_read_only() {
            lib.index_project(&project)?;
            let process = crate::materials::Process::default();
            lib.save_process(&process.id, &serde_json::to_vec(&process)?)?;
            lib.save_profile(
                &Filament::default().id,
                &serde_json::to_vec(&Filament::default())?,
            )?;
        }
        let bytes = match project.draft()? {
            Some(bytes) => bytes,
            None => project.scene("HEAD")?,
        };
        let recovery = if lib.is_read_only() || project.is_read_only() {
            Vec::new()
        } else {
            lib.recover_exports(&project)?
        };
        Ok(Self {
            recovery,
            edits: Default::default(),
            project,
            lib,
            design: Design::read(&bytes)?,
            data: data.into(),
        })
    }
    pub fn refresh_index(&self) -> Result<()> {
        if !self.lib.is_read_only() {
            self.lib.index_project(&self.project)?;
        }
        Ok(())
    }
    pub fn draft(&mut self, next: Design) -> Result<()> {
        self.write_edit(next, vec![])
    }
    pub fn reload(&mut self) -> Result<()> {
        let bytes = match self.project.draft()? {
            Some(bytes) => bytes,
            None => self.project.scene("HEAD")?,
        };
        self.design = Design::read(&bytes)?;
        self.edits.reset();
        self.refresh_index()
    }
    pub fn commit(&mut self, message: &str) -> Result<String> {
        ensure!(!message.trim().is_empty(), "Enter a checkpoint message");
        anyhow::ensure!(
            self.design.schema <= crate::document::SCHEMA,
            "Open in a newer Layerwork before committing"
        );
        let rev = self.project.commit(&self.design.bytes()?, message.trim())?;
        self.edits.reset();
        self.refresh_index()
            .context("Checkpoint was committed. Reopen to refresh the project list.")?;
        Ok(rev)
    }
    pub fn import_preview(
        &self,
        path: &Path,
        scale: f64,
        mut source: crate::document::Source,
        cancelled: &std::sync::atomic::AtomicBool,
    ) -> Result<crate::review::Review> {
        let input = layerwork_import::read_cancellable(path, scale, cancelled)?;
        let hash = layerwork_storage::digest(&input.bytes);
        let mut design = self.design.clone();
        let first = design.scene.parts.len();
        let mut warnings = input.warnings;
        source.file_name = path
            .file_name()
            .context("Missing file name")?
            .to_string_lossy()
            .into_owned();
        if source.file_name.to_ascii_lowercase().ends_with(".stl") {
            source.scale_mm = Some(scale);
            warnings.push(format!("STL scale · {scale} mm per file unit"));
        }
        source.warnings = warnings.clone();
        for item in input.parts {
            let part = mesh_part(item.mesh, item.name, Filament::default().id);
            design.sources.insert(part.id.clone(), hash.clone());
            design.scene.parts.push(part);
        }
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for part in &design.scene.parts[first..] {
            let bounds = part.bounds().map_err(anyhow::Error::msg)?;
            for i in 0..3 {
                min[i] = min[i].min(bounds.min[i]);
                max[i] = max[i].max(bounds.max[i]);
            }
        }
        let [w, d, h] = std::array::from_fn(|i| max[i] - min[i]);
        let count = design.scene.parts.len() - first;
        ensure!(count > 0, "This file contains no printable objects");
        let title = format!(
            "Import {} · {count} parts · {w:.2} × {d:.2} × {h:.2} mm",
            source.file_name
        );
        if !source.url.is_empty() {
            warnings.push(format!(
                "Source: {} · {} · {} · {}",
                source.url, source.author, source.license, source.restrictions
            ));
        }
        design.origins.insert(hash, source);
        let mut review = crate::review::Review::new(self, title, design)?;
        review.assets.push(input.bytes);
        review.warnings = warnings;
        Ok(review)
    }
    pub fn pins(&mut self) -> Result<()> {
        let mut design = self.design.clone();
        ensure!(
            design
                .scene
                .parts
                .iter()
                .any(|p| matches!(p.shape, Shape::Pin(_))),
            "Choose a checkpoint with an editable pin"
        );
        layerwork_domain::Proposal::pin_plate(&design.scene)
            .map_err(anyhow::Error::msg)?
            .apply(&mut design.scene)
            .map_err(anyhow::Error::msg)?;
        self.draft(design)
    }
    pub fn save_profile(&self, f: Filament) -> Result<String> {
        self.save_revision(f, None, &[])
    }
    pub fn assign(&mut self, index: usize, id: &str) -> Result<()> {
        let mut design = self.design.clone();
        let profile: Filament = serde_json::from_slice(&self.lib.profile(id)?)?;
        let part = design.scene.parts.get_mut(index).context("Select a part")?;
        design.links.remove(&part.id);
        part.material = id.into();
        design.profiles.insert(id.into(), profile);
        self.draft(design)
    }
    pub fn export(
        &self,
        rev: &str,
        plate_number: usize,
        override_printer: Option<Printer>,
        slots: &BTreeMap<String, Option<u8>>,
        dir: &Path,
    ) -> Result<Exported> {
        let revision = self.project.resolve(rev)?;
        let mut d = Design::read(&self.project.scene(&revision)?)?;
        d.select(plate_number)?;
        if let Some(p) = override_printer {
            d.scene.printer = p;
        }
        let fit = d.fit();
        ensure!(fit.errors.is_empty(), "{}", fit.errors.join(" · "));
        let mut materials = Vec::new();
        let mut indices = BTreeMap::new();
        let used = d.used();
        ensure!(!used.is_empty(), "The plate is empty");
        let mut assigned = BTreeSet::new();
        for id in &used {
            let f = d
                .profiles
                .get(id)
                .context("A material snapshot is missing")?;
            f.check()?;
            let slot = slots
                .get(id)
                .context("Confirm a spool or slot for every material")?;
            match slot {
                Some(n) => {
                    ensure!(
                        (1..=4).contains(n) && assigned.insert(*n),
                        "Assign a distinct AMS Lite slot from 1 to 4"
                    );
                }
                None => ensure!(used.len() == 1, "External spool requires a single material"),
            }
            indices.insert(id.clone(), materials.len());
            materials.push(studio::Material {
                revision: id.clone(),
                name: f.name.clone(),
                family: f.family.clone(),
                color: f.color.clone(),
                nozzle_c: f.nozzle_c,
                bed_c: f.bed_c,
                slot: *slot,
            });
        }
        ensure!(materials.windows(2).all(|m| m[0].bed_c == m[1].bed_c),
            "The profiles request different bed temperatures. Assign profiles with a reviewed common bed setting.");
        let mut parts = vec![];
        for p in &d.scene.parts {
            let mesh = p.placed_mesh().map_err(anyhow::Error::msg)?;
            parts.push(studio::Part {
                id: p.id.clone(),
                name: p.name.clone(),
                vertices: mesh.vertices,
                triangles: mesh.triangles,
                material: indices[&p.material],
            });
        }
        let plate = studio::Plate {
            project_id: self.project.id().into(),
            revision: revision.clone(),
            printer: printer_name(&d.scene.printer).into(),
            materials,
            parts,
            outer_wall_mm_s: d.wall_speed,
        };
        let mut receipt = None;
        let a = studio::write_project_tracked(dir, &plate, None, |a| {
            let manifest = serde_json::to_vec(&serde_json::json!({
                "studio":a.manifest, "printer":d.scene.printer, "slot_plan":slots,
                "plate":plate_number,"warnings":fit.warnings
            }))?;
            let id = a.manifest["export_id"]
                .as_str()
                .context("Missing artifact identifier")?
                .to_owned();
            self.lib
                .begin_export(&self.project, &id, &revision, &a.path, &a.sha256, &manifest)?;
            receipt = Some((id, manifest));
            Ok(())
        })?;
        let (id, manifest) = receipt.context("The validated export has no receipt")?;
        self.lib
            .record_export(
                &id,
                self.project.id(),
                &revision,
                &a.path,
                &a.sha256,
                &manifest,
            )
            .context("The 3MF is saved. Reopen the project to recover its export record.")?;
        self.lib
            .save_slot_plan(printer_name(&d.scene.printer), &serde_json::to_vec(slots)?)?;
        Ok(Exported {
            id,
            path: a.path,
            digest: a.sha256,
        })
    }
    pub fn launch(&self, id: &str, exe: &Path) -> Result<()> {
        let record = self
            .lib
            .exports(self.project.id())?
            .into_iter()
            .find(|r| r.id == id)
            .context("Export record missing")?;
        self.lib
            .export_event(id, "launch_requested", "Opening the recorded project file")?;
        if let Err(e) = studio::launch(exe, &record.path, &record.digest) {
            self.lib.export_event(id, "launch_failed", &e.to_string())?;
            bail!(
                "{} was saved. Studio launch failed: {e}",
                record.path.display()
            );
        }
        Ok(())
    }
    pub fn reproduce(&self, id: &str, dir: &Path) -> Result<Exported> {
        let r = self
            .lib
            .exports(self.project.id())?
            .into_iter()
            .find(|r| r.id == id)
            .context("Unknown export ID")?;
        let manifest: serde_json::Value = serde_json::from_slice(&r.manifest)?;
        self.export(
            &r.revision,
            manifest["plate"].as_u64().unwrap_or(1) as usize,
            Some(serde_json::from_value(manifest["printer"].clone())?),
            &serde_json::from_value(manifest["slot_plan"].clone())?,
            dir,
        )
    }
}
pub struct Exported {
    pub id: String,
    pub path: PathBuf,
    pub digest: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_writes_no_assets_until_approval_and_can_be_redone() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut b = Bench::create(&tmp.path().join("blank"), false, tmp.path())?;
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/spice-rack.stl");
        let preview = b.import_preview(&path, 0.5, Default::default(), &Default::default())?;
        assert!(!preview.warnings.is_empty());
        assert!(b.project.draft()?.is_none());
        assert_eq!(
            preview.next.scene.parts[0].bounds().unwrap().size(),
            [110., 55., 16.]
        );
        let hash = layerwork_storage::digest(&fs::read(&path)?);
        b.accept(preview)?;
        b.undo()?;
        assert!(b.design.scene.parts.is_empty());
        b.redo()?;
        let rev = b.commit("Import half-size rack")?;
        assert_eq!(b.project.asset(&rev, &hash)?, fs::read(path)?);
        Ok(())
    }
    #[test]
    fn handoff_pins_the_selected_plate_across_reopen() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let project = temp.path().join("pins");
        let mut bench = Bench::create(&project, true, temp.path())?;
        bench.pins()?;
        let mut next = bench.design.clone();
        next.add_plate()?;
        next.select(1)?;
        next.move_part("pin-3", 2)?;
        next.select(1)?;
        bench.draft(next)?;
        let rev = bench.commit("Isolate the control pin")?;
        let slots = BTreeMap::from([(Filament::default().id, None)]);
        let a = bench.export(&rev, 2, None, &slots, temp.path())?;
        let other = bench.export(&rev, 1, None, &slots, temp.path())?;
        assert_ne!(a.digest, other.digest);
        drop(bench);
        let bench = Bench::open(&project, temp.path())?;
        assert_eq!(bench.design.plate(), 1);
        assert_eq!(a.digest, bench.reproduce(&a.id, temp.path())?.digest);
        Ok(())
    }
    #[test]
    fn reopen_the_five_pin_checkpoint_and_reproduce_its_export() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let project = tmp.path().join("Spice rack");
        let data = tmp.path().join("data");
        let out = tmp.path().join("output");
        let mut b = Bench::create(&project, true, &data)?;
        let original = b.project.resolve("main")?;
        let baseline = b.project.resolve("v2-baseline")?;
        let profile = Filament {
            name: "Bench PLA".into(),
            color: "#8C5F30".into(),
            ..Default::default()
        };
        let saved = b.save_profile(profile)?;
        b.assign(0, &saved)?;
        b.pins()?;
        let rev = b.commit("Five shank diameters")?;
        assert_eq!(b.design.scene.parts.len(), 5);
        let plan = BTreeMap::from([(saved, None)]);
        let a = b.export(&rev, 1, None, &plan, &out)?;
        assert!(b.launch(&a.id, &tmp.path().join("Missing Studio")).is_err());
        assert!(a.path.is_file());
        drop(b);
        let b = Bench::open(&project, &data)?;
        assert_eq!(b.project.resolve("main")?, original);
        assert_eq!(b.project.resolve("v2-baseline")?, baseline);
        assert_eq!(b.project.head()?, rev);
        assert!(b.project.draft()?.is_none());
        let again = b.reproduce(&a.id, &out)?;
        assert_ne!(a.path, again.path);
        assert_eq!(a.digest, again.digest);
        let rack = Design::read(&b.project.scene("main")?)?;
        let slots = rack.used().into_iter().map(|id| (id, None)).collect();
        let err = b
            .export("main", 1, Some(Printer::A1Mini), &slots, &out)
            .err()
            .context("Expected fit failure")?;
        assert!(err.to_string().contains("40"), "{err}");
        Ok(())
    }
}
