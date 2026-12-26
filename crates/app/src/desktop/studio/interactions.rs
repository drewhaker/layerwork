//! Exercise the painted controls with real egui input. The review can return an
//! explicit save or launch request, but drawing and navigation must be read-only.
use super::*;
use layerwork_domain::Scene;

struct Screen {
    log: diagnostics::Log,
    ctx: egui::Context,
    bounds: Rect,
    targets: BTreeMap<String, egui::Pos2>,
    fills: Vec<Color32>,
}

impl Screen {
    fn new(w: f32, h: f32) -> Self {
        let ctx = egui::Context::default();
        skin::install(&ctx);
        Self {
            log: Default::default(),
            ctx,
            bounds: Rect::from_min_size(egui::Pos2::ZERO, vec2(w, h)),
            targets: BTreeMap::new(),
            fills: Vec::new(),
        }
    }

    fn frame(&mut self, h: &mut Handoff, v: &View, label: &str) -> Option<bool> {
        let mut input = egui::RawInput {
            screen_rect: Some(self.bounds),
            ..Default::default()
        };
        if !label.is_empty() {
            let pos = self
                .targets
                .iter()
                .find(|(s, _)| s.starts_with(label))
                .unwrap_or_else(|| panic!("No visible {label} among {:?}", self.targets))
                .1;
            input.events.push(egui::Event::PointerMoved(*pos));
            input
                .events
                .extend([true, false].map(|pressed| egui::Event::PointerButton {
                    pos: *pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                }));
        }
        let mut action = None;
        let frame = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    action = h.review(ui, v, "test-studio", &self.log);
                });
        });
        self.targets.clear();
        self.fills.clear();
        for drawing in frame.shapes {
            if let egui::Shape::Rect(rect) = &drawing.shape {
                self.fills.push(rect.fill);
            }
            if let egui::Shape::Text(t) = drawing.shape {
                let pos = t.pos + t.galley.size() * 0.5;
                if drawing.clip_rect.contains(pos) && self.bounds.contains(pos) {
                    self.targets
                        .entry(t.galley.text().to_owned())
                        .or_insert(pos);
                }
            }
        }
        action
    }
}

#[test]
fn selection_keeps_the_saved_spool_color_and_export_requires_a_plate() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut bench = Bench::create(&dir.path().join("Pins"), false, dir.path())?;
    let mut design = Design::new(Scene::pins());
    let spool = design.profiles.get_mut(&Filament::default().id).unwrap();
    spool.color = "#E5BE21".into();
    bench.draft(design)?;
    let view = View::read(&bench)?;
    let mut review = Handoff::current(&bench, &AtomicBool::new(false))?;
    let mut desktop = Screen::new(1460., 924.);
    assert_eq!(desktop.frame(&mut review, &view, ""), None);
    for fill in [PAPER, INSET, ACTION, Color32::from_rgb(229, 190, 33)] {
        assert!(desktop.fills.contains(&fill));
    }
    for label in ["Plate 1", "", "Generate and open", "Save 3MF only"] {
        assert_eq!(desktop.frame(&mut review, &view, label), None);
    }
    assert!(desktop.targets.contains_key("Choose a build plate"));
    assert!(review.numbers().is_empty());
    assert!(bench.lib.exports(bench.project.id())?.is_empty());
    Ok(())
}

#[test]
fn plate_and_slot_controls_do_not_publish_and_an_invalid_fit_disables_both_actions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut bench = Bench::create(&dir.path().join("Rack"), false, dir.path())?;
    let mut design = Design::new(Scene::rack());
    design.add_plate()?;
    design.scene = Design::new(Scene::pins()).scene;
    bench.draft(design)?;
    let view = View::read(&bench)?;
    let mut h = Handoff::current(&bench, &AtomicBool::new(false))?;
    let mut desktop = Screen::new(1460., 924.);
    desktop.log = diagnostics::Log::new(dir.path().join("debug-logs"));
    desktop.log.set_enabled(true)?;
    for label in ["", "Plate 1"] {
        assert_eq!(desktop.frame(&mut h, &view, label), None);
    }
    assert_eq!(h.numbers(), [2]);
    for label in ["Select all", "Print settings", "", "Print settings"] {
        assert_eq!(desktop.frame(&mut h, &view, label), None);
    }
    assert!(!h.settings_open);
    assert_eq!(h.numbers(), [1, 2]);
    h.set_printer(Printer::A1Mini);
    for label in ["", "Save 3MF only", "Generate and open"] {
        assert_eq!(desktop.frame(&mut h, &view, label), None);
    }
    h.set_printer(Printer::A1);
    let invalid = desktop.log.read()?;
    assert!(invalid.contains("Some parts do not fit the selected printer."));
    assert_eq!(invalid.matches("Change export printer").count(), 2);
    for label in ["", "A3", "", "1 · Generic PLA", ""] {
        assert_eq!(desktop.frame(&mut h, &view, label), None);
    }
    assert_eq!(h.slots[&Filament::default().id], Some(3));
    let ready = desktop.log.read()?;
    assert_eq!(ready.matches("Change export printer").count(), 4);
    assert!(ready.contains("Assign export filament slot"));
    assert!(!ready.contains("Generic PLA"));
    assert_eq!(desktop.frame(&mut h, &view, "Save 3MF only"), Some(false));
    assert_eq!(
        desktop.frame(&mut h, &view, "Generate and open"),
        Some(true)
    );
    // A 320 × 400 window at the compact scale leaves this many points
    // below the header. Show the first plate's fit above the fixed actions.
    let mut compact = Screen::new(405., 448.);
    assert_eq!(compact.frame(&mut h, &view, ""), None);
    assert!(compact.targets.contains_key("Fits A1"));
    assert_eq!(compact.frame(&mut h, &view, "Plate 1"), None);
    assert_eq!(h.numbers(), [2]);
    assert_eq!(compact.frame(&mut h, &view, "Select all"), None);
    assert_eq!(h.numbers(), [1, 2]);
    let mut portrait = Screen::new(320., 342.);
    assert_eq!(portrait.frame(&mut h, &view, ""), None);
    assert_eq!(portrait.frame(&mut h, &view, "Save 3MF"), Some(false));
    assert_eq!(portrait.frame(&mut h, &view, "Open in Studio"), Some(true));
    assert!(bench.lib.exports(bench.project.id())?.is_empty());
    assert!(bench.lib.slot_confirmation("A1")?.is_none());
    Ok(())
}

#[test]
fn five_filaments_with_different_temperatures_warn_and_allow_both_export_actions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut bench = Bench::create(&dir.path().join("Mixed"), false, dir.path())?;
    let mut design = Design::new(Scene::pins());
    for (i, part) in design.scene.parts.iter_mut().enumerate() {
        let profile = Filament {
            id: format!("filament-{}", part.id),
            name: format!("Spool {}", i + 1),
            bed_c: 55 + i as u16,
            ..Filament::default()
        };
        part.material = profile.id.clone();
        design.profiles.insert(profile.id.clone(), profile);
    }
    bench.draft(design)?;
    let view = View::read(&bench)?;
    let mut review = Handoff::current(&bench, &AtomicBool::new(false))?;
    assert_eq!(review.slots.len(), 5);
    assert!(review.slots.values().all(Option::is_none));
    let mut desktop = Screen::new(1540., 1330.);
    assert_eq!(desktop.frame(&mut review, &view, ""), None);
    assert!(desktop
        .targets
        .keys()
        .any(|label| label.starts_with("Multiple filaments")));
    assert_eq!(
        desktop.frame(&mut review, &view, "Save 3MF only"),
        Some(false)
    );
    assert_eq!(
        desktop.frame(&mut review, &view, "Generate and open"),
        Some(true)
    );
    assert!(bench.lib.slot_confirmation("A1")?.is_none());
    assert!(bench.lib.exports(bench.project.id())?.is_empty());
    Ok(())
}
