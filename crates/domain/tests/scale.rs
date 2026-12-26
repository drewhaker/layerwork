use layerwork_domain::{Axis, BooleanOp, Edit, Mesh, Placement, Proposal, Scene, Shape};

#[test]
fn unscaled_placements_round_trip_legacy_bytes_and_invalid_scales_are_rejected() {
    let legacy = r#"{"xyz":[1.0,2.0,0.0],"rotation_deg":45.0}"#;
    let placement: Placement = serde_json::from_str(legacy).unwrap();
    assert_eq!(placement.scale, 1.);
    assert_eq!(serde_json::to_string(&placement).unwrap(), legacy);
    let mut part = Scene::pins().parts.remove(0);
    for factor in [0., -2., f64::NAN, f64::INFINITY] {
        part.placement = placement;
        assert!(part.scaled_placement(factor).is_err());
        part.placement.scale = factor;
        assert!(part.placed_mesh().is_err());
    }
}

#[test]
fn scaling_rotated_recipes_and_meshes_keeps_their_center_bottom_and_source() {
    for mut part in [Scene::pins(), Scene::clips(), Scene::rack()].map(|mut s| s.parts.remove(0)) {
        part.placement.xyz = [25., 70., 3.];
        part.placement.rotation_deg = 37.;
        let original = part.clone();
        let before = part.bounds().unwrap();
        part.placement = part.scaled_placement(0.65).unwrap();
        let restored: layerwork_domain::Part =
            serde_json::from_slice(&serde_json::to_vec(&part).unwrap()).unwrap();
        assert_eq!(part.shape, original.shape);
        assert_eq!(
            restored.placement.rotation_deg,
            original.placement.rotation_deg
        );
        let after = restored.bounds().unwrap();
        for axis in 0..3 {
            assert!((after.size()[axis] - before.size()[axis] * 0.65).abs() < 1e-8);
            if axis < 2 {
                assert!(
                    (after.min[axis] + after.max[axis] - before.min[axis] - before.max[axis]).abs()
                        < 1e-8
                );
            }
        }
        assert!((after.min[2] - before.min[2]).abs() < 1e-8);
    }
}

#[test]
fn scaled_pin_volumes_keep_matching_interfaces() {
    let mut part = Scene::pins().parts.remove(0);
    part.placement.rotation_deg = -75.;
    let before = part.bounds().unwrap();
    let pivot = [
        (before.min[0] + before.max[0]) * 0.5,
        (before.min[1] + before.max[1]) * 0.5,
        before.min[2],
    ];
    let check = |a: Mesh, b: Mesh| {
        assert_eq!(a.triangles, b.triangles);
        for (p, q) in a.vertices.iter().zip(&b.vertices) {
            for i in 0..3 {
                assert!((q[i] - pivot[i] - 1.45 * (p[i] - pivot[i])).abs() < 1e-8);
            }
        }
    };
    let (body, insert) = part.inlaid_pin().unwrap();
    let (numbered, number) = part.numbered_pin(5).unwrap();
    part.placement = part.scaled_placement(1.45).unwrap();
    let (after_body, after_insert) = part.inlaid_pin().unwrap();
    let (after_numbered, after_number) = part.numbered_pin(5).unwrap();
    check(body, after_body);
    check(insert, after_insert);
    check(numbered, after_numbered);
    check(number, after_number);
}

#[test]
fn combining_and_splitting_scaled_parts_use_physical_mm() {
    let mut scene = Scene::rack();
    let base = &mut scene.parts[0];
    base.shape = Shape::Box { size: [10.; 3] };
    base.placement = Placement {
        xyz: [10., 10., 0.],
        scale: 2.,
        rotation_deg: 0.,
    };
    let mut tool = base.clone();
    tool.id = "tool".into();
    tool.placement = Placement {
        xyz: [28., 14., 3.],
        scale: 0.5,
        rotation_deg: 0.,
    };
    scene.parts.push(tool);
    let mut apply = |edit| {
        Proposal::edit(&scene, edit)
            .unwrap()
            .apply(&mut scene)
            .unwrap()
    };
    apply(Edit::Boolean {
        target: "rack".into(),
        tool: "tool".into(),
        op: BooleanOp::Union,
    });
    let size = scene.parts[0].bounds().unwrap().size();
    assert!((size[0] - 23.).abs() < 1e-8);
    let split = Edit::Split {
        id: "rack".into(),
        new_id: "upper".into(),
        axis: Axis::Z,
        offset_mm: 9.,
    };
    Proposal::edit(&scene, split)
        .unwrap()
        .apply(&mut scene)
        .unwrap();
    for (part, height) in scene.parts.iter().zip([9., 11.]) {
        let bounds = part.bounds().unwrap();
        assert!((bounds.size()[2] - height).abs() < 1e-8);
        assert!(bounds.min[2].abs() < 1e-8);
    }
}
