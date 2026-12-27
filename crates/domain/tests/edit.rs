use layerwork_domain::*;

fn edit(scene: &mut Scene, edit: Edit) {
    let proposal = Proposal::edit(scene, edit).unwrap();
    proposal.apply(scene).unwrap();
}

#[test]
fn turn_a_tall_part_onto_its_side_keep_its_center_and_ground_it() {
    let mut scene = Scene::rack();
    scene.printer = Printer::A1Mini;
    scene.parts[0].shape = Shape::Box {
        size: [10., 12., 150.],
    };
    scene.parts[0].placement = Placement {
        xyz: [96., 85., 40.],
        rotation_deg: 90.,
        ..Default::default()
    };
    let original = scene.parts[0].bounds().unwrap();
    assert!(!scene.fit().errors.is_empty());
    let rotate = Edit::Rotate {
        id: "rack".into(),
        axis: Axis::X,
        degrees: 90.,
    };
    edit(&mut scene, rotate.clone());
    let turned = scene.parts[0].bounds().unwrap();
    assert!(scene.fit().errors.is_empty());
    assert!((turned.size()[1] - 150.).abs() < 1e-9);
    assert!((turned.size()[2] - 10.).abs() < 1e-9);
    assert!(turned.min[2].abs() < 1e-9);
    for i in 0..2 {
        let old = original.min[i] + original.max[i];
        let new = turned.min[i] + turned.max[i];
        assert!((old - new).abs() < 1e-9);
    }
    for _ in 0..15 {
        edit(&mut scene, rotate.clone());
    }
    let after = scene.parts[0].bounds().unwrap();
    for i in 0..3 {
        assert!((after.size()[i] - original.size()[i]).abs() < 1e-9);
    }
    let Shape::Oriented { source, .. } = &scene.parts[0].shape else {
        panic!()
    };
    assert!(matches!(**source, Shape::Box { .. }));
}

#[test]
fn edit_uses_placed_bounds_and_preserves_material_and_identity() {
    let mut scene = Scene::rack();
    let placement = Placement {
        xyz: [80., 20., 0.],
        rotation_deg: 90.,
        ..Default::default()
    };
    edit(
        &mut scene,
        Edit::Reshape {
            id: "rack".into(),
            shape: Shape::Box {
                size: [22., 10., 4.],
            },
        },
    );
    edit(
        &mut scene,
        Edit::Transform {
            id: "rack".into(),
            placement,
        },
    );
    let original = scene.parts[0].clone();
    edit(
        &mut scene,
        Edit::Duplicate {
            id: "rack".into(),
            new_id: "copy".into(),
            offset_mm: [10., 2., 0.],
        },
    );
    edit(
        &mut scene,
        Edit::Assign {
            id: "copy".into(),
            material: "Silk".into(),
        },
    );
    edit(
        &mut scene,
        Edit::Reshape {
            id: "copy".into(),
            shape: Shape::Box {
                size: [16., 10., 4.],
            },
        },
    );
    for (anchor, y) in [
        (Anchor::Min, 20.),
        (Anchor::Center, 23.),
        (Anchor::Max, 26.),
    ] {
        edit(
            &mut scene,
            Edit::Align {
                id: "copy".into(),
                reference: "rack".into(),
                axis: Axis::Y,
                anchor,
            },
        );
        assert_eq!(scene.parts[1].bounds().unwrap().min[1], y);
    }
    assert_eq!(scene.parts[0], original);
    assert_eq!(scene.parts[1].material, "Silk");
    edit(&mut scene, Edit::Arrange { spacing_mm: 5. });
    assert_eq!(scene.parts[1].id, "copy");
    assert!(scene.fit().errors.is_empty());
    edit(&mut scene, Edit::Remove { id: "copy".into() });
    assert_eq!(scene.parts.len(), 1);
}

#[test]
fn invalid_edits_leave_working_scene_intact_and_out_of_bed_can_be_repaired() {
    let mut scene = Scene::rack();
    let before = scene.clone();
    for edit in [
        Edit::Add(scene.parts[0].clone()),
        Edit::Remove {
            id: "missing".into(),
        },
        Edit::Assign {
            id: "rack".into(),
            material: String::new(),
        },
        Edit::Transform {
            id: "rack".into(),
            placement: Placement {
                xyz: [f64::INFINITY, 0., 0.],
                rotation_deg: 0.,
                ..Default::default()
            },
        },
        Edit::Arrange { spacing_mm: -1. },
    ] {
        assert!(Proposal::edit(&scene, edit).is_err());
    }
    assert_eq!(scene, before);
    edit(
        &mut scene,
        Edit::Transform {
            id: "rack".into(),
            placement: Placement {
                xyz: [80., 0., 0.],
                rotation_deg: 0.,
                ..Default::default()
            },
        },
    );
    assert!(!scene.fit().errors.is_empty());
    let opts = FitOptions {
        brim_mm: 3.,
        reserved: vec![],
    };
    let proposal = Proposal::edit_with(&scene, Edit::Arrange { spacing_mm: 2. }, &opts).unwrap();
    assert!(proposal.preview().fit_with(&opts).errors.is_empty());
    assert_eq!(
        proposal.preview().parts[0].bounds().unwrap().min,
        [3., 3., 0.]
    );
    scene.parts[0].name = "New".into();
    assert!(proposal.apply(&mut scene).is_err());
}

#[test]
fn a_cut_near_the_tip_retains_the_tiny_cap_but_rejects_collapsed_faces() {
    let tetrahedron = Mesh {
        vertices: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
        triangles: vec![[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]],
    };
    let mut part = Scene::rack().parts.remove(0);
    part.shape = Shape::Section {
        source: Box::new(Shape::Mesh(tetrahedron)),
        rotation_deg: 0.,
        axis: Axis::Z,
        offset_mm: 0.999998,
        upper: false,
    };
    let cut = part.mesh().unwrap();
    assert_eq!(
        cut.vertices
            .iter()
            .filter(|v| (v[2] - 0.999998).abs() < 1e-12)
            .count(),
        3
    );
    let mut triangle = Mesh {
        vertices: vec![[0.; 3], [1e-6, 0., 0.], [0., 1e-6, 0.]],
        triangles: vec![[0, 1, 2]],
    };
    triangle.validate().unwrap();
    for point in [[0.; 3], [2e-6, 0., 0.], [1e-6, 1e-14, 0.]] {
        triangle.vertices[2] = point;
        assert_eq!(triangle.validate().unwrap_err(), "Degenerate triangle");
    }
}
