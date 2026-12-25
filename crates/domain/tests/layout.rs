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
