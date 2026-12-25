//! A spool belongs to a filament identity. Exactly one active revision per
//! available spool is offered as a new color, even when two hex codes match.
use super::*;
use layerwork_storage::FilamentStock;
use std::collections::BTreeSet;

pub(super) struct Shelf {
    pub spools: BTreeMap<String, FilamentStock>,
    // Always show a representative in Inventory, even for spools whose
    // individual revisions were all archived.
    representatives: BTreeSet<String>,
    eligible: BTreeSet<String>,
}

impl Shelf {
    pub(super) fn read(b: &Bench, revisions: &[ProfileRecord]) -> Result<Self> {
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
    pub(super) fn status(&self, row: &ProfileRecord) -> &'static str {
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

impl Stock {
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
    pub drafts: BTreeMap<String, FilamentStock>,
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

fn spool_card(
    ui: &mut egui::Ui,
    stock: &Stock,
    row: &ProfileRecord,
    draft: &mut FilamentStock,
) -> bool {
    let profile = &stock.profiles[&row.id];
    let stored = &stock.shelf.spools[&row.filament_id];
    ui.horizontal_wrapped(|ui| {
        swatch(ui, profile);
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
        } else if stored.is_available() {
            ui.colored_label(TEAL, "In stock");
        } else {
            ui.weak("Out of stock");
        }
    });
    if row.archived {
        ui.label("Unarchive a revision in Library to make its color selectable.");
    }
    ui.horizontal_wrapped(|ui| {
        ui.add_enabled(
            !draft.archived,
            egui::Checkbox::new(&mut draft.available, "In stock"),
        );
        ui.checkbox(&mut draft.archived, "Archive spool");
        ui.label("Spool label");
        let width = ui.max_rect().width().clamp(120., 260.);
        ui.add(
            egui::TextEdit::singleline(&mut draft.spool_label)
                .id(egui::Id::new(("spool-label", &row.filament_id)))
                .desired_width(width)
                .hint_text("Optional · shelf or spool name")
                .char_limit(120),
        );
    });
    if draft.archived {
        ui.weak("Archiving hides every revision of this spool from the palette. Availability is remembered.");
    }
    ui.horizontal_wrapped(|ui| {
        let changed = draft != stored;
        let save = ui
            .add_enabled(changed, egui::Button::new("Save stock"))
            .clicked();
        if changed && ui.button("Reset").clicked() {
            *draft = stored.clone();
        }
        save
    })
    .inner
}

impl App {
    pub(super) fn inventory_ui(&mut self, ui: &mut egui::Ui, v: &View) {
        let stock = &v.stock;
        let part = v.design.scene.parts.get(self.selected);
        ui.heading("Available colors");
        if stock.shelf.eligible.is_empty() {
            ui.label("Mark a spool in stock and save it to add a color here.");
        } else if v.readonly {
            ui.label("This project is read-only. You can still manage your spools.");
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
                if chip(ui, f, spool, part.is_some() && !v.readonly) {
                    let id = f.id.clone();
                    let i = self.selected;
                    self.act(move |b| {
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
        ui.heading("Spools");
        ui.label("Stock and labels apply to every revision of the same filament. Saved designs keep their original settings.");
        let state = &mut self.filaments.inventory;
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut state.filter)
                    .hint_text("Name, color or label")
                    .desired_width(235.),
            );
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
                    let mut draft = state
                        .drafts
                        .remove(&row.filament_id)
                        .unwrap_or_else(|| spool.clone());
                    ui.push_id(&row.filament_id, |ui| {
                        card(ui, ui.available_width(), |ui| {
                            if spool_card(ui, stock, row, &mut draft) {
                                save = Some(draft.clone());
                            }
                        });
                    });
                    if draft != *spool {
                        state.drafts.insert(row.filament_id.clone(), draft);
                    }
                }
            });
        }
        if let Some(spool) = save {
            self.act(move |b| {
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
        let mut spool = stock.palette().next().unwrap().1.clone();
        spool.spool_label = "Upper shelf · Δ".into();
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
