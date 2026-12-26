use super::*;

// Collapsing into one control is safe only if editing it means the same
// thing for both layers of both spools. Always show asymmetric evidence.
fn same_bed(link: &Link, pair: [&Filament; 2]) -> bool {
    link.first_bed == link.bed
        && pair.iter().all(|f| {
            let claims = f.properties().claims;
            claims.first_bed == claims.bed
        })
}

fn on_file<'a>(stock: &'a Stock, link: &Link) -> Option<&'a Link> {
    stock.links().iter().find(|saved| {
        saved.id == link.id
            && saved.members == link.members
            && saved.printer == link.printer
            && saved.first_bed == link.first_bed
            && saved.bed == link.bed
            && saved.process == link.process
            && saved.rationale == link.rationale
    })
}

impl App {
    pub(in crate::desktop::filaments::library) fn link_ui(
        &mut self,
        ui: &mut Ui,
        v: &LibraryView<'_>,
    ) {
        let w = ui.available_width();
        if w >= 1060. {
            ui.add_space(9.);
            ui.horizontal_top(|ui| {
                let panel = (w * 0.245).min(345.);
                ui.allocate_ui_with_layout(vec2(panel, 0.), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(panel);
                    self.link_sidebar(ui, v);
                });
                ui.add_space(8.);
                ui.separator();
                ui.add_space(8.);
                ui.vertical(|ui| self.link_form(ui, v, true));
            });
        } else {
            ui.collapsing("Saved links", |ui| self.saved_cards(ui, v));
            self.link_form(ui, v, false);
        }
    }

    fn link_sidebar(&mut self, ui: &mut Ui, v: &LibraryView<'_>) {
        let w = ui.available_width();
        ui.horizontal(|ui| {
            if skin::action(ui, "", "arrow-left", 44., 44., false)
                .on_hover_text("Back to shelf")
                .clicked()
            {
                self.filaments.tab = Tab::Library;
            }
            ui.label(skin::strong("Filaments", 29.));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if skin::action(ui, "", "plus", 46., 46., false)
                    .on_hover_text("New linked profile")
                    .clicked()
                {
                    self.filaments.start_link("", v.printer, v.process());
                }
            });
        });
        let editor = &mut self.filaments;
        ui.add_space(7.);
        search(ui, &mut editor.link_filter, w);
        ui.add_space(8.);
        ui.label(skin::strong("My filaments", 24.));
        ui.horizontal_wrapped(|ui| {
            ui.label("Choose");
            ui.selectable_value(&mut editor.link_target, 0, "Body");
            ui.selectable_value(&mut editor.link_target, 1, "Inlay");
        });
        let b = Browser {
            query: editor.link_filter.clone(),
            order: Sort::Name,
            ..Default::default()
        };
        let mut visible = b.visible(v.stock);
        visible.sort_by_key(|f| {
            editor
                .link
                .members
                .iter()
                .position(|id| id == &f.id)
                .unwrap_or(2)
        });
        if visible.is_empty() {
            ui.label("No matching spools.");
        }
        egui::ScrollArea::vertical()
            .id_salt("link-spools")
            .min_scrolled_height(334.)
            .max_height(334.)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for f in visible {
                    let (r, _) = ui.allocate_exact_size(vec2(w, 76.), Sense::hover());
                    let action = hit(ui, (&f.id, "source"), r, &f.name);
                    let chosen = editor.link.members[editor.link_target] == f.id;
                    if chosen || action.hovered() || action.has_focus() {
                        ui.painter().rect_filled(
                            r,
                            8.,
                            if chosen { skin::SELECTED } else { skin::HOVER },
                        );
                    }
                    spool::paint(ui, rect(r, 12., 6., 45., 64.), color(f));
                    text(
                        ui,
                        rect(r, 74., 7., w - 113., 33.),
                        Align::Min,
                        product(f),
                        skin::bold(20.),
                        skin::INK,
                    );
                    text(
                        ui,
                        rect(r, 74., 40., w - 113., 27.),
                        Align::Min,
                        v.stock.stock_label(&f.id).unwrap_or_else(|| shade(f)),
                        skin::regular(17.),
                        skin::MUTED,
                    );
                    skin::paint_icon(
                        ui,
                        r.right_center() - vec2(17., 0.),
                        "chevron-right",
                        22.,
                        skin::MUTED,
                    );
                    if action.clicked() {
                        let target = editor.link_target;
                        if editor.link.members[1 - target] == f.id {
                            editor.link.members.swap(0, 1);
                        } else {
                            editor.link.members[target].clone_from(&f.id);
                        }
                        editor.link.confirmed = false;
                        editor.link_target = 1 - target;
                    }
                }
            });
        ui.separator();
        ui.label(skin::strong("Linked profiles", 24.));
        self.saved_cards(ui, v);
        ui.add_space(18.);
        ui.horizontal(|ui| {
            if skin::action(ui, "Scan", "camera", w - 60., 48., false).clicked() {
                self.start_library_scan();
            }
            self.tools_menu(ui, v);
        });
    }

    fn saved_cards(&mut self, ui: &mut Ui, v: &LibraryView<'_>) {
        if v.stock.links().is_empty() {
            ui.label("No saved links yet.");
        }
        for l in v.stock.links() {
            let Ok(pair) = l.sources(&v.stock.profiles) else {
                continue;
            };
            let name = pair_name(pair);
            let w = ui.available_width();
            let (r, _) = ui.allocate_exact_size(vec2(w, 56.), Sense::hover());
            let action = hit(ui, (&l.id, "choose"), r, &name);
            let active = l.id == self.filaments.link.id;
            if action.hovered() || action.has_focus() || active {
                ui.painter()
                    .rect_filled(r, 9., if active { skin::SELECTED } else { skin::HOVER });
            }
            pair_dots(ui, rect(r, 8., 0., 48., r.height()), pair, 10.);
            text(
                ui,
                rect(r, 58., 0., w - 94., r.height()),
                Align::Min,
                &name,
                skin::bold(20.),
                skin::INK,
            );
            skin::paint_icon(
                ui,
                r.right_center() - vec2(15., 0.),
                "chevron-right",
                21.,
                skin::MUTED,
            );
            if action.clicked() {
                self.filaments.edit_link(l);
            }
            action.on_hover_text(format!(
                "{} · {} · {}",
                l.process.name,
                printer_name(&l.printer),
                short(&l.id)
            ));
        }
    }
}

impl App {
    fn link_form(&mut self, ui: &mut Ui, v: &LibraryView<'_>, sidebar: bool) {
        let width = ui.available_width();
        let pin = v.design.and_then(|d| SelectedPin::get(d, self.selected));
        let e = &mut self.filaments;
        let l = &mut e.link;
        let before = l.clone();
        if !sidebar {
            if width > 700. {
                ui.columns(2, |c| {
                    v.stock.choose(&mut c[0], "Pin body", &mut l.members[0]);
                    v.stock
                        .choose(&mut c[1], SelectedPin::role(pin), &mut l.members[1]);
                });
            } else {
                v.stock.choose(ui, "Pin body", &mut l.members[0]);
                v.stock
                    .choose(ui, SelectedPin::role(pin), &mut l.members[1]);
            }
            if ui.button("New link").clicked() {
                self.filaments.start_link("", v.printer, v.process());
                return;
            }
        }
        let Ok(pair) = l.sources(&v.stock.profiles) else {
            let missing = if l.members[0].is_empty() {
                "Choose a body filament"
            } else {
                "Choose a different inlay filament"
            };
            ui.label(skin::strong(missing, 27.));
            ui.label("Choose two different spools. The first forms the pin and the second fills its 0.6 mm inlay.");
            if let Some(f) = v.stock.profile(&l.members[0]) {
                let (r, _) = ui.allocate_exact_size(vec2(width, 200.), Sense::hover());
                spool::paint(
                    ui,
                    Rect::from_center_size(r.center(), vec2(175., 192.)),
                    color(f),
                );
                ui.label(skin::strong(format!("Pin body · {}", f.name), 22.));
            }
            return;
        };
        if l != &before {
            l.confirmed = false;
        }
        if sidebar {
            ui.add_space(8.);
        }
        ui.label(skin::strong(
            pair_name(pair),
            if width > 650. { 43. } else { 26. },
        ));
        if width >= 785. {
            ui.add_space(15.);
            let (r, _) = ui.allocate_exact_size(vec2(width, 292.), Sense::hover());
            compare(ui, rect(r, 0., 18., width * 0.68, 254.), pair, true, pin);
            e.browser
                .links
                .preview(ui, rect(r, width * 0.7, -10., width * 0.3, 305.), pin, pair);
        } else {
            let (r, _) = ui.allocate_exact_size(vec2(width, 223.), Sense::hover());
            compare(ui, r, pair, true, pin);
            let (r, _) = ui.allocate_exact_size(vec2(width, 174.), Sense::hover());
            e.browser.links.preview(ui, r, pin, pair);
        }
        let same = same_bed(l, pair);
        if !same {
            e.separate_bed = true;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(skin::strong("Shared settings", 28.));
            ui.add_enabled_ui(same, |ui| {
                skin::checkbox(ui, &mut e.separate_bed, "Separate first layer")
            })
            .inner
            .on_disabled_hover_text("Bed temperatures or printed ranges differ between layers.");
        });
        let unified = !e.separate_bed;
        let settings = egui::Frame::new()
            .corner_radius(9.)
            .inner_margin(12)
            .stroke(Stroke::new(1.2, skin::LINE));
        settings.show(ui, |ui| {
            ui.set_width(ui.available_width());
            for first in [true, false] {
                if unified && first {
                    continue;
                }
                let decision = l.ranges(&v.stock.profiles, first, None);
                let (label, selected) = if unified {
                    ("Bed", &mut l.bed)
                } else if first {
                    ("First bed", &mut l.first_bed)
                } else {
                    ("Later bed", &mut l.bed)
                };
                ui.horizontal_wrapped(|ui| {
                    setting(ui, label, selected, "°C");
                    match decision {
                        Ok(BedDecision::Propose { overlap, celsius }) => {
                            let inside =
                                (overlap.min..=overlap.max).contains(&f64::from(*selected));
                            ui.label(
                                RichText::new(format!(
                                    "Shared range · {}–{} °C",
                                    overlap.min, overlap.max
                                ))
                                .color(if inside {
                                    skin::GREEN
                                } else {
                                    Color32::DARK_RED
                                }),
                            );
                            if f64::from(*selected) != celsius.ceil()
                                && ui.button(format!("Use {} °C", celsius.ceil())).clicked()
                            {
                                *selected = celsius.ceil() as u16;
                            }
                        }
                        Ok(_) => {
                            ui.label("Unknown overlap. Review both printed ranges.");
                        }
                        Err(err) => {
                            ui.colored_label(Color32::DARK_RED, err.to_string());
                        }
                    }
                });
                ui.separator();
            }
            if unified {
                l.first_bed = l.bed;
            }
            ui.horizontal_wrapped(|ui| {
                setting(ui, "Outer wall", &mut l.process.outer_mm_s, "mm/s");
                let limit = l
                    .limit(&v.stock.profiles)
                    .ok()
                    .flatten()
                    .map_or_else(|| "Unknown".to_owned(), |n| format!("{n} mm/s"));
                ui.label(RichText::new(format!("Lowest limit · {limit}")).color(skin::MUTED));
            });
        });
        if width < 630. {
            v.stock
                .choose_process(ui, &mut l.process, v.hardware.get(l.printer));
            printer_picker(ui, &mut l.printer);
        } else {
            ui.horizontal(|ui| {
                v.stock
                    .choose_process(ui, &mut l.process, v.hardware.get(l.printer));
                printer_picker(ui, &mut l.printer);
            });
        }
        let hardware = v.hardware.get(l.printer);
        let compatible = l.process.validate_for(hardware).and_then(|()| {
            pair.iter()
                .try_for_each(|f| f.check_print_speeds(&l.process))
        });
        let new_process = !v.stock.processes.contains(&l.process);
        let mut save_process = None;
        if let Err(err) = &compatible {
            ui.colored_label(ui.visuals().warn_fg_color, err.to_string());
        } else if new_process {
            ui.label("Save this process revision before saving the link.");
            if ui.button("Save process revision").clicked() {
                save_process = Some(l.process.clone());
            }
        }
        let active = l.members.iter().all(|id| v.stock.is_available(id));
        if !active {
            ui.label("Restore the spools in Inventory or choose current revisions.");
        }
        if width >= 620. {
            ui.horizontal(|ui| {
                ui.label("Reason for combining");
                ui.add(line(&mut l.rationale, ui.available_width()));
            });
        } else {
            field(ui, "Reason for combining these materials", &mut l.rationale);
        }
        if before != *l {
            l.confirmed = false;
        }
        if let Some(saved) = on_file(v.stock, l) {
            self.link_controls(ui, v, saved);
            return;
        }
        skin::checkbox(
            ui,
            &mut l.confirmed,
            "I reviewed both nozzle values, the shared bed and process",
        );
        let validation = l.validate(&v.stock.profiles);
        if l.confirmed {
            if let Err(err) = &validation {
                ui.colored_label(Color32::DARK_RED, err.to_string());
            }
        }
        let can_save = active && validation.is_ok() && compatible.is_ok() && !new_process;
        let button = |ui: &mut Ui| {
            ui.add_enabled_ui(can_save, |ui| {
                skin::action(ui, "Save linked profile", "", 260., 52., true)
            })
            .inner
            .clicked()
        };
        let save = ui
            .with_layout(Layout::right_to_left(Align::Center), button)
            .inner;
        if let Some(process) = save_process {
            self.save_process_revision(process, hardware);
        } else if save {
            let link = l.clone();
            self.library_job("Save filament link", move |b| save_link(b, link, hardware));
        }
    }
}

fn setting<T: egui::emath::Numeric>(ui: &mut Ui, label: &str, value: &mut T, unit: &str) {
    let w = ui.available_width();
    ui.allocate_ui_with_layout(
        vec2((w * 0.22).clamp(99., 185.), 44.),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.set_min_width((w * 0.22).clamp(99., 185.));
            ui.label(skin::strong(label, if w < 410. { 17. } else { 21. }));
        },
    );
    ui.add_sized(
        [if w > 420. { 114. } else { 74. }, 43.],
        egui::DragValue::new(value).speed(if T::INTEGRAL { 1. } else { 0.1 }),
    );
    ui.label(unit);
}

fn save_link(b: MaterialStore<'_>, link: Link, hardware: Hardware) -> Result<Notice> {
    let current = Stock::load(b)?;
    anyhow::ensure!(
        link.members.iter().all(|id| current.is_available(id)),
        "The selected stock changed. Choose current revisions."
    );
    Ok(Notice {
        saved: Some(Saved::Link(b.save_link(link, hardware)?)),
        ..note("Linked profile saved.")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_and_legacy_observations_require_saved_processes_for_this_hardware() -> Result<()> {
        let home = tempfile::tempdir()?;
        let b = Bench::create(&home.path().join("small-nozzle"), false, home.path())?;
        let [a, c] = example_filaments();
        let members = [b.save_profile(a)?, b.save_profile(c)?];
        let setup = Hardware {
            nozzle: layerwork_domain::Nozzle::Mm02,
            surface: BuildSurface::SuperTack,
        };
        let stock = Stock::read(&b)?;
        let draft = stock.process_for(setup, Some(&Process::default()));
        assert_eq!(draft.settings.layer_height_mm, 0.1);
        assert!(!stock.processes.contains(&draft));
        let mut test = MaterialTest {
            profile_id: Some(members[0].clone()),
            link_id: None,
            process_id: draft.id.clone(),
            printer: "A1".into(),
            nozzle_mm: setup.nozzle.mm(),
            surface: setup.surface.into(),
            outcome: "success".into(),
            notes: "Clean finish".into(),
            details: serde_json::to_vec(&Observation {
                author: "Maker".into(),
                ..Default::default()
            })?,
        };
        let store = b.materials();
        let link = |process| Link {
            members: members.clone(),
            process,
            rationale: "Tested together".into(),
            confirmed: true,
            ..Link::default()
        };
        for incompatible in [
            Process::default(),
            draft.clone(),
            b.save_process(Process {
                surface: SURFACE.into(),
                ..draft.clone()
            })?,
        ] {
            test.process_id.clone_from(&incompatible.id);
            assert!(store.record_test(&test, &incompatible, None).is_err());
            assert!(store.save_link(link(incompatible), setup).is_err());
        }
        assert!(store.lib.material_tests()?.is_empty());
        assert!(store.lib.links()?.is_empty());
        let process = b.save_process(draft)?;
        let stock = Stock::read(&b)?;
        assert_eq!(stock.process_for(setup, None), process);
        assert_eq!(stock.process_for(setup, Some(&Process::default())), process);
        test.process_id.clone_from(&process.id);
        store.record_test(&test, &process, None)?;
        let saved = store.save_link(link(process.clone()), setup)?;
        assert_eq!(saved.process, process);
        assert_eq!(store.lib.material_tests()?[0].test, test);
        Ok(())
    }

    #[test]
    fn a_single_bed_control_requires_matching_values_and_layer_ranges() {
        let [a, mut b] = example_filaments();
        let mut link = Link::default();
        assert!(same_bed(&link, [&a, &b]));
        link.first_bed += 1;
        assert!(!same_bed(&link, [&a, &b]));
        link.first_bed = link.bed;
        let claims = &mut b.settings.as_mut().unwrap().claims;
        claims.first_bed = None;
        assert!(!same_bed(&link, [&a, &b]));
        b.settings.as_mut().unwrap().claims.first_bed = Some(Range { min: 56., max: 65. });
        assert!(!same_bed(&link, [&a, &b]));
    }

    #[test]
    fn changes_require_fresh_stock_and_preserve_the_saved_process_and_pair() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let b = Bench::create(&dir.path().join("pin"), true, dir.path())?;
        let [a, c] = example_filaments();
        let pair = Link {
            members: [b.save_profile(a)?, b.save_profile(c)?],
            rationale: "Shared low bed".into(),
            confirmed: true,
            ..Link::default()
        };
        let first = b.save_link(pair)?;
        let mut edit = first.clone();
        edit.confirmed = false;
        let stock = Stock::read(&b)?;
        assert_eq!(on_file(&stock, &edit), Some(&first));
        edit.process.outer_mm_s = 36.;
        assert!(on_file(&stock, &edit).is_none());
        assert!(save_link(b.materials(), edit.clone(), Hardware::default()).is_err());
        edit.confirmed = true;
        assert!(save_link(b.materials(), edit.clone(), Hardware::default()).is_err());
        edit.process = b.save_process(edit.process)?;
        b.lib.set_profile_archived(&edit.members[0], true)?;
        assert!(save_link(b.materials(), edit.clone(), Hardware::default()).is_err());
        assert_eq!(Stock::read(&b)?.links(), std::slice::from_ref(&first));
        b.lib.set_profile_archived(&edit.members[0], false)?;
        save_link(b.materials(), edit, Hardware::default())?;
        let updated = Stock::read(&b)?;
        assert_eq!(updated.links().len(), 2);
        assert!(updated.links().contains(&first));
        assert!(updated.processes.contains(&first.process));
        Ok(())
    }
}
