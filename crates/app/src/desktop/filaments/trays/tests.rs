use super::*;

#[test]
fn manually_record_partial_plans_move_and_empty_trays_without_export() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let b = Bench::create(&tmp.path().join("rack"), true, tmp.path())?;
    let before = b.design.bytes()?;
    let head = b.project.head()?;
    let [f, mut g] = example_filaments();
    g.color = f.color.clone();
    let a = b.save_profile(f)?;
    let b_id = b.save_profile(g)?;
    let mut draft = Plan::read(b.materials(), "A1")?.draft();
    draft.trays[0] = Some(a.clone());
    draft.trays[3] = Some(b_id.clone());
    // Identical colors on distinct spools must remain distinct choices.
    let notice = draft.save(b.materials(), Printer::A1, Hardware::default())?;
    assert!(matches!(notice.saved, Some(Saved::Trays(Printer::A1))));
    assert!(notice.handoff.is_none());
    let saved = Plan::read(b.materials(), "A1")?;
    assert_eq!(saved.trays, draft.trays);
    assert!(saved.confirmed.as_deref().unwrap().ends_with('Z'));
    assert_eq!(Plan::read(b.materials(), "A1 mini")?, Plan::default());

    let mut mini = Plan::default().draft();
    mini.trays[2] = Some(a);
    let hardware = Hardware {
        nozzle: layerwork_domain::Nozzle::Mm02,
        surface: BuildSurface::Smooth,
    };
    mini.save(b.materials(), Printer::A1Mini, hardware)?;
    let confirmation = b.lib.slot_confirmation("A1 mini")?.unwrap();
    assert_eq!(
        confirmation.printer_revision_id,
        PrinterRevision::configured("A1 mini", hardware)?.revision_id
    );
    let mut draft = saved.draft();
    draft.trays = [None, Some(b_id), None, None];
    draft.save(b.materials(), Printer::A1, Hardware::default())?;
    let saved = Plan::read(b.materials(), "A1")?;
    assert_eq!(saved.trays, draft.trays);
    let mut clear = saved.draft();
    clear.trays = Default::default();
    clear.save(b.materials(), Printer::A1, Hardware::default())?;
    assert_eq!(Plan::read(b.materials(), "A1")?, Plan::default());
    assert_eq!(Plan::read(b.materials(), "A1 mini")?.trays, mini.trays);
    assert!(b.lib.exports(b.project.id())?.is_empty());
    assert_eq!(b.design.bytes()?, before);
    assert_eq!(b.project.head()?, head);
    assert!(b.project.draft()?.is_none());
    Ok(())
}

#[test]
fn reject_duplicate_unavailable_incompatible_and_stale_assignments_at_save() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let b = Bench::create(&tmp.path().join("rack"), true, tmp.path())?;
    let [f, mut mini] = example_filaments();
    mini.settings.as_mut().unwrap().printer = Some(Printer::A1Mini);
    let id = b.save_profile(f.clone())?;
    let mini = b.save_profile(mini)?;
    let mut draft = Plan::default().draft();
    draft.trays[1] = Some(id.clone());
    draft.trays[2] = Some(id.clone());
    assert!(draft
        .save(b.materials(), Printer::A1, Hardware::default())
        .is_err());
    draft.trays[2] = Some(mini);
    assert!(draft
        .save(b.materials(), Printer::A1, Hardware::default())
        .is_err());
    draft.assignments(&Stock::read(&b)?, Printer::A1Mini)?;
    draft.trays[2] = None;
    let stock = Stock::read(&b)?;
    draft.assignments(&stock, Printer::A1)?;
    let mut spool = stock.palette().find(|(f, _)| f.id == id).unwrap().1.clone();
    spool.available = false;
    b.lib.save_stock(&spool)?;
    assert!(draft
        .save(b.materials(), Printer::A1, Hardware::default())
        .is_err());
    spool.available = true;
    b.lib.save_stock(&spool)?;
    let new = b.save_revision(f, Some(&id), &[])?;
    assert!(draft
        .save(b.materials(), Printer::A1, Hardware::default())
        .is_err());
    assert!(b.lib.slot_plan("A1")?.is_none());
    draft.trays[1] = Some(new);
    draft.save(b.materials(), Printer::A1, Hardware::default())?;
    let saved = Plan::read(b.materials(), "A1")?;
    let mut old = saved.draft();
    old.trays = Default::default();
    let mut moved = saved.draft();
    moved.trays.swap(1, 3);
    moved.save(b.materials(), Printer::A1, Hardware::default())?;
    assert!(old
        .save(b.materials(), Printer::A1, Hardware::default())
        .is_err());
    assert_eq!(Plan::read(b.materials(), "A1")?.trays, moved.trays);
    Ok(())
}

#[test]
fn legacy_trays_and_confirmed_external_spools_are_never_assumed_interchangeable() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let b = Bench::create(&tmp.path().join("rack"), true, tmp.path())?;
    let f = example_filaments()[0].clone();
    let id = b.save_profile(f.clone())?;
    let legacy = serde_json::to_vec(&serde_json::json!({ &id: 3, "missing": 1 }))?;
    b.lib.save_slot_plan("A1", &legacy)?;
    let plan = Plan::read(b.materials(), "A1")?;
    assert!(plan.legacy && plan.confirmed.is_none());
    assert_eq!(plan.trays, [None, None, Some(id.clone()), None]);
    plan.draft()
        .save(b.materials(), Printer::A1, Hardware::default())?;
    assert!(Plan::read(b.materials(), "A1")?.confirmed.is_some());
    b.lib.confirm_slots(
        &PrinterRevision::nominal("A1")?.revision_id,
        &[SlotAssignment {
            slot: None,
            profile_revision_id: id.clone(),
            color: f.color,
        }],
    )?;
    let external = Plan::read(b.materials(), "A1")?;
    assert!(external.trays.iter().all(Option::is_none));
    assert_eq!(external.external, Some(id.clone()));
    let mut trays = external.draft();
    trays.trays[3] = Some(id);
    trays.save(b.materials(), Printer::A1, Hardware::default())?;
    assert!(Plan::read(b.materials(), "A1")?.external.is_none());
    Ok(())
}

#[test]
fn editor_fits_narrow_and_desktop_widths_with_long_labels() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let b = Bench::create(&tmp.path().join("rack"), true, tmp.path())?;
    let id = b.save_profile(example_filaments()[0].clone())?;
    let mut spool = Stock::read(&b)?.palette().next().unwrap().1.clone();
    spool.spool_label = "X".repeat(120);
    b.lib.save_stock(&spool)?;
    let mut draft = Plan::default().draft();
    draft.trays[0] = Some(id);
    draft.save(b.materials(), Printer::A1, Hardware::default())?;
    let stock = Stock::read(&b)?;
    for w in [310., 760., 1200.] {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(w, 1000.),
            )),
            ..Default::default()
        };
        let frame = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.spacing_mut().interact_size = egui::vec2(48., 48.);
                ui.spacing_mut().button_padding = egui::vec2(9., 6.);
                ui.spacing_mut().item_spacing = egui::vec2(9., 8.);
                let available = ui.available_width();
                assert!(State::default().show(ui, &stock, Printer::A1).is_none());
                assert!(
                    ui.min_rect().width() <= available + 1.,
                    "{:?} vs {available}",
                    ui.min_rect()
                );
            });
        });
        let labels: Vec<_> = frame
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .collect();
        assert!(labels.iter().any(|s| s.ends_with(" UTC")));
        for tray in ["Tray 1", "Tray 2", "Tray 3", "Tray 4"] {
            assert!(labels.contains(&tray));
        }
    }
    Ok(())
}

#[test]
fn choose_a_tray_by_clicking_then_switch_machines_before_confirming() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let b = Bench::create(&tmp.path().join("rack"), true, tmp.path())?;
    let id = b.save_profile(example_filaments()[0].clone())?;
    let stock = Stock::read(&b)?;
    let ctx = egui::Context::default();
    let mut state = State::default();
    let mut targets = BTreeMap::<String, egui::Pos2>::new();
    let mut click = |target: &str| {
        let mut events = vec![];
        if !target.is_empty() {
            let pos = *targets
                .get(target)
                .unwrap_or_else(|| panic!("Missing {target} in {targets:?}"));
            events.push(egui::Event::PointerMoved(pos));
            events.extend([true, false].map(|pressed| egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: egui::Modifiers::NONE,
            }));
        }
        let mut save = None;
        let input = egui::RawInput {
            events,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(320., 1000.),
            )),
            ..Default::default()
        };
        let frame = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.spacing_mut().interact_size = egui::vec2(48., 48.);
                save = state.show(ui, &stock, Printer::A1);
            });
        });
        targets.clear();
        for shape in frame.shapes {
            if let egui::Shape::Text(t) = shape.shape {
                targets
                    .entry(t.galley.text().to_owned())
                    .or_insert(t.pos + egui::vec2(4., 5.));
            }
        }
        save
    };
    let label = caption(stock.profile(&id).unwrap(), None);
    for target in [
        "",
        "Empty",
        "",
        &label,
        "",
        "A1",
        "",
        "P1S",
        "",
        "Confirm trays",
        "P1S",
        "",
        "A1",
        "",
    ] {
        assert!(click(target).is_none());
    }
    let (printer, draft) = click("Confirm trays").context("No pending tray plan")?;
    assert_eq!(printer, Printer::A1);
    assert_eq!(draft.trays, [Some(id), None, None, None]);
    assert!(b.lib.slot_plan("A1")?.is_none());
    Ok(())
}
