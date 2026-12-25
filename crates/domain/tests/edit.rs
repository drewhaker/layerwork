use layerwork_domain::*;

fn edit(scene: &mut Scene, edit: Edit) {
    let proposal = Proposal::edit(scene, edit).unwrap();
    proposal.apply(scene).unwrap();
}

#[test]
fn edit_uses_placed_bounds_and_preserves_material_and_identity() {
    let mut scene = Scene::rack();
    let placement = Placement {
        xyz: [80., 20., 0.],
        rotation_deg: 90.,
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
