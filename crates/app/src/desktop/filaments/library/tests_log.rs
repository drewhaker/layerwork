//! Only observations attached to this exact revision belong in its history.
use super::*;
use crate::desktop::widgets::{hit, rect, rule, text};

/// A small color-keyed illustration identifies a tower test. Captured evidence
/// is always separate and is opened by its content hash.
fn tower(ui: &Ui, area: Rect, ink: Color32) {
    ui.painter()
        .rect_filled(area, 11., Color32::from_rgb(241, 243, 243));
    let origin = area.center() + vec2(-9., 31.);
    let project =
        |x: f32, y: f32, z: f32| origin + vec2(x * 0.9 + y * 0.55, x * 0.08 - y * 0.24 - z);
    let tint = |v: f32| {
        Color32::from_rgb(
            (ink.r() as f32 * v) as u8,
            (ink.g() as f32 * v) as u8,
            (ink.b() as f32 * v) as u8,
        )
    };
    let block = |x: f32, y: f32, z: f32, w: f32, d: f32, h: f32| {
        let a = project(x, y, z);
        let b = project(x + w, y, z);
        let c = project(x + w, y + d, z);
        let lift = vec2(0., h);
        for (face, brightness) in [
            (vec![a, b, b - lift, a - lift], 0.86),
            (vec![b, c, c - lift, b - lift], 0.64),
            (
                vec![a - lift, b - lift, c - lift, project(x, y + d, z + h)],
                1.12,
            ),
        ] {
            ui.painter().add(egui::Shape::convex_polygon(
                face,
                tint(brightness),
                Stroke::NONE,
            ));
        }
    };
    block(-19., 0., 0., 38., 34., 4.);
    for n in 0..5 {
        let z = 4. + 11. * n as f32;
        let span = 16. - 1.45 * n as f32;
        block(-span, 10., z, 7., 16., 8.);
        block(span - 7., 10., z, 7., 16., 8.);
        block(-span, 10., z + 8., span * 2., 16., 3.);
    }
}

fn history_row(ui: &mut Ui, row: &MaterialObservation, f: &Filament, open: bool) -> bool {
    let width = ui.available_width();
    let compact = width < 975.;
    let height = if compact { 118. } else { 76. };
    let (r, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let action = hit(ui, (&row.id, "result"), r, "View temperature tower result");
    if action.hovered() || action.has_focus() {
        ui.painter()
            .rect_filled(r, 9., Color32::from_rgb(243, 253, 249));
    }
    let picture = rect(
        r,
        if compact { 0. } else { 28. },
        0.,
        if compact { 66. } else { 104. },
        76.,
    );
    tower(ui, picture, color(f));
    let button = if open { "Hide result" } else { "View result" };
    let machine = format!("{} · {} mm", row.test.printer, row.test.nozzle_mm);
    let (title, printer, view, status) = if compact {
        (
            rect(r, 76., 2., width - 76., 35.),
            rect(r, 76., 39., width - 76., 32.),
            rect(r, width - 138., 74., 138., 44.),
            rect(r, 0., 74., width - 145., 44.),
        )
    } else {
        let a = (width * 0.39).max(365.);
        let b = (width * 0.66).max(a + 210.);
        for x in [a, b] {
            rule(ui, r.min + vec2(x, 14.), r.left_bottom() + vec2(x, -14.));
        }
        (
            rect(r, 160., 0., a - 174., 76.),
            rect(r, a + 18., 0., b - a - 27., 76.),
            rect(r, width - 166., 0., 157., 76.),
            rect(r, b + 24., 0., width - b - 199., 76.),
        )
    };
    let size = if compact { 17. } else { 21. };
    text(
        ui,
        title,
        Align::Min,
        "Temperature tower",
        skin::bold(size),
        skin::INK,
    );
    skin::paint_icon(
        ui,
        printer.left_center() + vec2(14., 0.),
        "printer",
        22.,
        skin::MUTED,
    );
    let details = Rect::from_min_max(printer.min + vec2(35., 0.), printer.max);
    text(
        ui,
        details,
        Align::Min,
        &machine,
        skin::regular(size),
        skin::INK,
    );
    text(
        ui,
        status,
        Align::Min,
        &row.test.outcome,
        skin::regular(size),
        skin::MUTED,
    );
    text(ui, view, Align::Min, button, skin::bold(size), skin::ACTION);
    skin::paint_icon(
        ui,
        view.right_center() - vec2(14., 0.),
        if open { "chevron-up" } else { "chevron-right" },
        23.,
        skin::ACTION,
    );
    action.clicked()
}

impl App {
    pub(super) fn tower_results(&mut self, ui: &mut Ui, v: &LibraryView<'_>, f: &Filament) {
        let mut any = false;
        for row in v
            .stock
            .tests
            .iter()
            .filter(|r| r.test.profile_id.as_ref() == Some(&f.id))
        {
            any = true;
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(14, 5))
                .corner_radius(11.)
                .stroke(Stroke::new(1.25, skin::LINE))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let expanded = &mut self.filaments.browser.open_test;
                    let mut open = expanded.as_deref() == Some(row.id.as_str());
                    if history_row(ui, row, f, open) {
                        open = !open;
                        *expanded = open.then(|| row.id.clone());
                    }
                    if !open {
                        return;
                    }
                    ui.separator();
                    let t = &row.test;
                    ui.label(format!(
                        "{} · {} · Process {}",
                        row.recorded_at,
                        t.surface,
                        short(&t.process_id)
                    ));
                    if let Ok(details) = serde_json::from_slice::<Observation>(&t.details) {
                        ui.label(format!("{} · {}", details.author, t.notes));
                        for (title, d) in [
                            ("Band map", &details.band_map),
                            ("Speed strip", &details.speed_strip),
                        ] {
                            if !d.is_empty() {
                                ui.label(format!("{title} · {d}"));
                            }
                        }
                        if !details.candidates_c.is_empty() {
                            let values = details
                                .candidates_c
                                .iter()
                                .map(u16::to_string)
                                .collect::<Vec<_>>()
                                .join(", ");
                            ui.label(format!("Candidates · {values} °C"));
                            if let Some(temp) = details.confirmed_c {
                                ui.label(format!("Confirmed · {temp} °C"));
                            } else if ui.button("Review these candidates").clicked() {
                                self.filaments.follow_up(v.stock, row, details);
                            }
                        }
                    }
                    if let Some(key) = &row.photo_sha256 {
                        if skin::action(ui, "View test photo", "camera", 0., 44., false).clicked() {
                            self.material_evidence(key.clone());
                        }
                    }
                });
        }
        if !any {
            ui.label(RichText::new("No tests recorded for this revision.").color(skin::MUTED));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn towers_and_links_only_use_saved_processes_for_the_tested_hardware() -> Result<()> {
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
    fn reviewing_an_observation_keeps_the_test_revision_and_unresolved_candidates() -> Result<()> {
        let home = tempfile::tempdir()?;
        let b = Bench::create(&home.path().join("tower"), true, home.path())?;
        let id = b.save_profile(example_filaments()[0].clone())?;
        let process = b.save_process(Process {
            outer_mm_s: 26.,
            ..Default::default()
        })?;
        let details = Observation {
            author: "Maker".into(),
            candidates_c: vec![205, 210],
            ..Default::default()
        };
        b.lib.record_material_test(
            &MaterialTest {
                profile_id: Some(id.clone()),
                link_id: None,
                printer: "A1".into(),
                process_id: process.id.clone(),
                nozzle_mm: 0.4,
                surface: SURFACE.into(),
                outcome: "inconclusive".into(),
                notes: "Check the crossbar".into(),
                details: serde_json::to_vec(&details)?,
            },
            None,
        )?;
        let stock = Stock::read(&b)?;
        let mut editor = Editor {
            photo: "unrelated.jpg".into(),
            outcome: "success".into(),
            ..Default::default()
        };
        editor.follow_up(&stock, &stock.tests[0], details);
        assert_eq!(editor.test_profile, id);
        assert_eq!(editor.test_process, process);
        assert_eq!(editor.candidates, "205, 210");
        assert!(editor.observation.confirmed_c.is_none());
        assert!(editor.photo.is_empty() && editor.outcome.is_empty());
        assert!(editor.notes.contains("Check the crossbar"));
        assert_eq!(b.lib.material_tests()?.len(), 1);
        Ok(())
    }
}
