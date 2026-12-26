use super::*;

#[test]
fn the_active_plate_is_visible_when_the_grid_reflows() {
    for size in [
        vec2(405., 506.),
        vec2(800., 600.),
        vec2(1280., 720.),
        vec2(1586., 992.),
    ] {
        for count in 1..=crate::document::MAX_PLATES {
            let grid = Grid::new(size, count);
            assert!(grid.width + 2. * f32::from(grid.pad) <= size.x);
            assert!(grid.height + 2. * f32::from(grid.pad) <= size.y);
            for active in 1..=count {
                let row = (active - 1) / grid.columns;
                let top = grid.heading + grid.gap + row as f32 * (grid.card_height + grid.gap)
                    - grid.offset(active);
                assert!(top >= grid.heading + grid.gap - 0.01);
                assert!(top + grid.card_height <= grid.height + 0.01);
            }
        }
    }
    assert_eq!(Grid::new(vec2(405., 506.), 2).offset(2), 0.);
    assert_eq!(Grid::new(vec2(1280., 720.), 6).offset(6), 0.);
}

#[test]
fn inactive_plates_use_assigned_materials_and_their_own_fit_results() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut bench = Bench::create(&dir.path().join("Plate colors"), false, dir.path())?;
    let mut design = Design::new(Scene::pins());
    design.scene.parts.truncate(2);
    design.scene.parts[1].placement.xyz[0] = -40.;
    let material = design.starter_material();
    design.profiles.get_mut(&material).unwrap().color = "#1010FF".into();
    design.add_plate()?;
    design.add_plate()?;
    bench.draft(design)?;
    let view = View::read(&bench)?;
    let ctx = egui::Context::default();
    let overview = Overview::new(&ctx, &view, &view.design, None, false);
    let (index, rendered) = overview
        .inbox
        .recv_timeout(std::time::Duration::from_secs(8))?;
    assert_eq!(index, 0);
    let rendered = rendered.map_err(anyhow::Error::msg)?;
    assert_eq!(rendered.objects.len(), 2);
    assert!(rendered.objects[1].invalid);
    assert!(!rendered.errors.is_empty());
    assert_eq!(view.design.plate(), 3);
    assert_eq!(view.design.bytes()?, bench.design.bytes()?);
    let frame = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let picture = ui.allocate_space(vec2(290., 185.)).1;
            crate::viewport::plate_thumbnail(ui, picture, &rendered.objects);
        });
    });
    assert!(
        frame.textures_delta.set.iter().any(|(_, delta)| {
            let egui::ImageData::Color(image) = &delta.image else {
                return false;
            };
            image
                .pixels
                .iter()
                .any(|p| p.b() > 145 && p.r() < 55 && p.g() < 55)
        }),
        "the rendered pins should use the selected blue spool"
    );
    let stop = overview.cancel.clone();
    drop(overview);
    assert!(stop.load(Ordering::Relaxed));
    Ok(())
}
