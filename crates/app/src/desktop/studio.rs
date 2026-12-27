//! Studio review owns an isolated project version and a tentative per-printer plan.
mod assignments;
#[cfg(test)]
mod interactions;
mod options;
mod targets;
pub(super) use targets::ExportTarget;
mod physical;
mod plates;
mod review;
use super::*;
use crate::skin::{self, bold, paint_icon, regular, BORDER, HOVER, INK, INSET, LINE, MUTED, PAPER};
use crate::workbench::{printer_name, sample, ExportGate, ExportMode};
use eframe::egui::{pos2, vec2, Align2, FontId, Rect, Response, Stroke, StrokeKind, Ui};
use options::Dialog;
use review::*;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{fs, path::PathBuf};

fn preference_path(slicer: Slicer) -> Result<PathBuf> {
    Ok(preferences::config_dir()?.join(match slicer {
        Slicer::BambuStudio => "studio-path",
        Slicer::PrusaSlicer => "prusaslicer-path",
        Slicer::OrcaSlicer => "orcaslicer-path",
        Slicer::Cura => "cura-path",
        Slicer::CrealityPrint => "creality-print-path",
    }))
}
/// The review can still choose a different executable for one session. A
/// settings edit stays local to the form until the user chooses Save changes.
pub(super) struct Location {
    slicer: Slicer,
    pub(super) session: String,
    saved: String,
    pub(super) draft: String,
    automatic: String,
    from_environment: Option<String>,
}

impl Location {
    pub(super) fn load(slicer: Slicer) -> Self {
        let saved = preference_path(slicer)
            .ok()
            .and_then(|path| fs::read_to_string(path).ok())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_default();
        let mut location = Self {
            slicer,
            session: String::new(),
            draft: saved.clone(),
            saved,
            automatic: slicer.default_executable().display().to_string(),
            from_environment: std::env::var(slicer.environment())
                .ok()
                .filter(|s| !s.trim().is_empty()),
        };
        location.session = location.executable();
        location
    }

    pub(super) fn rescan(&mut self) {
        let previous = self.executable();
        self.automatic = self.slicer.default_executable().display().to_string();
        if self.session == previous {
            self.session = self.executable();
        }
    }

    pub(super) fn executable(&self) -> String {
        self.from_environment.clone().unwrap_or_else(|| {
            if self.saved.is_empty() {
                self.automatic.clone()
            } else {
                self.saved.clone()
            }
        })
    }

    pub(super) fn hint(&self) -> &str {
        &self.automatic
    }

    pub(super) fn overridden(&self) -> bool {
        self.from_environment.is_some()
    }

    pub(super) fn pending(&self) -> Result<Option<String>> {
        if self.saved == self.draft {
            return Ok(None);
        }
        Self::normalize(&self.draft)
            .with_context(|| format!("Check the {} executable", self.slicer.name()))
            .map(Some)
    }

    fn normalize(value: &str) -> Result<String> {
        anyhow::ensure!(
            !value.chars().any(char::is_control),
            "Enter the executable name or path"
        );
        let value = value.trim();
        if value.is_empty() {
            return Ok(String::new());
        }
        let mut path = PathBuf::from(value);
        if let Ok(rest) = path.strip_prefix("~") {
            path = crate::platform::home()?.join(rest);
        }
        layerwork_studio::validate_executable(&path)?;
        Ok(path.to_string_lossy().into_owned())
    }

    pub(super) fn remember(&mut self, value: String) -> Result<()> {
        // Empty is the existing on-disk representation of automatic discovery.
        preferences::write_config(&preference_path(self.slicer)?, value.as_bytes())?;
        self.draft.clone_from(&value);
        self.saved = value;
        self.session = self.executable();
        Ok(())
    }
}

pub(super) struct Entry {
    native: bool,
    slicer: Slicer,
    id: String,
    path: PathBuf,
    state: String,
    label: String,
}

#[derive(serde::Deserialize)]
struct Selection {
    #[serde(default)]
    native: bool,
    portable_target: Option<Slicer>,
    plate: Option<usize>,
    plates: Option<Vec<usize>>,
    printer: Option<Printer>,
}

impl From<layerwork_storage::ExportRecord> for Entry {
    fn from(r: layerwork_storage::ExportRecord) -> Self {
        let mut native = true;
        let mut slicer = Slicer::default();
        let mut label = format!("Checkpoint {}", filaments::short(&r.revision));
        if let Ok(meta) = serde_json::from_slice::<Selection>(&r.manifest) {
            native = meta.native;
            if let Some(target) = meta.portable_target.filter(|t| t.portable()) {
                native = false;
                slicer = target;
                label.push_str(" · ");
                label.push_str(target.name());
            }
            if native {
                label.push_str(" · Native 3MF");
            }
            let numbers = meta.plates.unwrap_or_else(|| vec![meta.plate.unwrap_or(1)]);
            label.push_str(if numbers.len() == 1 {
                " · Plate "
            } else {
                " · Plates "
            });
            label.push_str(
                &numbers
                    .iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
            );
            if let Some(printer) = meta.printer {
                slicer = Slicer::for_printer(printer);
                label.push_str(" · ");
                label.push_str(printer_name(&printer));
            }
        }
        Self {
            slicer,
            native,
            id: r.id,
            path: r.path,
            state: r.state,
            label,
        }
    }
}

#[derive(Default)]
struct Recalled {
    slots: Slots,
    confirmed: Option<(String, String)>,
    legacy: bool,
}

pub(super) struct Published {
    printer: Printer,
    recalled: Recalled,
    show_history: bool,
}

impl Recalled {
    fn read(b: &Bench, printer: Printer) -> Result<Self> {
        let name = printer_name(&printer);
        let materials = b.materials();
        let (bindings, confirmed, legacy) = match materials.lib.slot_confirmation(name)? {
            Some(plan) => (
                plan.slots,
                Some((plan.confirmed_at, plan.printer_revision_id)),
                false,
            ),
            None if materials.lib.slot_plan(name)?.is_some() => {
                (materials.legacy_assignments(name)?, None, true)
            }
            _ => return Ok(Self::default()),
        };
        Ok(Self {
            slots: bindings
                .into_iter()
                .map(|s| (s.profile_revision_id, s.slot))
                .collect(),
            confirmed,
            legacy,
        })
    }
    fn show(&self, ui: &mut egui::Ui, stock: &filaments::Stock) {
        let Some((stamp, revision)) = &self.confirmed else {
            if self.legacy {
                ui.label("Older tray plan · Only unambiguous known slots were recalled. Check each assignment.");
            } else {
                ui.label("No saved plan for this printer. Choose your current spool or slots.");
            }
            return;
        };
        let when = stamp.split('.').next().unwrap_or(stamp).replace('T', " ");
        ui.collapsing(format!("Local tray plan · {when} UTC"), |ui| {
            ui.label(format!(
                "{revision} · Confirm what is physically loaded in Studio."
            ));
            ui.spacing_mut().interact_size.y = 22.;
            let external = self.slots.values().any(Option::is_none);
            for slot in if external { 0..=0 } else { 1..=4 } {
                let binding = (slot != 0).then_some(slot);
                let id = self
                    .slots
                    .iter()
                    .find_map(|(id, n)| (*n == binding).then_some(id));
                ui.horizontal_wrapped(|ui| {
                    ui.label(slot_label(binding));
                    if let Some(id) = id {
                        if let Some(profile) = stock.profile(id) {
                            filaments::swatch(ui, profile);
                            ui.label(format!("{} · {}", profile.name, profile.color));
                        }
                        ui.weak(filaments::short(id));
                    } else {
                        ui.weak("Empty");
                    }
                });
            }
        });
    }
}

pub(super) struct Handoff {
    // Repaint often, but report validation only when a control changed.
    acknowledge_fit: bool,
    acknowledge_conversion: bool,
    check_action: Option<&'static str>,
    rev: String,
    draft: Option<crate::review::Base>,
    previews: Vec<Vec<Object>>,
    dialog: Option<Dialog>,
    settings_open: bool,
    design: Design,
    slots: Slots,
    selected: BTreeSet<usize>,
    printer: Printer,
    plans: Vec<Slots>,
    saved: Vec<Recalled>,
    fit: Vec<[layerwork_domain::Fit; Printer::ALL.len()]>,
}
impl Handoff {
    // Opening Studio is a read operation, including for unsaved edits. The
    // private Git ref for a draft is created only on explicit confirmation.
    fn current(b: &Bench, cancel: &AtomicBool) -> Result<Self> {
        b.writable()?;
        let rev = b.project.head()?;
        if b.project.draft()?.is_some() {
            let mut review = Self::new(b, rev, b.design.clone(), cancel)?;
            review.draft = Some(b.base()?);
            Ok(review)
        } else {
            // Resolve and read the same pinned checkpoint that will be exported.
            let mut design = Design::read_supported(&b.project.scene(&rev)?)?;
            if b.design.plate() <= design.count() {
                design.select(b.design.plate())?;
            }
            Self::new(b, rev, design, cancel)
        }
    }

    fn export_revision(
        b: &Bench,
        rev: String,
        draft: Option<crate::review::Base>,
    ) -> Result<String> {
        if let Some(base) = draft {
            anyhow::ensure!(
                b.base()? == base,
                "The working draft changed. Open a fresh review before exporting."
            );
            b.project.snapshot(&b.design.bytes()?)
        } else {
            Ok(rev)
        }
    }
    fn new(b: &Bench, rev: String, mut design: Design, cancel: &AtomicBool) -> Result<Self> {
        let saved = Printer::ALL
            .into_iter()
            .map(|p| match design.instances.get(&p) {
                Some(machine) => Recalled::for_instance(b, machine),
                None => Recalled::read(b, p),
            })
            .collect::<Result<Vec<_>>>()?;
        let mut fit = Vec::new();
        let mut previews = Vec::new();
        let active = design.plate();
        for n in 1..=design.count() {
            anyhow::ensure!(!cancel.load(Ordering::Acquire), "Canceled");
            design.select(n)?;
            previews.push(revisions::checked_objects(&design)?.0);
            fit.push(
                design
                    .scene
                    .fit_catalog(|p| design.clearance_for(p, &design.clearance)),
            );
        }
        design.select(active)?;
        let available = design.nonempty_plates();
        let selected = if available.len() <= Slicer::for_printer(design.scene.printer).max_plates()
        {
            available.into_iter().collect()
        } else if available.contains(&active) {
            BTreeSet::from([active])
        } else {
            available.into_iter().take(1).collect()
        };
        let used: BTreeSet<_> = design
            .plates()
            .flat_map(|scene| design.material_order(scene))
            .collect();
        let plans =
            if design.instances.is_empty() && used.iter().all(|id| sample::slot(id).is_some()) {
                let example: Slots = used
                    .into_iter()
                    .map(|id| {
                        let slot = sample::slot(&id);
                        (id, slot)
                    })
                    .collect();
                vec![example; Printer::ALL.len()]
            } else {
                saved.iter().map(|s| s.slots.clone()).collect()
            };
        let mut h = Self {
            acknowledge_fit: false,
            acknowledge_conversion: false,
            check_action: Some("Check export settings"),
            selected,
            previews,
            dialog: None,
            settings_open: false,
            draft: None,
            rev,
            printer: design.scene.printer,
            design,
            fit,
            slots: Slots::new(),
            plans,
            saved,
        };
        h.restore_slots();
        Ok(h)
    }
    fn slicer(&self) -> Slicer {
        Slicer::for_printer(self.printer)
    }

    pub(super) fn printer(&self) -> Printer {
        self.printer
    }

    pub(super) fn hardware(&self) -> crate::document::PrinterSetups {
        self.design.hardware
    }

    pub(super) fn published(&mut self, receipt: Published) {
        self.saved[receipt.printer.index()] = receipt.recalled;
        if receipt.show_history {
            self.dialog = Some(Dialog::History);
        }
    }

    pub(super) fn set_printer(&mut self, printer: Printer) {
        if self.printer != printer {
            let previous = self.index();
            if self.slicer() == Slicer::BambuStudio {
                self.plans[previous].extend(self.slots.clone());
            }
            self.printer = printer;
            self.acknowledge_fit = false;
            self.acknowledge_conversion = false;
            self.restore_slots();
            self.check_action = Some("Change export printer");
        }
    }

    fn index(&self) -> usize {
        self.printer.index()
    }
    fn numbers(&self) -> Vec<usize> {
        self.selected.iter().copied().collect()
    }

    fn restore_slots(&mut self) {
        let numbers = self.numbers();
        let ids = self.design.selected_materials(&numbers).unwrap_or_default();
        let plan = &self.plans[self.index()];
        self.slots = ids
            .into_iter()
            .map(|id| {
                let slot = if self.slicer() == Slicer::BambuStudio && self.input_count() > 1 {
                    plan.get(&id).copied().flatten()
                } else {
                    None
                };
                (id, slot)
            })
            .collect();
    }

    fn select_plates(&mut self, plates: BTreeSet<usize>) {
        if self.selected != plates {
            self.selected = plates;
            self.restore_slots();
            self.check_action = Some("Select plates for export");
        }
    }

    // A slot can hold one revision, even if a plate using that revision is
    // temporarily hidden. Swaps affect this review's printer plan only.
    fn assign_slot(&mut self, id: &str, slot: Option<u8>) {
        let Some(previous) = self.physical_plan().get(id).copied() else {
            return;
        };
        let index = self.index();
        if slot.is_some() {
            for value in self.plans[index].values_mut() {
                if *value == slot {
                    *value = previous;
                }
            }
        }
        self.plans[index].insert(id.to_owned(), slot);
        self.restore_slots();
        self.check_action = Some("Assign export filament slot");
    }

    fn ordered_revisions(&self) -> Vec<String> {
        let mut seen = BTreeSet::new();
        self.design
            .plates()
            .enumerate()
            .filter(|(i, _)| self.selected.contains(&(i + 1)))
            .flat_map(|(_, scene)| self.design.material_order(scene))
            .filter(|id| seen.insert(id.clone()))
            .collect()
    }

    fn material_parts(&self, material: &str) -> String {
        let mut labels = Vec::new();
        for (i, scene) in self.design.plates().enumerate() {
            let n = i + 1;
            if !self.selected.contains(&n) {
                continue;
            }
            let mut names = Vec::new();
            for p in &scene.parts {
                if let Some(plan) = self.design.colors.get(&p.id) {
                    for (band, key) in plan.profiles.iter().enumerate() {
                        if key == material {
                            names.push(format!("{} · {:?} band {}", p.name, plan.axis, band + 1));
                        }
                    }
                    continue;
                }
                if p.material == material {
                    names.push(p.name.clone());
                }
                if self
                    .design
                    .link(&p.id)
                    .is_some_and(|l| l.members[1] == material)
                {
                    names.push(format!("{} inlay", p.name));
                }
            }
            if !names.is_empty() {
                let extra = names.len().saturating_sub(4);
                names.truncate(4);
                let mut summary = format!("Plate {n} · {}", names.join(", "));
                if extra > 0 {
                    summary.push_str(&format!(" and {extra} more"));
                }
                labels.push(summary);
            }
        }
        labels.join("   /   ")
    }
}

impl App {
    pub(super) fn start_review(&mut self) {
        if self.busy {
            return;
        }
        self.handoff = None;
        self.studio_revision = "HEAD".into();
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Some(cancel.clone());
        self.act("Review current plates in Studio", move |b| {
            Ok(Notice {
                handoff: Some(Handoff::current(b, &cancel)?),
                ..Notice::default()
            })
        });
    }

    pub(super) fn prepare(&mut self, draft: bool) {
        if self.busy {
            return;
        }
        let r = self.studio_revision.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Some(cancel.clone());
        self.act(
            if draft {
                "Prepare draft for Studio"
            } else {
                "Prepare checkpoint for Studio"
            },
            move |b| {
                b.writable()?;
                let rev = if draft {
                    b.project.snapshot(&b.design.bytes()?)?
                } else {
                    b.project.resolve(&r)?
                };
                let mut design = Design::read_supported(&b.project.scene(&rev)?)?;
                if (draft || rev == b.project.head()?) && b.design.plate() <= design.count() {
                    design.select(b.design.plate())?;
                }
                Ok(Notice {
                    handoff: Some(Handoff::new(b, rev, design, &cancel)?),
                    ..Notice::default()
                })
            },
        );
    }

    pub(super) fn studio(&mut self, ui: &mut egui::Ui, v: &View) {
        let Some(h) = &mut self.handoff else {
            self.studio_setup(ui, v);
            return;
        };
        if self.export_target == Some(ExportTarget::Native) {
            self.native_review(ui, v, None);
            return;
        }
        let slicer = h.slicer();
        if let Some(ExportTarget::Slicer(requested) | ExportTarget::Project(requested)) =
            self.export_target
        {
            if requested.portable() {
                self.native_review(ui, v, Some(requested));
                return;
            }
            if requested != slicer {
                ui.heading(format!(
                    "{} cannot open this printer profile",
                    requested.name()
                ));
                ui.label("Select a compatible printer in the header or close this review and choose another export target.");
                return;
            }
        }
        let selected_exe = &self.locations[&slicer].session;
        if let Some(launch) = h.review(ui, v, selected_exe, &self.log) {
            let (rev, draft, numbers, printer, slots) = (
                h.rev.clone(),
                h.draft.clone(),
                h.numbers(),
                h.printer(),
                h.slots.clone(),
            );
            let machine = h.instance().cloned();
            let physical_slots = h.physical_plan();
            let exe = selected_exe.clone();
            let gate = Arc::new(ExportGate::default());
            self.export_gate = Some(gate.clone());
            let trace = self.log.start(if launch {
                "Save 3MF and open Studio"
            } else {
                "Save 3MF"
            });
            let progress = trace.clone();
            self.act(trace, move |b| {
                let rev = Handoff::export_revision(b, rev, draft)?;
                progress.progress(if numbers.len() > 1 {
                    "Exporting multiple plates"
                } else {
                    "Exporting one plate"
                });
                let e = b.write_export(
                    &rev,
                    &numbers,
                    Some(printer),
                    &slots,
                    &b.data.join("exports"),
                    ExportMode::Interactive(&gate),
                )?;
                progress.progress("3MF saved to export history");
                if let Some(m) = &machine {
                    physical::remember(b, m, &physical_slots)
                        .context("3MF saved. The printer plan could not be remembered.")?;
                }
                if launch {
                    progress.progress("Requesting Studio launch");
                    b.launch(&e.id, Path::new(&exe))?;
                }
                Ok(Notice {
                    preserve_handoff: true,
                    completed_export: Some(if launch {
                        ExportTarget::Slicer(slicer)
                    } else {
                        ExportTarget::Project(slicer)
                    }),
                    exported: Some(Published {
                        printer,
                        recalled: match &machine {
                            Some(m) => Recalled::for_instance(b, m),
                            None => Recalled::read(b, printer),
                        }
                        .context("3MF saved. Reopen Studio review to refresh the tray plan.")?,
                        show_history: !launch,
                    }),
                    ..note(if launch {
                        format!("3MF saved · {} launch requested", slicer.name())
                    } else {
                        "3MF saved to export history".into()
                    })
                })
            });
            return;
        }
        if let Some(dialog) = h.dialog {
            self.studio_dialog(ui, v, dialog);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::materials::{example_filaments, Link, Process};

    #[test]
    fn sample_displays_both_plates_and_an_editable_example_plan() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut b = Bench::create(&dir.path().join("Rack"), true, dir.path())?;
        b.finish_spice_sample()?;
        let mut h = Handoff::current(&b, &AtomicBool::new(false))?;
        assert_eq!(h.numbers(), [1, 2]);
        assert_eq!(h.previews[0].len(), 5);
        assert_eq!(h.previews[1].len(), 6);
        let pair = h.ordered_revisions();
        assert_eq!(pair.len(), 2);
        assert_eq!(h.slots[&pair[0]], Some(1));
        assert_eq!(h.slots[&pair[1]], Some(3));
        h.assign_slot(&pair[0], Some(3));
        h.select_plates([2].into_iter().collect());
        assert_eq!(h.slots.len(), 1);
        assert_eq!(h.slots[&pair[0]], Some(3));
        h.select_plates([1, 2].into_iter().collect());
        assert_eq!(h.slots[&pair[1]], Some(1));
        h.design.resolve_plates(&[1, 2], None, &h.slots)?;
        assert!(b.lib.slot_confirmation("A1")?.is_none());
        Ok(())
    }

    #[test]
    fn opening_a_working_draft_does_not_export_or_pin_it() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("Pin");
        let mut b = Bench::create(&root, true, dir.path())?;
        let original = b.project.head()?;
        let mut working = b.design.clone();
        working.wall_speed = 30.;
        b.draft(working)?;
        let review = Handoff::current(&b, &AtomicBool::new(false))?;
        assert!(review.draft.is_some());
        assert_eq!(review.design.wall_speed, 30.);
        assert_eq!(b.project.head()?, original);
        assert!(!root.join(".git/refs/layerwork/snapshots").exists());
        assert!(b.lib.exports(b.project.id())?.is_empty());
        let mut changed = b.design.clone();
        changed.wall_speed = 35.;
        b.draft(changed)?;
        assert!(Handoff::export_revision(&b, review.rev, review.draft).is_err());
        assert!(!root.join(".git/refs/layerwork/snapshots").exists());
        let review = Handoff::current(&b, &AtomicBool::new(false))?;
        let pinned = Handoff::export_revision(&b, review.rev, review.draft)?;
        assert_ne!(pinned, original);
        assert_eq!(b.project.head()?, original);
        assert_eq!(Design::read(&b.project.scene(&pinned)?)?.wall_speed, 35.);
        Ok(())
    }

    #[test]
    fn history_preserves_source_order_for_new_and_legacy_receipts() {
        for (manifest, expected) in [
            (
                r#"{"plate":3, "plates":[3,1], "printer":"A1"}"#,
                "Plates 3, 1 · A1",
            ),
            (r#"{"plate":2,"printer":"PrusaMk4S"}"#, "Plate 2 · MK4S"),
            (r#"{"plate":2}"#, "Plate 2"),
            (r#"{}"#, "Plate 1"),
        ] {
            let entry = Entry::from(layerwork_storage::ExportRecord {
                id: "e".into(),
                revision: "123456789".into(),
                path: PathBuf::from("plate.3mf"),
                state: "validated".into(),
                digest: "".into(),
                manifest: manifest.as_bytes().to_vec(),
            });
            assert!(entry.label.ends_with(expected), "{}", entry.label);
            assert_eq!(
                entry.slicer == Slicer::PrusaSlicer,
                expected.ends_with("MK4S")
            );
        }
    }

    #[test]
    fn recovery_recalls_and_confirms_live_trays_without_mixing_receipts() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let data = dir.path().join("data");
        let backup = dir.path().join("backup");
        let restored = dir.path().join("recovered");
        let original = Bench::create(&dir.path().join("Pin"), true, &data)?;
        let revision = Filament::default().id;
        let plan = |slot| Slots::from([(revision.clone(), Some(slot))]);
        let old = original.export("HEAD", 1, None, &plan(2), dir.path())?;
        original.lib.backup(&original.project, &backup)?;
        original
            .lib
            .save_slot_plan("A1", &serde_json::to_vec(&plan(3))?)?;
        layerwork_storage::restore(&backup, &restored)?;
        let mut copy = Bench::open(&restored.join("project"), &data)?;
        copy.use_shared_materials(&data)?;
        let recalled = Recalled::read(&copy, Printer::A1)?;
        assert!(recalled.legacy);
        assert_eq!(recalled.slots, plan(3));
        copy.export("HEAD", 1, None, &plan(4), dir.path())?;
        assert_eq!(Recalled::read(&original, Printer::A1)?.slots, plan(4));
        assert_eq!(copy.reproduce(&old.id, dir.path())?.digest, old.digest);
        assert_eq!(Recalled::read(&copy, Printer::A1)?.slots, plan(4));
        assert_eq!(
            copy.lib.slot_confirmation("A1")?.unwrap().slots[0].slot,
            Some(2)
        );
        assert_eq!(copy.lib.exports(copy.project.id())?.len(), 3);
        assert_eq!(original.lib.exports(original.project.id())?.len(), 1);
        Ok(())
    }

    #[test]
    fn saved_trays_match_revisions_and_label_every_occurrence_of_a_color() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut b = Bench::create(&dir.path().join("Pins"), true, dir.path())?;
        let [lagoon, honey] = example_filaments();
        let a = b.save_profile(lagoon)?;
        let c = b.save_profile(honey)?;
        let mut draft = b.design.clone();
        b.set_colors(
            &mut draft,
            "pin-3",
            layerwork_domain::Axis::Z,
            &[4., 8.],
            &[a.clone(), c.clone(), a.clone()],
        )?;
        b.draft(draft)?;
        let rev = b.commit("Three bands")?;
        b.lib
            .save_slot_plan("A1", br#"{"not-an-assignment":"legacy"}"#)?;
        let preview = || Handoff::new(&b, rev.clone(), b.design.clone(), &AtomicBool::new(false));
        let h = preview()?;
        assert!(h.saved[0].legacy && h.saved[0].slots.is_empty());
        let slots = Slots::from([(a.clone(), Some(4)), (c.clone(), Some(2))]);
        b.export(&rev, 1, None, &slots, dir.path())?;
        let mut h = preview()?;
        assert_eq!(h.slots, slots);
        let materials = h.design.resolve_materials(&slots)?.materials;
        assert_eq!(materials[0].revision, a);
        assert_eq!(materials[1].revision, c);
        assert!(h.saved[0].confirmed.as_ref().unwrap().0.ends_with('Z'));
        let bands = h.material_parts(&a);
        assert!(
            bands.contains("Z band 1") && bands.contains("Z band 3") && !bands.contains("Z band 2")
        );
        assert!(h.material_parts(&c).contains("Z band 2"));
        h.set_printer(Printer::A1Mini);
        assert_eq!(h.printer(), Printer::A1Mini);
        assert!(h.slots.values().all(Option::is_none));
        h.set_printer(Printer::H2DPro);
        h.assign_slot(&a, Some(1));
        h.set_printer(Printer::P1S);
        assert!(h.slots.values().all(Option::is_none));
        h.assign_slot(&a, Some(3));
        h.set_printer(Printer::H2DPro);
        assert_eq!(h.slots[&a], Some(1));
        for printer in Printer::ALL {
            h.set_printer(printer);
            let mut copy = h.design.clone();
            copy.scene.printer = printer;
            assert_eq!(h.fit[0][h.index()], copy.fit());
            if !matches!(printer, Printer::A1 | Printer::H2DPro | Printer::P1S) {
                assert!(h.slots.values().all(Option::is_none));
            }
        }
        h.set_printer(Printer::P1S);
        assert_eq!(h.slots[&a], Some(3));
        h.set_printer(Printer::A1);
        assert_eq!(h.slots, slots);
        Ok(())
    }

    #[test]
    fn review_shows_all_slots_and_skips_an_empty_active_plate_without_editing_the_design(
    ) -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut b = Bench::create(&dir.path().join("Pin"), true, dir.path())?;
        let [a, c] = example_filaments();
        let body = b.save_profile(a)?;
        let inlay = b.save_profile(c)?;
        let link = b.save_link(Link {
            members: [body.clone(), inlay.clone()],
            process: b.save_process(Process::default())?,
            rationale: "Shoulder ring".into(),
            confirmed: true,
            ..Link::default()
        })?;
        b.assign(0, &body)?;
        b.accept(b.link_preview(&link.id, 0, true, false)?)?;
        let mut design = b.design.clone();
        design.add_plate()?;
        let bytes = design.bytes()?;
        let mut h = Handoff::new(&b, b.project.head()?, design, &AtomicBool::new(false))?;
        assert_eq!(h.numbers(), [1, 2]);
        assert_eq!(h.previews.len(), 3);
        assert_eq!(h.previews[1].len(), 1);
        assert!(h.previews[2].is_empty());
        assert_eq!(h.slots.len(), 2);
        assert!(h.material_parts(&body).contains("Plate 1"));
        assert!(h.material_parts(&body).contains("Plate 2"));
        assert!(h.material_parts(&inlay).contains("inlay"));
        let plans = h
            .design
            .resolve_plates(&h.numbers(), Some(Printer::A1), &h.slots)?;
        assert!(plans
            .iter()
            .flat_map(|p| &p.warnings)
            .any(|w| w.contains("unassigned")));
        h.slots = Slots::from([(body, Some(1)), (inlay, Some(3))]);
        assert_eq!(
            h.design
                .resolve_plates(&h.numbers(), Some(Printer::A1), &h.slots)?
                .len(),
            2
        );
        let body = link.members[0].clone();
        let inlay = link.members[1].clone();
        h.assign_slot(&body, Some(1));
        h.assign_slot(&inlay, Some(3));
        h.select_plates([1].into_iter().collect());
        assert_eq!(h.slots.len(), 1);
        h.assign_slot(&body, Some(3));
        h.select_plates([1, 2].into_iter().collect());
        assert_eq!(h.slots[&body], Some(3));
        assert_eq!(h.slots[&inlay], Some(1));
        assert!(b.lib.slot_confirmation("A1")?.is_none());
        assert_eq!(h.design.bytes()?, bytes);
        Ok(())
    }
}
