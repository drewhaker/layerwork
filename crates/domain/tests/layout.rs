use layerwork_domain::*;

#[test]
fn oversized_plate_splits_at_part_boundaries_without_scaling() {
    let mut scene = Scene::pins();
    scene.printer = Printer::A1Mini;
    for part in &mut scene.parts {
        part.shape = Shape::Box {
            size: [85., 85., 10.],
        };
    }
    scene.parts[0].placement.rotation_deg = 90.;
    scene.parts[3].placement.xyz[2] = -2.;
    let opts = FitOptions {
        brim_mm: 2.,
        reserved: vec![],
    };
    let plates = scene.pack_plates(&opts).unwrap();
    assert_eq!(plates.len(), 2);
    assert_eq!(plates[0].parts.len(), 4);
    assert_eq!(plates[1].parts.len(), 1);
    assert_eq!(plates[0].parts[0].placement.rotation_deg, 90.);
    for plate in &plates {
        let fit = plate.fit_with(&opts);
        assert!(fit.errors.is_empty(), "{:?}", fit.errors);
        assert_eq!(fit.min[2], 0.);
        assert!(plate
            .parts
            .iter()
            .all(|part| part.shape == scene.parts[0].shape));
    }
    assert_eq!(scene.pack_plates(&opts).unwrap(), plates);
}

#[test]
fn clearances_respect_reserved_areas_and_rotation() {
    let mut scene = Scene::rack();
    scene.parts[0].shape = Shape::Box {
        size: [90., 10., 6.],
    };
    scene.parts[0].placement.rotation_deg = 90.;
    scene.parts[0].placement.xyz = [-100., 20., 0.];
    let opts = FitOptions {
        brim_mm: 1.,
        reserved: vec![([30., 0.], [256., 100.]), ([0., 0.], [20., 100.])],
    };
    let plates = scene.pack_plates(&opts).unwrap();
    let bounds = plates[0].parts[0].bounds().unwrap();
    assert!((bounds.size()[0] - 10.).abs() < 1e-8);
    assert_eq!(bounds.min, [1., 101., 0.]);
    assert_eq!(scene.parts[0].placement.xyz[0], -100.);
    let blocked = FitOptions {
        brim_mm: 0.,
        reserved: vec![([0., 0.], [256., 256.])],
    };
    assert!(scene.pack_plates(&blocked).is_err());
}

#[test]
fn no_layout_for_oversize_part_or_conflicting_ids() {
    let mut scene = Scene::rack();
    scene.printer = Printer::A1Mini;
    let before = scene.clone();
    assert!(scene.pack_plates(&FitOptions::default()).is_err());
    assert_eq!(scene, before);
    scene.printer = Printer::A1;
    scene.parts.push(scene.parts[0].clone());
    assert!(scene.pack_plates(&FitOptions::default()).is_err());
}

fn box_on(printer: Printer, size: [f64; 3]) -> Scene {
    let mut scene = Scene::rack();
    scene.printer = printer;
    scene.parts.truncate(1);
    let part = &mut scene.parts[0];
    part.shape = Shape::Box { size };
    part.placement = Placement::default();
    let lo = part.bounds().unwrap().min;
    part.placement.xyz = lo.map(|v| -v);
    scene
}

#[test]
fn full_bed_and_independent_height_are_used_for_each_printer() {
    for printer in Printer::ALL {
        let [x, y, z] = printer.volume_mm();
        let corner = printer.excluded_corner_mm().unwrap_or_default();
        let mut scene = box_on(printer, [x - corner[0], y, z]);
        scene.parts[0].placement.xyz[0] += corner[0];
        let fit = scene.fit();
        assert!(fit.errors.is_empty(), "{printer:?} {:?}", fit.errors);
        let packed = scene.pack_plates(&FitOptions::default()).unwrap();
        assert_eq!(packed[0].fit().max, [x, y, z]);
        for (i, axis) in ["X", "Y", "Z"].iter().enumerate() {
            let mut too_big = [x, y, z];
            too_big[i] += 0.25;
            let oversized = box_on(printer, too_big);
            assert!(oversized
                .fit()
                .errors
                .iter()
                .any(|message| message.contains(&format!("{axis} span"))));
            assert!(oversized.pack_plates(&FitOptions::default()).is_err());
        }
    }
}

#[test]
fn packing_respects_non_square_beds_and_avoids_the_excluded_corner() {
    let opts = FitOptions::default();
    let wide = box_on(Printer::H2D, [340., 300., 325.]);
    assert!(wide.fit().errors.is_empty());
    assert_eq!(wide.pack_plates(&opts).unwrap().len(), 1);
    assert!(box_on(Printer::H2D, [300., 340., 325.])
        .pack_plates(&opts)
        .is_err());
    let at_origin = box_on(Printer::P1S, [30., 20., 10.]);
    assert!(at_origin
        .fit()
        .errors
        .iter()
        .any(|s| s.contains("reserved area")));
    let placed = at_origin
        .pack_plates(&FitOptions {
            brim_mm: 1.,
            ..opts
        })
        .unwrap();
    assert_eq!(placed[0].fit().min, [19., 1., 0.]);
    assert!(box_on(Printer::X1Carbon, [20., 20., 251.])
        .pack_plates(&FitOptions::default())
        .is_err());
}

#[test]
fn excluded_corner_uses_the_actual_footprint_and_brim() {
    // The lower-left of the bounding box is inside the exclusion, but the
    // triangle stays more than 2 mm away from its upper-right corner.
    let vertices = [[0., 50., 0.], [50., 0., 0.], [50., 50., 0.]];
    let p = Printer::P1P;
    assert!(p.avoids_excluded_corner(&vertices, 2.).unwrap());
    assert!(!p.avoids_excluded_corner(&vertices, 3.).unwrap());
    assert!(p.avoids_excluded_corner(&[], 0.).is_err());
    assert!(p.avoids_excluded_corner(&vertices, f64::NAN).is_err());
    assert!(Printer::A1.avoids_excluded_corner(&vertices, 3.).unwrap());
}

#[test]
fn catalog_fit_matches_individual_checks_and_preserves_scene() {
    let options = |printer: Printer| FitOptions {
        brim_mm: if printer == Printer::A1 { -1. } else { 1. },
        reserved: vec![([0., printer.bed_mm()[1] - 40.], [54., printer.bed_mm()[1]])],
    };
    let mut conflict = Scene::pins();
    conflict.parts[1].placement = conflict.parts[0].placement;
    for scene in [conflict, box_on(Printer::H2S, [255., 202., 258.])] {
        let before = scene.clone();
        let reports = scene.fit_catalog(options);
        assert_eq!(scene, before);
        for p in Printer::ALL {
            let mut single = scene.clone();
            single.printer = p;
            assert_eq!(reports[p.index()], single.fit_with(&options(p)), "{p:?}");
        }
    }
}
