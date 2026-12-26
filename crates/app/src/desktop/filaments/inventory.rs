//! A spool belongs to a filament identity. Exactly one active revision per
//! available spool is offered as a new color, even when two hex codes match.
use super::*;
pub(super) use crate::colors::Shelf;
use layerwork_storage::FilamentStock;

impl Stock {
    /// Imported parts still need their original default material for rendering
    /// and export. Remove only the untouched placeholder from the editor's
    /// revision list. The full lookup map and backup data stay intact.
    pub(super) fn hide_unused_placeholder(&mut self) {
        let seed = Filament::legacy_placeholder();
        let id = &seed.id;
        if self.profile(id) != Some(&seed)
            || !self
                .shelf
                .spools
                .get(id)
                .is_some_and(|s| !s.available && !s.archived && s.spool_label.is_empty())
            || self
                .revisions
                .iter()
                .any(|r| &r.filament_id == id && &r.id != id)
            || self.links.iter().any(|l| l.members.contains(id))
            || self
                .trays
                .values()
                .any(|plan| plan.as_ref().is_ok_and(|plan| plan.contains(id)))
            || self
                .tests
                .iter()
                .any(|t| t.test.profile_id.as_ref() == Some(id))
        {
            return;
        }
        self.revisions
            .retain(|r| &r.id != id || &r.filament_id != id || r.parent.is_some() || r.archived);
    }

    pub(in crate::desktop) fn is_available(&self, revision_id: &str) -> bool {
        self.shelf.eligible.contains(revision_id)
    }
    fn visible_spools(&self, state: &State) -> Vec<&ProfileRecord> {
        let filter = state.filter.trim().to_lowercase();
        self.revisions
            .iter()
            .filter(|row| {
                let spool = &self.shelf.spools[&row.filament_id];
                if !self.shelf.representatives.contains(&row.id)
                    || (spool.archived && !state.include_archived)
                {
                    return false;
                }
                let f = &self.profiles[&row.id];
                filter.is_empty()
                    || [&f.name, &f.color, &f.family, &spool.spool_label]
                        .into_iter()
                        .any(|s| s.to_lowercase().contains(&filter))
            })
            .collect()
    }
    pub(in crate::desktop) fn palette(&self) -> impl Iterator<Item = (&Filament, &FilamentStock)> {
        self.revisions
            .iter()
            .filter(|r| self.is_available(&r.id))
            .map(|r| (&self.profiles[&r.id], &self.shelf.spools[&r.filament_id]))
    }
}

#[derive(Default)]
pub(super) struct State {
    pub drafts: BTreeMap<String, String>,
    include_archived: bool,
    filter: String,
}

fn chip(ui: &mut egui::Ui, f: &Filament, spool: &FilamentStock, interactive: bool) -> bool {
    let color = Color32::from_hex(&f.color).unwrap_or(Color32::GRAY);
    let label = if spool.spool_label.trim().is_empty() {
        &f.name
    } else {
        &spool.spool_label
    };
    let mut caption = label.chars().take(22).collect::<String>();
    if caption.len() < label.len() {
        caption.push('…');
    }
    // Choose the higher-contrast foreground in linear light.
    let rgb = egui::Rgba::from(color);
    let luminance = 0.2126 * rgb.r() + 0.7152 * rgb.g() + 0.0722 * rgb.b();
    let ink = if luminance > 0.179 {
        Color32::BLACK
    } else {
        Color32::WHITE
    };
    let title = RichText::new(format!("{caption}\n{} · {}", f.color, short(&f.id))).color(ink);
    let sense = if interactive {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    ui.add(
        egui::Button::new(title)
            .fill(color)
            .stroke(egui::Stroke::new(1., Color32::from_black_alpha(60)))
            .sense(sense)
            .min_size(egui::vec2(118., 48.)),
    )
    .on_hover_text(format!(
        "{} · {} · {}\n{}",
        f.name, f.family, f.color, spool.spool_label
    ))
    .clicked()
}

enum Change {
    Label(String),
    Archive,
    Restore,
}

impl Change {
    fn apply(self, spool: &mut FilamentStock) {
        match self {
            Self::Label(label) => spool.spool_label = label,
            Self::Archive => spool.archived = true,
            Self::Restore => {
                // Older and imported spools can be unavailable without
                // being archived. Only an explicit restore brings them back.
                spool.archived = false;
                spool.available = true;
            }
        }
    }
}

fn spool_card(
    ui: &mut egui::Ui,
    stock: &Stock,
    row: &ProfileRecord,
    label: &mut String,
) -> Option<Change> {
    let profile = &stock.profiles[&row.id];
    let stored = &stock.shelf.spools[&row.filament_id];
    ui.horizontal_wrapped(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(34., 48.), egui::Sense::hover());
        spool::paint(
            ui,
            rect,
            Color32::from_hex(&profile.color).unwrap_or(Color32::GRAY),
        );
        ui.strong(&profile.name);
        ui.label(format!(
            "{} · {} · {}",
            profile.family,
            profile.color,
            short(&row.id)
        ));
        if stored.archived {
            ui.weak("Spool archived");
        } else if row.archived {
            ui.weak("No active revision");
        } else if !stored.available {
            ui.weak("Off the shelf");
        }
    });
    if row.archived {
        ui.label("Unarchive a revision in Profile revisions to make this color selectable.");
    }
    ui.horizontal_wrapped(|ui| {
        ui.label("Spool label");
        let width = ui.max_rect().width().clamp(120., 260.);
        ui.add(
            line(label, width)
                .id(egui::Id::new(("spool-label", &row.filament_id)))
                .hint_text("Optional · shelf or spool name")
                .char_limit(120),
        );
    });
    ui.horizontal_wrapped(|ui| {
        if *label != stored.spool_label {
            if ui.button("Save label").clicked() {
                return Some(Change::Label(label.clone()));
            }
            if ui.button("Reset").clicked() {
                label.clone_from(&stored.spool_label);
            }
        } else {
            if !stored.is_available() && ui.button("Restore spool").clicked() {
                return Some(Change::Restore);
            }
            if !stored.archived && ui.button("Archive spool").clicked() {
                return Some(Change::Archive);
            }
        }
        None
    })
    .inner
}

impl App {
    pub(super) fn inventory_ui(&mut self, ui: &mut egui::Ui, v: &LibraryView<'_>) {
        let stock = v.stock;
        let part = v.part(self.selected);
        ui.heading("Available colors");
        if stock.shelf.eligible.is_empty() {
            ui.label("Add a filament or restore a spool below to use its color.");
        } else if v.design.is_none() {
            ui.label("Your spools are available in every project.");
        } else if let Some(p) = part {
            ui.label(format!(
                "Choose a color to assign it to {}. This replaces all color regions on the part.",
                p.name
            ));
        } else {
            ui.label("Select a part in Models to use a color.");
        }
        ui.horizontal_wrapped(|ui| {
            for (f, spool) in stock.palette() {
                if chip(ui, f, spool, part.is_some()) {
                    let id = f.id.clone();
                    let i = self.selected;
                    self.act("Assign spool to part", move |b| {
                        b.assign(i, &id)?;
                        Ok(Notice {
                            destination: Some(Panel::Model),
                            ..note("Spool color assigned to the selected part")
                        })
                    });
                }
            }
        });
        ui.separator();
        self.tray_editor(ui, v);
        ui.separator();
        ui.heading("Spools");
        ui.label("Labels and archiving apply to the whole spool. Saved designs keep their original settings.");
        let state = &mut self.filaments.inventory;
        ui.horizontal_wrapped(|ui| {
            ui.add(line(&mut state.filter, 235.).hint_text("Name, color or label"));
            ui.checkbox(&mut state.include_archived, "Show archived spools");
        });
        let visible = stock.visible_spools(state);
        if visible.is_empty() {
            ui.label("No matching spools. Check the filter, show archived spools or add a profile in Library.");
        }
        let mut save = None;
        let columns = if ui.available_width() >= 820. { 2 } else { 1 };
        for group in visible.chunks(columns) {
            ui.columns(columns, |cols| {
                for (ui, row) in cols.iter_mut().zip(group) {
                    let spool = &stock.shelf.spools[&row.filament_id];
                    let mut label = state
                        .drafts
                        .remove(&row.filament_id)
                        .unwrap_or_else(|| spool.spool_label.clone());
                    ui.push_id(&row.filament_id, |ui| {
                        card(ui, ui.available_width(), |ui| {
                            if let Some(change) = spool_card(ui, stock, row, &mut label) {
                                save = Some((row.filament_id.clone(), change));
                            }
                        });
                    });
                    if label != spool.spool_label {
                        state.drafts.insert(row.filament_id.clone(), label);
                    }
                }
            });
        }
        if let Some((id, change)) = save {
            self.library_job("Save inventory changes", move |b| {
                let mut spool = b.lib.stock(&id)?;
                change.apply(&mut spool);
                b.lib.save_stock(&spool)?;
                Ok(Notice {
                    saved: Some(Saved::Stock(spool.filament_id)),
                    ..note("Spool inventory updated")
                })
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_untouched_seed_is_hidden_and_saved_colors_still_resolve() -> Result<()> {
        let root = tempfile::tempdir()?;
        let data = root.path();
        let lib = crate::materials::open_library(data)?;
        let materials = MaterialStore { lib: &lib };
        let seed = Filament::legacy_placeholder();
        assert!(lib.profile_records()?.is_empty());
        lib.save_profile(&seed.id, &serde_json::to_vec(&seed)?)?;
        let before = lib.profile_records()?;
        let inventory = Stock::load(materials)?;
        assert!(inventory.visible_spools(&State::default()).is_empty());
        assert!(inventory.revisions.is_empty());
        assert_eq!(inventory.profile(&seed.id), Some(&seed));
        assert_eq!(lib.profile_records()?, before);

        // User-created copies have their own identity, even with the exact
        // same name, settings and color as a previous demonstration spool.
        let handmade = materials.save_profile(seed.clone())?;
        let [a, b] = example_filaments();
        let pair = [materials.save_profile(a)?, materials.save_profile(b)?];
        let inventory = Stock::load(materials)?;
        assert_eq!(inventory.revisions.len(), 3);
        for id in [&handmade, &pair[0], &pair[1]] {
            assert!(inventory.revisions.iter().any(|r| &r.id == id));
        }
        let mut stock = lib.stock(&seed.id)?;
        stock.spool_label = "Top shelf".into();
        lib.save_stock(&stock)?;
        assert_eq!(
            Stock::load(materials)?.stock_label(&seed.id),
            Some("Top shelf")
        );
        stock.spool_label.clear();
        stock.available = true;
        lib.save_stock(&stock)?;
        assert!(Stock::load(materials)?.palette().any(|(f, _)| f == &seed));

        stock.available = false;
        lib.save_stock(&stock)?;
        let current = Stock::load(materials)?;
        assert!(current.revisions.iter().any(|r| r.id == seed.id));
        assert!(!current.is_available(&seed.id));
        let revision = materials.save_revision(
            Filament {
                name: "My spool".into(),
                ..seed.clone()
            },
            Some(&seed.id),
            &[],
        )?;
        let reopened = crate::materials::open_library(data)?;
        let inventory = Stock::load(MaterialStore { lib: &reopened })?;
        assert!(inventory.revisions.iter().any(|r| r.id == seed.id));
        assert!(inventory
            .revisions
            .iter()
            .any(|r| r.id == revision && r.parent.as_ref() == Some(&seed.id)));
        Ok(())
    }

    #[test]
    fn loaded_spools_remain_visible_when_unloaded_or_unavailable() -> Result<()> {
        use layerwork_storage::{PrinterRevision, SlotAssignment};
        for slot in [None, Some(2)] {
            let root = tempfile::tempdir()?;
            let lib = crate::materials::open_library(root.path())?;
            let seed = Filament::legacy_placeholder();
            lib.save_profile(&seed.id, &serde_json::to_vec(&seed)?)?;
            assert!(Stock::load(MaterialStore { lib: &lib })?
                .revisions
                .is_empty());
            lib.confirm_slots(
                &PrinterRevision::nominal("A1")?.revision_id,
                &[SlotAssignment {
                    profile_revision_id: seed.id.clone(),
                    slot,
                    color: seed.color.clone(),
                }],
            )?;
            let stock = Stock::load(MaterialStore { lib: &lib })?;
            assert!(stock.revisions.iter().any(|row| row.id == seed.id));
            assert!(!stock.is_available(&seed.id));
            lib.save_slot_plan("A1", b"{}")?;
            drop(lib);
            let lib = crate::materials::open_library(root.path())?;
            let stock = Stock::load(MaterialStore { lib: &lib })?;
            assert!(stock.revisions.iter().any(|row| row.id == seed.id));
            assert!(!stock.is_available(&seed.id));
        }
        Ok(())
    }

    #[test]
    fn palette_uses_latest_active_revision_per_spool_even_if_colors_match() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let b = Bench::create(&tmp.path().join("rack"), true, tmp.path())?;
        // The built-in example becomes physical stock only after confirmation.
        assert_eq!(Stock::read(&b)?.palette().count(), 0);
        let [body, silk] = example_filaments();
        let first = b.save_profile(body.clone())?;
        let other = b.save_profile(silk.clone())?;
        let current = b.save_revision(
            Filament {
                color: silk.color,
                ..body
            },
            Some(&first),
            &[],
        )?;
        let stock = Stock::read(&b)?;
        assert!(!stock.is_available(&first));
        let colors = stock.palette().collect::<Vec<_>>();
        assert_eq!(colors.len(), 2);
        assert_eq!(colors[0].0.id, current);
        assert_eq!(colors[1].0.id, other);
        assert_eq!(colors[0].0.color, colors[1].0.color);
        assert_ne!(colors[0].1.filament_id, colors[1].1.filament_id);

        b.lib.set_profile_archived(&current, true)?;
        let stock = Stock::read(&b)?;
        assert!(stock.is_available(&first));
        assert!(!stock.is_available(&current));
        assert!(stock.is_available(&other));
        b.lib.set_profile_archived(&first, true)?;
        let stock = Stock::read(&b)?;
        assert_eq!(stock.palette().count(), 1);
        assert!(stock.shelf.representatives.contains(&current));
        assert!(!stock.shelf.representatives.contains(&first));
        b.lib.set_profile_archived(&current, false)?;
        assert!(Stock::read(&b)?.is_available(&current));
        Ok(())
    }

    #[test]
    fn restocking_and_archiving_preserve_labels_and_project_state() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let b = Bench::create(&tmp.path().join("rack"), true, tmp.path())?;
        let original = b.design.bytes()?;
        let head = b.project.head()?;
        let revision = b.save_profile(example_filaments()[0].clone())?;
        let stock = Stock::read(&b)?;
        assert_eq!(stock.stock_label(&revision), None);
        assert_eq!(stock.stock_label("unknown"), None);
        assert_eq!(stock.profile("unknown"), None);
        let mut spool = stock.palette().next().unwrap().1.clone();
        spool.spool_label = " Upper shelf · Δ ".into();
        for (available, archived, visible) in [
            (false, false, false),
            (false, true, false),
            (true, true, false),
            (true, false, true),
        ] {
            spool.available = available;
            spool.archived = archived;
            b.lib.save_stock(&spool)?;
            let stock = Stock::read(&b)?;
            assert_eq!(stock.profile(&revision).unwrap().id, revision);
            assert_eq!(stock.stock_label(&revision), Some("Upper shelf · Δ"));
            assert_eq!(stock.is_available(&revision), visible);
            let mut state = State {
                filter: "SHELF".into(),
                ..Default::default()
            };
            assert_eq!(stock.visible_spools(&state).is_empty(), archived);
            state.include_archived = true;
            assert_eq!(stock.visible_spools(&state).len(), 1);
            assert_eq!(stock.shelf.spools[&spool.filament_id], spool);
            assert!(stock.shelf.representatives.contains(&revision));
        }
        let state = State {
            filter: "  δ ".into(),
            ..Default::default()
        };
        let refreshed = Stock::read(&b)?;
        assert_eq!(refreshed.visible_spools(&state)[0].id, revision);
        assert_eq!(refreshed.palette().next().unwrap().1, &spool);
        assert_eq!(b.design.bytes()?, original);
        assert_eq!(b.project.head()?, head);
        assert!(b.project.draft()?.is_none());
        Ok(())
    }
}
