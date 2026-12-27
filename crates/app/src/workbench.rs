//! Local project workflows shared by the desktop and command-line entry points.
use crate::materials::{open_library, MaterialStore};
use anyhow::{ensure, Context, Result};
use layerwork_domain::{import_stl, Mesh, Part, Placement, Printer, Scene, Shape};
use layerwork_storage::{Library, PrinterRevision, Project};
use layerwork_studio as studio;
use serde::{Deserialize, Serialize};
#[cfg(test)]
use std::fs;
use std::sync::atomic::{AtomicU8, Ordering};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[cfg(test)]
pub(crate) mod gallery;
mod native;
pub(crate) mod sample;
mod slots;

pub(crate) use crate::platform::data_dir;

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
            id: Self::GENERIC_ID.into(),
            name: "Generic PLA".into(),
            family: "PLA".into(),
            color: "#388B85".into(),
            nozzle_c: 210,
            bed_c: 55,
            settings: None,
        }
    }
}
impl Filament {
    pub const GENERIC_ID: &'static str = "generic-pla-v1";
    pub const LEGACY_ID: &'static str = "example-pla-v1";

    /// Earlier versions embedded this exact revision in every project and
    /// also inserted it into every library. Never rewrite a saved checkpoint.
    pub(crate) fn legacy_placeholder() -> Self {
        Self {
            id: Self::LEGACY_ID.into(),
            name: "Example PLA · Lagoon".into(),
            ..Self::default()
        }
    }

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
    p.studio_name()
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
    pub reopened: Vec<String>,
    pub edits: crate::review::EditHistory,
    pub project: Project,
    /// Project index and export receipts, local to a recovered copy.
    pub lib: Library,
    shared_materials: Option<Library>,
    pub design: Design,
    pub data: PathBuf,
}
impl Bench {
    pub fn create(path: &Path, demo: bool, data: &Path) -> Result<Self> {
        Self::create_on(path, demo, Printer::A1, data)
    }
    pub(crate) fn create_on(
        path: &Path,
        demo: bool,
        printer: Printer,
        data: &Path,
    ) -> Result<Self> {
        Self::create_configured(path, demo, printer, Default::default(), data)
    }

    pub(crate) fn create_configured(
        path: &Path,
        demo: bool,
        printer: Printer,
        hardware: crate::document::PrinterSetups,
        data: &Path,
    ) -> Result<Self> {
        Self::create_with_machine(path, demo, printer, hardware, None, data)
    }

    pub(crate) fn create_with_machine(
        path: &Path,
        demo: bool,
        printer: Printer,
        hardware: crate::document::PrinterSetups,
        machine: Option<crate::document::printers::Instance>,
        data: &Path,
    ) -> Result<Self> {
        hardware.validate()?;
        let mut scene = Scene::rack();
        scene.printer = printer;
        scene.parts.clear();
        let mut design = Design::new(scene);
        design.hardware = hardware;
        if let Some(machine) = machine {
            design.select_instance(machine)?;
        }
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
            let main = project.commit(&design.bytes()?, "Import rack")?;
            project.fork("end-clips", &main)?;
            let mut clips = Design::new(Scene::clips());
            clips.hardware = hardware;
            clips.scene.printer = printer;
            clips.sources = design.sources.clone();
            project.commit(&clips.bytes()?, "Arrange six clip samples")?;
            project.fork("wide-base", &main)?;
            project.fork("pivot-pin", &main)?;
            let mut baseline = Design::new(Scene::pins());
            baseline.hardware = hardware;
            baseline.scene.printer = printer;
            let control = baseline
                .scene
                .parts
                .get(2)
                .context("The sample needs a control pin")?
                .clone();
            baseline.scene.parts = vec![control];
            baseline.sources = design.sources.clone();
            let rev = project.commit(&baseline.bytes()?, "Control pin")?;
            project.tag("v2-baseline", &rev)?;
        }
        Self::load(project, data)
    }
    pub fn open(path: &Path, data: &Path) -> Result<Self> {
        Self::from_project(Project::open(path)?, data)
    }
    pub(crate) fn from_project(project: Project, data: &Path) -> Result<Self> {
        let restored = project
            .root()
            .parent()
            .filter(|_| project.root().ends_with("project"))
            .map(|p| p.join("data-home/layerwork"))
            .filter(|dir| dir.join("library.sqlite3").is_file());
        Self::load(project, restored.as_deref().unwrap_or(data))
    }
    fn load(project: Project, data: &Path) -> Result<Self> {
        let lib = open_library(data)?;
        let bytes = match project.draft()? {
            Some(bytes) => bytes,
            None => project.scene("HEAD")?,
        };
        let design = Design::read(&bytes)?;
        let readonly = project.is_read_only() || lib.is_read_only() || design.supported().is_err();
        let recovery = if readonly {
            Vec::new()
        } else {
            lib.index_project(&project)?;
            lib.recover_exports(&project)?
        };
        let reopened = if readonly {
            vec![]
        } else {
            lib.recovery_summary(&project).unwrap_or_else(|_| vec!["Recovery notes unavailable. Check disk space and permissions, then reopen this project.".into()])
        };
        Ok(Self {
            reopened,
            recovery,
            edits: Default::default(),
            project,
            lib,
            shared_materials: None,
            design,
            data: data.into(),
        })
    }

    /// A recovered desktop project keeps its own receipts but always uses
    /// the current user's live inventory. Opening an archive from the CLI
    /// can still inspect it in isolation.
    pub(crate) fn use_shared_materials(&mut self, data: &Path) -> Result<()> {
        self.shared_materials = if self.data == data {
            None
        } else {
            Some(open_library(data)?)
        };
        Ok(())
    }

    pub(crate) fn materials(&self) -> MaterialStore<'_> {
        MaterialStore {
            lib: self.shared_materials.as_ref().unwrap_or(&self.lib),
        }
    }
    pub fn writable(&self) -> Result<()> {
        self.design.supported()?;
        ensure!(
            !self.project.is_read_only()
                && !self.lib.is_read_only()
                && !self.materials().lib.is_read_only(),
            "The project or library needs a newer version of Layerwork"
        );
        Ok(())
    }

    pub fn refresh_index(&self) -> Result<()> {
        if self.writable().is_ok() {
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
    /// Both manual and Assistant-approved switches reopen the destination's
    /// own draft. Restore the previous view if that draft cannot be loaded.
    pub fn switch_branch(&mut self, branch: &str) -> Result<()> {
        let previous = self.project.branch()?;
        self.project.switch(branch)?;
        if let Err(e) = self.reload() {
            self.project.switch(&previous)?;
            self.reload()?;
            return Err(e);
        }
        Ok(())
    }
    pub fn commit(&mut self, message: &str) -> Result<String> {
        ensure!(!message.trim().is_empty(), "Enter a checkpoint message");
        self.writable()?;
        self.design.validate()?;
        let message = format!(
            "{}\n\nLayerwork-Validation: {}",
            message.trim(),
            self.design.validation_summary()
        );
        let rev = self.project.commit(&self.design.bytes()?, &message)?;
        self.edits.reset();
        self.refresh_index()
            .context("Checkpoint was committed. Reopen to refresh the project list.")?;
        Ok(rev)
    }
    /// Start from the live branch, including all of its plates and pending
    /// imports. A draft is never silently left behind or silently committed.
    pub fn fork_current(&mut self, name: &str, checkpoint: Option<&str>) -> Result<()> {
        self.writable()?;
        self.project.check_new_refs(Some(name), None)?;
        let dirty = self.project.draft()?.is_some();
        ensure!(
            dirty == checkpoint.is_some(),
            "The draft changed. Review the branch again."
        );
        let active = self.design.plate();
        let head = if let Some(message) = checkpoint {
            self.commit(message)?
        } else {
            self.project.head()?
        };
        self.project.fork(name, &head).with_context(|| {
            if dirty {
                "Checkpoint saved. Could not create the branch."
            } else {
                "Could not create the branch."
            }
        })?;
        self.reload()?;
        self.design.select(active)
    }
    pub fn import_preview(
        &self,
        path: &Path,
        scale: f64,
        source: crate::document::Source,
        cancelled: &std::sync::atomic::AtomicBool,
    ) -> Result<crate::review::Review> {
        self.import_on(self.design.plate(), path, scale, source, cancelled)
    }

    /// The destination only becomes active when the review is accepted.
    pub fn import_on(
        &self,
        plate: usize,
        path: &Path,
        scale: f64,
        source: crate::document::Source,
        cancelled: &std::sync::atomic::AtomicBool,
    ) -> Result<crate::review::Review> {
        let input = layerwork_import::read_cancellable(path, scale, cancelled)?;
        self.review_import(plate, path, scale, source, input)
    }

    pub fn review_import(
        &self,
        plate: usize,
        path: &Path,
        scale: f64,
        mut source: crate::document::Source,
        input: layerwork_import::Imported,
    ) -> Result<crate::review::Review> {
        let mut design = self.design.clone();
        design.select(plate)?;
        crate::discovery::add_metadata(&mut source, input.metadata);
        let hash = layerwork_storage::digest(&input.bytes);
        let first = design.scene.parts.len();
        let mut warnings = input.warnings;
        source.file_name = path
            .file_name()
            .context("Missing file name")?
            .to_string_lossy()
            .into_owned();
        if source.file_name.to_ascii_lowercase().ends_with(".stl") {
            source.scale_mm = Some(scale);
            if scale != 1. {
                warnings.push(format!("STL scale · {scale} mm per file unit"));
            }
        }
        source.warnings = warnings.clone();
        if !source.url.is_empty() || !source.author.is_empty() || !source.license.is_empty() {
            let mut details = [
                &source.url,
                &source.author,
                &source.license,
                &source.restrictions,
            ]
            .into_iter()
            .filter(|s| !s.is_empty())
            .cloned()
            .collect::<Vec<_>>();
            if !source.retrieved.is_empty() {
                details.push(format!("Retrieved {}", source.retrieved));
            }
            warnings.push(details.join(" · "));
        }
        let file_name = source.file_name.clone();
        let record = design.register_source(source);
        let material = design.starter_material();
        for item in input.parts {
            let part = mesh_part(item.mesh, item.name, material.clone());
            design.set_source(&part.id, Some(hash.clone()), Some(record.clone()));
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
        let parts = if count == 1 { "part" } else { "parts" };
        let title = format!("Import {file_name} · {count} {parts} · {w:.2} × {d:.2} × {h:.2} mm");
        let mut review = crate::review::Review::new(self, title, design)?;
        review.assets.push(input.bytes);
        review.warnings = warnings;
        Ok(review)
    }
    pub fn pins(&mut self) -> Result<()> {
        let mut design = self.design.clone();
        let id = design
            .scene
            .parts
            .iter()
            .find(|p| matches!(p.shape, Shape::Pin(_)))
            .context("Choose a checkpoint with an editable pin")?
            .id
            .clone();
        design.pin_variants(&id)?;
        self.draft(design)
    }
    pub fn assign(&mut self, index: usize, id: &str) -> Result<()> {
        let mut design = self.design.clone();
        let part = self
            .design
            .scene
            .parts
            .get(index)
            .context("Select a part")?;
        self.set_colors(
            &mut design,
            &part.id,
            layerwork_domain::Axis::Z,
            &[],
            &[id.to_string()],
        )?;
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
        self.export_plates(rev, &[plate_number], override_printer, slots, dir)
    }

    pub fn export_plates(
        &self,
        rev: &str,
        numbers: &[usize],
        override_printer: Option<Printer>,
        slots: &BTreeMap<String, Option<u8>>,
        dir: &Path,
    ) -> Result<Exported> {
        self.write_export(
            rev,
            numbers,
            override_printer,
            slots,
            dir,
            ExportMode::Fresh,
        )
    }

    pub fn write_export(
        &self,
        rev: &str,
        numbers: &[usize],
        override_printer: Option<Printer>,
        slots: &BTreeMap<String, Option<u8>>,
        dir: &Path,
        mode: ExportMode<'_>,
    ) -> Result<Exported> {
        self.writable()?;
        mode.check()?;
        // Resolve exactly once. All source plates and the receipt refer to
        // one immutable project snapshot, irrespective of later draft edits.
        let revision = self.project.resolve(rev)?;
        let source = self.project.scene(&revision)?;
        let mut d = Design::read_supported(&source)?;
        let plans = d.resolve_plates(numbers, override_printer, slots)?;
        let remember_slots = !matches!(mode, ExportMode::Replay { .. });
        let legacy = matches!(mode, ExportMode::Replay { legacy: true, .. });
        ensure!(
            !legacy || numbers.len() == 1,
            "Legacy exports require one plate"
        );
        let mut plates = Vec::with_capacity(plans.len());
        let mut warnings = Vec::new();
        let mut links = Vec::new();
        let mut plate_reviews = Vec::new();
        for (&n, mut resolved) in numbers.iter().zip(plans) {
            mode.check()?;
            d.select(n)?;
            if let Some(printer) = override_printer {
                d.scene.printer = printer;
            }
            let fit = d.fit();
            ensure!(
                fit.errors.is_empty(),
                "Plate {n} · {}",
                fit.errors.join(" · ")
            );
            let colors = d
                .scene
                .parts
                .iter()
                .filter_map(|p| d.colors.get_key_value(&p.id))
                .collect::<BTreeMap<_, _>>();
            ensure!(
                !legacy
                    || (d.active_links().next().is_none()
                        && d.process.is_none()
                        && colors.is_empty()),
                "Material regions need the multipart serializer"
            );
            let plate = d
                .studio_plate(self.project.id(), &revision, &mut resolved)
                .map_err(|e| anyhow::anyhow!("Plate {n} · {e:#}"))?;
            let settings = resolved.settings.context("Missing process settings")?;
            plates.push((plate, settings));
            let mut local = fit.warnings;
            local.append(&mut resolved.warnings);
            let active: Vec<_> = d.active_links().collect();
            let numbers_on_pins: BTreeMap<_, _> = d
                .scene
                .parts
                .iter()
                .filter_map(|p| d.number(p).map(|n| (&p.id, n)))
                .collect();
            plate_reviews.push(serde_json::json!({
                "source_plate": n, "studio_plate": plates.len(), "warnings": local,
                "link_ids": active.iter().map(|link| &link.id).collect::<Vec<_>>(),
                "color_bands": colors,
                "number_inlays": numbers_on_pins,
            }));
            links.extend(active.into_iter().cloned());
            warnings.extend(local.into_iter().map(|text| {
                if numbers.len() > 1 {
                    format!("Plate {n} · {text}")
                } else {
                    text
                }
            }));
        }
        let printer = PrinterRevision::configured(
            printer_name(&d.scene.printer),
            d.hardware.get(d.scene.printer),
        )?;
        let mut receipt = None;
        let journal = |a: &studio::Artifact| -> Result<()> {
            if let ExportMode::Replay { digest, .. } = mode {
                ensure!(a.sha256 == digest,
                    "The regenerated file differs from its receipt. Review a new export from the saved checkpoint.");
            }
            let manifest = serde_json::to_vec(&serde_json::json!({
                "studio":a.manifest, "printer":d.scene.printer, "printer_snapshot":printer,
                "slot_plan":slots, "physical_printer":d.instances.get(&d.scene.printer),
                "plate":numbers[0], "plates":numbers, "plate_reviews":plate_reviews,
                "warnings":warnings,"process":d.process,"links":links,
                "app_version":env!("CARGO_PKG_VERSION"),"design_sha256":layerwork_storage::digest(&source)
            }))?;
            let id = a.manifest["export_id"]
                .as_str()
                .context("Missing artifact identifier")?
                .to_owned();
            if let ExportMode::Interactive(gate) = mode {
                gate.begin_publication()?;
            }
            self.lib
                .begin_export(&self.project, &id, &revision, &a.path, &a.sha256, &manifest)?;
            receipt = Some((id, manifest));
            Ok(())
        };
        mode.check()?;
        let a = if legacy {
            studio::write_project_tracked(dir, &plates[0].0, None, journal)?
        } else {
            studio::write_plates_tracked(dir, &plates, journal)?
        };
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
        // Example materials are project snapshots. Exporting a tutorial
        // must never import example stock or displace a working tray plan.
        // None is an external spool only for a single material. Never overwrite
        // the confirmed trays with an incomplete project mapping.
        let complete = slots.len() == 1 || slots.values().all(Option::is_some);
        if d.scene.printer.brand() == layerwork_domain::Brand::BambuLab
            && !d.instances.contains_key(&d.scene.printer)
            && remember_slots
            && complete
            && !slots.keys().any(|id| sample::slot(id).is_some())
        {
            self.remember_slots(&printer, &d.profiles, slots)
                .with_context(|| {
                    format!(
                        "The 3MF is saved at {}. The printer assignments could not be remembered.",
                        a.path.display()
                    )
                })?;
        }
        Ok(Exported {
            id,
            path: a.path,
            digest: a.sha256,
            warnings,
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
            return Err(e).with_context(|| {
                format!("{} was saved. Studio launch failed", record.path.display())
            });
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
        let numbers: Vec<usize> = match manifest.get("plates") {
            Some(numbers) => serde_json::from_value(numbers.clone())?,
            None => vec![manifest["plate"].as_u64().unwrap_or(1) as usize],
        };
        if manifest["native"] == true {
            return self.write_native(
                &r.revision,
                &numbers,
                serde_json::from_value(manifest["portable_target"].clone())?,
                dir,
                ExportMode::Replay {
                    legacy: false,
                    digest: &r.digest,
                },
            );
        }
        self.write_export(
            &r.revision,
            &numbers,
            Some(serde_json::from_value(manifest["printer"].clone())?),
            &serde_json::from_value(manifest["slot_plan"].clone())?,
            dir,
            ExportMode::Replay {
                legacy: manifest["studio"]["serializer"] == "layerwork-single-plate-v1",
                digest: &r.digest,
            },
        )
    }
}

pub enum ExportMode<'a> {
    Fresh,
    Interactive(&'a ExportGate),
    Replay { legacy: bool, digest: &'a str },
}
impl ExportMode<'_> {
    fn check(&self) -> Result<()> {
        if let Self::Interactive(gate) = self {
            ensure!(!gate.cancelled(), "Canceled before saving the 3MF");
        }
        Ok(())
    }
}

/// Cancel and publication race for one transition. After publication starts
/// the journal must be completed, and the UI must never report cancellation.
#[derive(Default)]
pub struct ExportGate(AtomicU8);
impl ExportGate {
    const PREPARING: u8 = 0;
    const CANCELLED: u8 = 1;
    const PUBLISHING: u8 = 2;
    pub fn preparing(&self) -> bool {
        self.0.load(Ordering::Acquire) == Self::PREPARING
    }
    pub fn cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire) == Self::CANCELLED
    }
    pub fn cancel(&self) {
        let _ = self.0.compare_exchange(
            Self::PREPARING,
            Self::CANCELLED,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
    }
    fn begin_publication(&self) -> Result<()> {
        self.0
            .compare_exchange(
                Self::PREPARING,
                Self::PUBLISHING,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .map(|_| ())
            .map_err(|_| anyhow::anyhow!("Canceled before saving the 3MF"))
    }
}

pub struct Exported {
    pub id: String,
    pub path: PathBuf,
    pub digest: String,
    pub warnings: Vec<String>,
}

#[cfg(test)]
mod branch_tests;

#[cfg(test)]
mod plate_tests;

#[cfg(test)]
mod confirmation_tests;

#[cfg(test)]
mod import_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn importing_into_another_plate_only_switches_on_approval() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut b = Bench::create(&tmp.path().join("many"), false, tmp.path())?;
        let mut d = b.design.clone();
        d.add_plate()?;
        d.select(1)?;
        b.draft(d)?;
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/spice-rack.stl");
        let review = b.import_on(2, &path, 0.5, Default::default(), &Default::default())?;
        assert_eq!(b.design.plate(), 1);
        assert_eq!(b.design.plates().map(|s| s.parts.len()).sum::<usize>(), 0);
        assert_eq!(review.next.plate(), 2);
        b.accept(review)?;
        assert_eq!(b.design.plate(), 2);
        assert_eq!(
            b.design.plates().map(|s| s.parts.len()).collect::<Vec<_>>(),
            [0, 1]
        );
        b.undo()?;
        assert_eq!(b.design.plate(), 1);
        assert_eq!(b.design.plates().map(|s| s.parts.len()).sum::<usize>(), 0);
        Ok(())
    }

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
    fn identical_source_bytes_keep_separate_attribution_on_import_and_transfer() -> Result<()> {
        use crate::document::Source;
        use layerwork_domain::{Axis, Edit};
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("sources");
        let mut bench = Bench::create(&root, false, temp.path())?;
        let blank = bench.project.head()?;
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/spice-rack.stl");
        let creator = Source {
            author: "Print Lab".into(),
            url: "https://www.thingiverse.com/thing:1234".into(),
            license: "CC BY 4.0".into(),
            restrictions: "Credit Print Lab".into(),
            retrieved: "2023-02-28".into(),
            ..Default::default()
        };
        let cancel = Default::default();
        let first = bench.import_preview(&path, 0.5, creator, &cancel)?;
        let id = first.next.scene.parts[0].id.clone();
        bench.accept(first)?;
        let original = bench.commit("Catalog version")?;
        let second = bench.import_preview(&path, 1., Source::default(), &cancel)?;
        let local = second.next.scene.parts[1].id.clone();
        bench.accept(second)?;
        let both = bench.commit("Same STL at different scale")?;
        let read = Design::read(&bench.project.scene(&both)?)?;
        assert_eq!(read.sources[&id], read.sources[&local]);
        let source = read.source(&id).unwrap();
        assert_eq!(source.author, "Print Lab");
        assert_eq!(source.scale_mm, Some(0.5));
        assert!(read.source(&local).unwrap().author.is_empty());
        assert_eq!(read.source(&local).unwrap().scale_mm, Some(1.));

        bench.project.fork("elsewhere", &blank)?;
        bench.reload()?;
        bench.accept(bench.transfer_preview(&both, &local, false)?)?;
        bench.accept(bench.transfer_preview(&original, &id, false)?)?;
        bench.accept(bench.edit_preview(Edit::Duplicate {
            id: id.clone(),
            new_id: "copy".into(),
            offset_mm: [0., 60., 0.],
        })?)?;
        bench.accept(bench.edit_preview(Edit::Split {
            id: id.clone(),
            new_id: "split".into(),
            axis: Axis::X,
            offset_mm: 55.,
        })?)?;
        bench.commit("Preserve both sources and their derivatives")?;
        drop(bench);
        let reopened = Bench::open(&root, temp.path())?;
        assert_eq!(reopened.design.source(&local).unwrap().scale_mm, Some(1.));
        assert!(reopened.design.source(&local).unwrap().author.is_empty());
        for part in [&id[..], "copy", "split"] {
            assert!(reopened.design.source(part) == Some(source));
        }
        Ok(())
    }

    #[test]
    fn prusa_export_and_replay_preserve_target_without_saving_ams_slots() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let project = temp.path().join("pins");
        let mut bench = Bench::create(&project, true, temp.path())?;
        bench.pins()?;
        let rev = bench.commit("Export to MK4S")?;
        let slots = BTreeMap::from([(Filament::default().id, None)]);
        let file = bench.export(&rev, 1, Some(Printer::PrusaMk4S), &slots, temp.path())?;
        assert!(bench.lib.slot_confirmation("MK4S")?.is_none());
        assert_eq!(bench.design.scene.printer, Printer::A1);
        drop(bench);
        let bench = Bench::open(&project, temp.path())?;
        let record = bench.lib.exports(bench.project.id())?.remove(0);
        let manifest: serde_json::Value = serde_json::from_slice(&record.manifest)?;
        assert_eq!(manifest["studio"]["serializer"], "layerwork-prusa-v1");
        assert_eq!(file.digest, bench.reproduce(&file.id, temp.path())?.digest);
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
        let failed = b
            .launch(&a.id, &tmp.path().join("Missing Studio"))
            .unwrap_err();
        assert!(failed.is::<std::io::Error>());
        assert!(format!("{failed:#}")
            .contains("was saved. Studio launch failed: Could not launch Studio."));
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
