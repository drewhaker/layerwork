use layerwork_domain::*;
use std::collections::HashMap;

fn assert_closed(mesh: Mesh) {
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
}
#[test]
fn sample_meshes_are_closed_and_fit_in_their_original_orientation() {
    for scene in [Scene::rack(), Scene::pins(), Scene::clips()] {
        assert_eq!(scene.fit().errors, Vec::<String>::new());
        for p in scene.parts {
            assert_closed(p.mesh().unwrap())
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
    s.parts[1].placement.xyz[0] = 11.;
    s.spacing_mm = 1.;
    assert!(s.fit().errors.is_empty());
    let opt = FitOptions {
        brim_mm: 1.,
        reserved: vec![([6., 6.], [7., 7.])],
    };
    assert!(s.fit_with(&opt).errors.join(" ").contains("reserved"));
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
