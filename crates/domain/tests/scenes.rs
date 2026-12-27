use layerwork_domain::*;
use std::collections::HashMap;

fn assert_closed(mesh: Mesh) -> f64 {
    mesh.validate().unwrap();
    let mut edges = HashMap::new();
    let mut volume = 0.;
    for [a, b, c] in mesh.triangles {
        for (i, j) in [(a, b), (b, c), (c, a)] {
            let count = edges.entry((i.min(j), i.max(j))).or_insert((0, 0));
            if i < j {
                count.0 += 1
            } else {
                count.1 += 1
            }
        }
        let [a, b, c] = [a, b, c].map(|i| mesh.vertices[i as usize]);
        volume += a[0] * (b[1] * c[2] - b[2] * c[1])
            + a[1] * (b[2] * c[0] - b[0] * c[2])
            + a[2] * (b[0] * c[1] - b[1] * c[0]);
    }
    assert!(volume > 0.);
    assert!(edges.values().all(|&n| n == (1, 1)));
    volume / 6.
}

fn block_pair() -> Scene {
    let mut scene = Scene::rack();
    scene.parts[0].shape = Shape::Box { size: [10.; 3] };
    let mut tool = scene.parts[0].clone();
    tool.id = "tool".into();
    tool.placement.xyz[0] += 5.;
    scene.parts.push(tool);
    scene
}

fn combine(op: BooleanOp) -> Edit {
    Edit::Boolean {
        target: "rack".into(),
        tool: "tool".into(),
        op,
    }
}

#[test]
fn coplanar_union_and_cut_preserve_recipes_ids_and_volume() {
    let scene = block_pair();
    for (op, expected) in [(BooleanOp::Union, 1500.), (BooleanOp::Cut, 500.)] {
        let proposal = Proposal::edit(&scene, combine(op)).unwrap();
        let result = proposal.preview();
        assert_eq!(result.parts.len(), 1);
        assert_eq!(result.parts[0].id, "rack");
        let Shape::Boolean { base, tool, .. } = &result.parts[0].shape else {
            panic!()
        };
        assert_eq!(base.as_ref(), &scene.parts[0].shape);
        assert_eq!(tool.as_ref(), &scene.parts[1].shape);
        let roundtrip: Scene =
            serde_json::from_slice(&serde_json::to_vec(result).unwrap()).unwrap();
        let volume = assert_closed(roundtrip.parts[0].placed_mesh().unwrap());
        assert!((volume - expected).abs() < 1e-6);
    }
    assert_eq!(scene, block_pair());
}

#[test]
fn a_hole_follows_a_rotated_target_and_is_capped_on_each_side_of_a_split() {
    let mut scene = block_pair();
    scene.parts[0].placement.rotation_deg = 90.;
    scene.parts[1].placement.xyz = [5., 15., -1.];
    scene.parts[1].shape = Shape::Cylinder {
        diameter_mm: 4.,
        height_mm: 12.,
    };
    Proposal::edit(&scene, combine(BooleanOp::Cut))
        .unwrap()
        .apply(&mut scene)
        .unwrap();
    let volume = assert_closed(scene.parts[0].placed_mesh().unwrap());
    assert!((volume - 874.54).abs() < 0.1);
    scene.parts[0].placement.xyz[0] += 5.;
    let split = Edit::Split {
        id: "rack".into(),
        new_id: "upper".into(),
        axis: Axis::Z,
        offset_mm: 4.,
    };
    Proposal::edit(&scene, split)
        .unwrap()
        .apply(&mut scene)
        .unwrap();
    assert!(scene.fit().errors.is_empty());
    assert_eq!(scene.parts[1].bounds().unwrap().min[2], 0.);
    for (part, fraction) in scene.parts.iter().zip([0.4, 0.6]) {
        let section_volume = assert_closed(part.placed_mesh().unwrap());
        assert!((section_volume - volume * fraction).abs() < 1e-6);
    }
}

#[test]
fn split_imported_rack_into_two_mini_plates() {
    let mut scene = Scene::rack();
    let mesh = import_stl(include_bytes!("../../../fixtures/spice-rack.stl"), 1.).unwrap();
    let expected = assert_closed(mesh.clone());
    scene.parts[0].shape = Shape::Mesh(mesh);
    scene.printer = Printer::A1Mini;
    let split = Edit::Split {
        id: "rack".into(),
        new_id: "other".into(),
        axis: Axis::X,
        offset_mm: 110.,
    };
    let proposal = Proposal::edit(&scene, split).unwrap();
    let plates = proposal
        .preview()
        .pack_plates(&FitOptions::default())
        .unwrap();
    assert_eq!(plates.len(), 2);
    for plate in plates {
        let half = assert_closed(plate.parts[0].placed_mesh().unwrap());
        assert!((half - expected / 2.).abs() < 1e-6);
        assert_eq!(plate.parts[0].bounds().unwrap().size(), [110., 110., 32.]);
        assert!(plate.fit().errors.is_empty());
    }
    assert_eq!(scene.parts.len(), 1);
}

#[test]
fn reject_empty_disjoint_and_open_cuts_without_mutating_the_original() {
    let mut scene = block_pair();
    for x in [10., 30.] {
        scene.parts[1].placement.xyz[0] = x;
        let original = scene.clone();
        assert!(Proposal::edit(&scene, combine(BooleanOp::Cut)).is_err());
        assert_eq!(scene, original);
    }
    let mut mesh = scene.parts[0].mesh().unwrap();
    mesh.triangles.pop();
    scene.parts[0].shape = Shape::Mesh(mesh);
    assert!(Proposal::edit(&scene, combine(BooleanOp::Union)).is_err());
    for offset_mm in [-1., 0., 10., 11., f64::NAN, 5.] {
        let split = Edit::Split {
            id: "rack".into(),
            new_id: "other".into(),
            axis: Axis::X,
            offset_mm,
        };
        assert!(Proposal::edit(&scene, split).is_err());
    }
}
#[test]
fn sample_meshes_are_closed_and_fit_in_their_original_orientation() {
    for scene in [Scene::rack(), Scene::pins(), Scene::clips()] {
        assert_eq!(scene.fit().errors, Vec::<String>::new());
        for p in scene.parts {
            assert_closed(p.mesh().unwrap());
        }
    }
}
#[test]
fn curved_primitives_and_concave_sketches_close_each_edge_in_both_directions() {
    let mut part = Scene::rack().parts.remove(0);
    let outline = vec![[0., 0.], [10., 0.], [10., 2.], [4., 2.], [4., 8.], [0., 8.]];
    for shape in [
        Shape::Cylinder {
            diameter_mm: 18.,
            height_mm: 8.,
        },
        Shape::Sphere { diameter_mm: 20. },
        Shape::Extrude {
            outline: outline.clone(),
            height_mm: 4.,
        },
        Shape::Extrude {
            outline: outline.into_iter().rev().collect(),
            height_mm: 4.,
        },
    ] {
        part.shape = shape;
        assert_closed(part.placed_mesh().unwrap());
    }
}
#[test]
fn reject_ambiguous_sketches_and_invalid_dimensions() {
    let mut part = Scene::rack().parts.remove(0);
    for outline in [
        vec![[0., 0.], [1., 0.], [0., 0.]],
        vec![[0., 0.], [1., 1.], [0., 1.], [1., 0.]],
        vec![[0., 0.], [1., 0.], [2., 0.], [2., 1.]],
        vec![[0., 0.], [1., 0.], [0., f64::NAN]],
        vec![[0., 0.]; 1025],
    ] {
        part.shape = Shape::Extrude {
            outline,
            height_mm: 1.,
        };
        assert!(part.mesh().is_err());
    }
    part.shape = Shape::Sphere { diameter_mm: -3. };
    assert!(part.mesh().is_err());
    part.shape = Shape::Cylinder {
        diameter_mm: 1.,
        height_mm: f64::INFINITY,
    };
    assert!(part.mesh().is_err());
}
#[test]
fn rack_uses_real_transformed_extents() {
    let mut s = Scene::rack();
    s.printer = Printer::A1Mini;
    assert!(s.fit().errors.join(" ").contains("40.00 mm"));
    let f = s.fit();
    assert!(f.offending.contains(&s.parts[0].id));
    assert_eq!(f.min, [10., 10., 0.]);
    assert_eq!(f.max, [230., 120., 32.]);
    s.parts[0].placement.rotation_deg = 90.;
    let f = s.fit();
    assert!(f.min[0] < 0.);
    assert!(f.errors.join(" ").contains("Y span"));
}
#[test]
fn mini_validates_translation_height_spacing_and_reservations() {
    let mut s = Scene::rack();
    s.printer = Printer::A1Mini;
    s.parts[0].placement = Placement::default();
    s.parts[0].shape = Shape::Box { size: [180.; 3] };
    assert!(s.fit().errors.is_empty());
    s.parts[0].shape = Shape::Box { size: [179.; 3] };
    s.parts[0].placement.xyz[1] = 2.;
    assert!(s.fit().errors.join(" ").contains("Y placement"));
    s.parts[0].placement = Placement::default();
    s.parts[0].shape = Shape::Box {
        size: [10., 20., 181.],
    };
    assert!(s.fit().errors.join(" ").contains("Z span"));
    s.parts[0].shape = Shape::Box { size: [10.; 3] };
    let mut duplicate = s.parts[0].clone();
    duplicate.id = "b".into();
    duplicate.placement.xyz[0] = 9.;
    s.parts.push(duplicate);
    assert!(s.fit().errors.join(" ").contains("footprint"));
    assert_eq!(
        s.fit().offending,
        s.parts.iter().map(|p| p.id.clone()).collect()
    );
    s.parts[1].placement.xyz[0] = 11.;
    s.spacing_mm = 1.;
    assert!(s.fit().errors.is_empty());
    let opt = FitOptions {
        brim_mm: 1.,
        reserved: vec![([6., 6.], [7., 7.])],
    };
    assert!(s.fit_with(&opt).errors.join(" ").contains("reserved"));
    let reserved = FitOptions { brim_mm: 0., ..opt };
    let ids = s.fit_with(&reserved).offending;
    assert_eq!(ids.len(), 1);
    assert!(ids.contains(&s.parts[0].id));
    assert!(s.fit().offending.is_empty());
}
#[test]
fn bounded_ascii_and_binary_stl_honor_scale() {
    let ascii=b"solid model\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid model";
    let m = import_stl(ascii, 25.4).unwrap();
    assert_eq!(m.vertices[1], [25.4, 0., 0.]);
    let mut bin = vec![0; 134];
    bin[..5].copy_from_slice(b"solid");
    bin[80] = 1;
    bin[108..112].copy_from_slice(&1f32.to_le_bytes());
    bin[124..128].copy_from_slice(&1f32.to_le_bytes());
    assert_eq!(import_stl(&bin, 25.4).unwrap(), m);
    assert!(import_stl(&bin[..133], 1.).is_err());
    assert!(import_stl(ascii, f64::INFINITY).is_err());
    assert!(import_stl(&ascii[..40], 1.).is_err());
}
#[test]
fn candidates_retain_lip_and_slot_and_reject_stale_changes() {
    let mut s = Scene::pins();
    s.parts.truncate(1);
    let Shape::Pin(p) = &mut s.parts[0].shape else {
        unreachable!()
    };
    p.slot_mm = 1.5;
    p.lip_mm = 0.5;
    let proposal = Proposal::pin_plate(&s).unwrap();
    let initial = s.clone();
    assert_eq!(proposal.preview().parts.len(), 5);
    drop(proposal);
    assert_eq!(s, initial);
    let stale = Proposal::pin_plate(&s).unwrap();
    Proposal::pin_plate(&s).unwrap().apply(&mut s).unwrap();
    assert!(stale.apply(&mut s).is_err());
    for (i, part) in s.parts.iter().enumerate() {
        let Shape::Pin(p) = part.shape else {
            unreachable!()
        };
        assert_eq!(p.head_mm, 18.);
        assert_eq!(p.slot_mm, 1.5);
        assert_eq!(p.lip_mm, 0.5);
        assert_eq!(p.shank_mm, (87 + i) as f64 / 10.);
    }
    let p = PinRecipe {
        shank_mm: 9.2,
        ..Default::default()
    };
    let before = s.clone();
    Proposal::edit_pin(&s, "pin-3", p)
        .unwrap()
        .apply(&mut s)
        .unwrap();
    assert_eq!(before.parts[0..2], s.parts[0..2]);
    assert_eq!(before.parts[3..], s.parts[3..]);
}
#[test]
fn resolve_material_ranges_and_shared_speed() {
    let a = Some(Range { min: 50., max: 60. });
    let b = Some(Range { min: 55., max: 65. });
    let overlap = Range { min: 55., max: 60. };
    assert_eq!(
        resolve_bed(&[a, b], None),
        Ok(BedDecision::Propose {
            overlap,
            celsius: 55.
        })
    );
    assert_eq!(
        resolve_bed(&[a, b], Some(58.)),
        Ok(BedDecision::Confirmed {
            overlap,
            celsius: 58.
        })
    );
    assert!(resolve_bed(&[a, b], Some(62.)).is_err());
    assert!(resolve_bed(&[a, Some(Range { min: 70., max: 80. })], None).is_err());
    assert_eq!(
        resolve_bed(&[a, None], Some(59.)),
        Ok(BedDecision::Unknown {
            reviewed_celsius: Some(59.)
        })
    );
    assert_eq!(outer_wall_limit(&[Some(80.), Some(40.)]), Ok(Some(40.)));
}

#[test]
fn inlay_and_body_are_closed_and_fill_the_original_volume() {
    for mut part in Scene::pins().parts {
        part.placement.rotation_deg = 37.0;
        let full = assert_closed(part.placed_mesh().unwrap());
        let (body, inlay) = part.inlaid_pin().unwrap();
        let occupied = assert_closed(body) + assert_closed(inlay);
        assert!((full - occupied).abs() < 1e-7);
    }
}

#[test]
fn small_allowance_checks_new_operations_but_preserves_saved_recipes() {
    let scene = block_pair();
    let tiny = SolidBudget::from_bytes(64 * 1024);
    let opts = FitOptions::default();
    for edit in [
        combine(BooleanOp::Union),
        combine(BooleanOp::Cut),
        Edit::Split {
            id: "rack".into(),
            new_id: "upper".into(),
            axis: Axis::Z,
            offset_mm: 5.,
        },
    ] {
        let Err(reason) = Proposal::edit_with_budget(&scene, edit.clone(), &opts, tiny) else {
            panic!("new edit ignored the memory allowance")
        };
        assert!(
            reason.contains("Solid input exceeds the triangle limit."),
            "{reason}"
        );
        let mut stored = scene.clone();
        Proposal::edit(&scene, edit)
            .unwrap()
            .apply(&mut stored)
            .unwrap();
        let reshape = |shape| Edit::Reshape {
            id: "rack".into(),
            shape,
        };
        let mut shape = stored.parts[0].shape.clone();
        Proposal::edit_with_budget(&stored, reshape(shape.clone()), &opts, tiny).unwrap();
        match &mut shape {
            Shape::Boolean { tool_placement, .. } => tool_placement.xyz[0] += 0.25,
            Shape::Section { offset_mm, .. } => *offset_mm += 0.25,
            _ => panic!("expected a saved recipe"),
        }
        let Err(reason) = Proposal::edit_with_budget(&stored, reshape(shape), &opts, tiny) else {
            panic!("changed dimensions ignored the memory allowance")
        };
        assert!(reason.contains("triangle limit"), "{reason}");
        // A later move must replay the checked recipe even on a smaller machine.
        let mut placement = stored.parts[0].placement;
        placement.xyz[1] += 2.;
        let movement = Edit::Transform {
            id: "rack".into(),
            placement,
        };
        Proposal::edit_with_budget(&stored, movement, &opts, tiny).unwrap();
        assert_eq!(scene, block_pair());
    }
}

#[test]
fn a_larger_allowance_enables_detailed_joins_that_reopen_as_exact_meshes() {
    let mut scene = block_pair();
    let base = &mut scene.parts[0];
    base.shape = Shape::Sphere { diameter_mm: 6. };
    let ball = base.mesh().unwrap();
    let mut many = ball.clone();
    // Multiple shells, with the tool intersecting just the first.
    for i in 1..33 {
        let start = many.vertices.len() as u32;
        many.vertices.extend(
            ball.vertices
                .iter()
                .map(|&[x, y, z]| [x + 7. * i as f64, y, z]),
        );
        many.triangles
            .extend(ball.triangles.iter().map(|t| t.map(|v| v + start)));
    }
    assert!(many.triangles.len() > SolidBudget::default().input_triangles());
    base.shape = Shape::Mesh(many);
    scene.parts[1].shape = Shape::Box { size: [3., 8., 8.] };
    scene.parts[1].placement.xyz = [10.75, 6., -1.];
    assert!(Proposal::edit(&scene, combine(BooleanOp::Union)).is_err());
    let edit = Proposal::edit_with_budget(
        &scene,
        combine(BooleanOp::Union),
        &FitOptions::default(),
        SolidBudget::from_bytes(1024 * 1024 * 1024),
    )
    .unwrap();
    let Shape::Mesh(joined) = &edit.preview().parts[0].shape else {
        panic!("a recipe larger than the standard replay limits was saved")
    };
    let reopened: Scene =
        serde_json::from_slice(&serde_json::to_vec(edit.preview()).unwrap()).unwrap();
    let mesh = reopened.parts[0].mesh().unwrap();
    assert_eq!(mesh.triangles, joined.triangles);
    assert!(mesh.triangles.len() > 125_000);
    assert!(mesh.surface_issues().unwrap().is_empty());
}
