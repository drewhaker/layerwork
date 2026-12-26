use glam::{DQuat, DVec3};
use layerwork_domain::*;
use std::collections::HashSet;

fn part(shape: Shape) -> Part {
    Part {
        id: "body".into(),
        name: "Fixture".into(),
        material: "pla".into(),
        placement: Placement {
            xyz: [33.17, 101.234, 3.2],
            rotation_deg: 31.,
            ..Default::default()
        },
        shape,
    }
}

fn volume(mesh: &Mesh) -> f64 {
    let origin = DVec3::from_array(mesh.vertices[0]);
    mesh.triangles
        .iter()
        .map(|ids| {
            let [a, b, c] = ids.map(|id| DVec3::from_array(mesh.vertices[id as usize]) - origin);
            a.dot(b.cross(c)) / 6.
        })
        .sum()
}

type Facet = [[u64; 3]; 3];

// Compare exact coordinates, independently of vertex and triangle numbering.
// Also check winding, edge multiplicity, side of the plane and surface area.
fn check(mesh: &Mesh, k: usize, cut: f64, normal: f64) -> (Vec<Facet>, f64) {
    mesh.validate().unwrap();
    assert!(volume(mesh) > 0.);
    assert!(mesh.vertices.iter().all(|p| normal * (cut - p[k]) >= 0.));
    let mut edges = HashSet::new();
    let mut cap = Vec::new();
    let mut area = 0.;
    for &[a, b, c] in &mesh.triangles {
        for edge in [(a, b), (b, c), (c, a)] {
            assert!(edges.insert(edge));
        }
        let points = [a, b, c].map(|id| mesh.vertices[id as usize]);
        if points.iter().all(|p| p[k] == cut) {
            let [a, b, c] = points.map(DVec3::from_array);
            let signed = (b - a).cross(c - a)[k] * 0.5;
            assert!(signed * normal > 0.);
            area += signed.abs();
            let mut signature = points.map(|p| p.map(f64::to_bits));
            signature.sort();
            cap.push(signature);
        }
    }
    assert!(edges.iter().all(|&(a, b)| edges.contains(&(b, a))));
    assert!(!cap.is_empty());
    cap.sort();
    (cap, area)
}

fn inspect(part: &Part, axis: Axis, offset: f64) -> (f64, f64) {
    let original = part.clone();
    let source = part.placed_mesh().unwrap();
    let bounds = part.bounds().unwrap();
    let k = match axis {
        Axis::X => 0,
        Axis::Y => 1,
        Axis::Z => 2,
    };
    let cut = bounds.min[k] + offset;
    let (lower, upper) = part.color_regions(axis, offset).unwrap();
    let (a, area) = check(&lower, k, cut, 1.);
    let (b, _) = check(&upper, k, cut, -1.);
    assert_eq!(a, b);
    assert_eq!(&original, part);
    let total = volume(&source);
    assert!((total - volume(&lower) - volume(&upper)).abs() < total * 1e-9);
    for i in 0..3 {
        let values = lower.vertices.iter().chain(&upper.vertices).map(|p| p[i]);
        assert_eq!(values.clone().fold(f64::INFINITY, f64::min), bounds.min[i]);
        assert_eq!(values.fold(f64::NEG_INFINITY, f64::max), bounds.max[i]);
    }
    (volume(&lower) / total, area)
}

#[test]
fn translated_rotated_and_tilted_cuts_remain_registered_in_printer_coordinates() {
    let shape = Shape::Box {
        size: [22., 13., 7.],
    };
    for angle in [0., 31., 90.] {
        let mut body = part(shape.clone());
        body.placement.rotation_deg = angle;
        if angle == 31. {
            body.shape = Shape::Oriented {
                source: Box::new(shape.clone()),
                xyzw: DQuat::from_rotation_x(0.7).to_array(),
            };
        }
        let sizes = body.bounds().unwrap().size();
        for (k, axis) in [Axis::X, Axis::Y, Axis::Z].into_iter().enumerate() {
            let (ratio, _) = inspect(&body, axis, sizes[k] * 0.5);
            assert!((ratio - 0.5).abs() < 1e-10);
            inspect(&body, axis, sizes[k] * 0.27891);
        }
    }
}

fn drilled_block() -> Part {
    part(Shape::Boolean {
        base: Box::new(Shape::Box {
            size: [16., 12., 10.],
        }),
        tool: Box::new(Shape::Cylinder {
            diameter_mm: 4.,
            height_mm: 12.,
        }),
        tool_placement: Placement {
            xyz: [8., 6., -1.],
            rotation_deg: 0.,
            ..Default::default()
        },
        op: BooleanOp::Cut,
    })
}

#[test]
fn caps_preserve_through_holes_and_disconnected_contours() {
    let drilled = drilled_block();
    let (ratio, area) = inspect(&drilled, Axis::Z, 4.25);
    let bore = 64. * 2. * (std::f64::consts::TAU / 64.).sin();
    assert!((area - (16. * 12. - bore)).abs() < 1e-9);
    assert!((ratio - 0.425).abs() < 1e-10);
    let mut rack = part(Shape::Mesh(
        import_stl(include_bytes!("../../../fixtures/spice-rack.stl"), 1.).unwrap(),
    ));
    rack.placement.rotation_deg = 0.;
    let (ratio, area) = inspect(&rack, Axis::X, 110.);
    assert!((ratio - 0.5).abs() < 1e-10);
    // The STL has a 4 mm floor, a 32 mm rear wall and two 4 mm side walls.
    assert!((area - (106. * 4. + 4. * 32.)).abs() < 1e-9);
    let (_, walls) = inspect(&rack, Axis::Z, 10.);
    assert!((walls - (2. * 106. * 4. + 220. * 4.)).abs() < 1e-9);
    let (_, islands) = inspect(&two_cubes([20., 0., 0.]), Axis::Z, 5.);
    assert!((islands - 200.).abs() < 1e-9);
    inspect(&part(Shape::Pin(PinRecipe::default())), Axis::Z, 8.);
}

#[test]
fn cuts_can_follow_existing_equator_edges_and_weld_unindexed_meshes() {
    let ball = part(Shape::Sphere { diameter_mm: 20. });
    let (ratio, _) = inspect(&ball, Axis::Z, 10.);
    assert!((ratio - 0.5).abs() < 1e-10);
    let mut body = part(Shape::Cylinder {
        diameter_mm: 15.,
        height_mm: 9.,
    });
    let indexed = body.mesh().unwrap();
    let vertices = indexed
        .triangles
        .iter()
        .flatten()
        .map(|&id| indexed.vertices[id as usize])
        .collect::<Vec<_>>();
    let triangles = (0..vertices.len() as u32)
        .step_by(3)
        .map(|i| [i, i + 1, i + 2])
        .collect();
    body.shape = Shape::Mesh(Mesh {
        vertices,
        triangles,
    });
    let x = body.bounds().unwrap().size()[0] * 0.5;
    let (ratio, _) = inspect(&body, Axis::X, x);
    assert!((ratio - 0.5).abs() < 1e-10);
    assert_eq!(
        body.color_regions(Axis::X, x),
        body.color_regions(Axis::X, x)
    );
}

fn two_cubes(shift: [f64; 3]) -> Part {
    let mut cube = part(Shape::Box { size: [10.; 3] });
    cube.placement = Placement::default();
    let mut mesh = cube.mesh().unwrap();
    let count = mesh.vertices.len() as u32;
    let other = cube.mesh().unwrap();
    mesh.vertices.extend(
        other
            .vertices
            .into_iter()
            .map(|point| std::array::from_fn(|i| point[i] + shift[i])),
    );
    mesh.triangles.extend(
        other
            .triangles
            .into_iter()
            .map(|ids| ids.map(|i| i + count)),
    );
    cube.shape = Shape::Mesh(mesh);
    cube
}

#[test]
fn invalid_planes_gaps_flat_shelves_and_crossing_contours_are_rejected() {
    let body = part(Shape::Box { size: [10.; 3] });
    for distance in [f64::NAN, f64::INFINITY, -1., 0., 1e-7, 10. - 1e-7, 10., 11.] {
        assert!(body.color_regions(Axis::Z, distance).is_err());
    }
    let separated = two_cubes([20., 0., 0.]);
    for distance in [10., 15., 20.] {
        assert!(separated.color_regions(Axis::X, distance).is_err());
    }
    let shoulder = part(Shape::Pin(PinRecipe::default()));
    for height in [2., 6.] {
        assert!(shoulder.color_regions(Axis::Z, height).is_err());
    }
    let crossing = two_cubes([5., 5., 0.]);
    assert!(crossing.color_regions(Axis::Z, 5.).is_err());
}

#[test]
fn reject_open_inverted_and_nonmanifold_sources_without_mutating_them() {
    let body = part(Shape::Box { size: [10.; 3] });
    let mut open = body.mesh().unwrap();
    open.triangles.pop();
    let mut flipped = body.mesh().unwrap();
    flipped.triangles[0].swap(1, 2);
    let mut inverted = body.mesh().unwrap();
    for triangle in &mut inverted.triangles {
        triangle.swap(1, 2);
    }
    let mut duplicate = body.mesh().unwrap();
    duplicate.triangles.push(duplicate.triangles[0]);
    for mesh in [open, flipped, inverted, duplicate] {
        let body = part(Shape::Mesh(mesh));
        let old = body.clone();
        assert!(body.color_regions(Axis::Z, 5.).is_err());
        assert_eq!(body, old);
    }
    let touching_at_one_vertex = two_cubes([10.; 3]);
    assert!(touching_at_one_vertex.color_regions(Axis::X, 5.).is_err());
}

/// Check the common faces of each adjacent pair in world coordinates, and
/// verify that adding boundaries cannot move a previously requested seam.
fn check_bands(body: &Part, axis: Axis, offsets: &[f64]) -> (Vec<Mesh>, Vec<f64>) {
    let original = body.clone();
    let source = body.placed_mesh().unwrap();
    let bounds = body.bounds().unwrap();
    let k = match axis {
        Axis::X => 0,
        Axis::Y => 1,
        Axis::Z => 2,
    };
    let bands = body.color_bands(axis, offsets).unwrap();
    assert_eq!(bands.len(), offsets.len() + 1);
    let mut areas = Vec::new();
    for (&offset, pair) in offsets.iter().zip(bands.windows(2)) {
        let plane = bounds.min[k] + offset;
        let (a, area) = check(&pair[0], k, plane, 1.);
        let (b, _) = check(&pair[1], k, plane, -1.);
        assert_eq!(a, b, "adjacent regions must have identical interfaces");
        let (single, _) = body.color_regions(axis, offset).unwrap();
        let (independent, _) = check(&single, k, plane, 1.);
        assert_eq!(a, independent);
        areas.push(area);
    }
    assert_eq!(body, &original);
    let total = volume(&source);
    assert!((bands.iter().map(volume).sum::<f64>() - total).abs() < total * 1e-9);
    for i in 0..3 {
        let values = bands.iter().flat_map(|m| &m.vertices).map(|p| p[i]);
        assert_eq!(values.clone().fold(f64::INFINITY, f64::min), bounds.min[i]);
        assert_eq!(values.fold(f64::NEG_INFINITY, f64::max), bounds.max[i]);
    }
    (bands, areas)
}

#[test]
fn multi_color_cuts_use_the_placed_minimum_on_every_axis() {
    let body = part(Shape::Oriented {
        source: Box::new(Shape::Box {
            size: [22., 13., 7.],
        }),
        xyzw: DQuat::from_rotation_x(0.7).to_array(),
    });
    let size = body.bounds().unwrap().size();
    for (k, axis) in [Axis::X, Axis::Y, Axis::Z].into_iter().enumerate() {
        let offsets = [0.19, 0.5, 0.81].map(|fraction| size[k] * fraction);
        let (bands, _) = check_bands(&body, axis, &offsets);
        for i in 0..2 {
            assert!((volume(&bands[i]) - volume(&bands[3 - i])).abs() < 1e-8);
        }
        assert_eq!(bands, body.color_bands(axis, &offsets).unwrap());
    }
    let (low, high) = body.color_regions(Axis::X, 4.).unwrap();
    assert_eq!(body.color_bands(Axis::X, &[4.]).unwrap(), [low, high]);
}

#[test]
fn each_band_preserves_drilled_holes_and_isolated_islands() {
    let drilled = drilled_block();
    let (bands, areas) = check_bands(&drilled, Axis::Z, &[1.5, 5.5, 7.]);
    let expected = 16. * 12. - 64. * 2. * (std::f64::consts::TAU / 64.).sin();
    assert!(areas.iter().all(|area| (area - expected).abs() < 1e-9));
    for (mesh, height) in bands.iter().zip([1.5, 4., 1.5, 3.]) {
        assert!((volume(mesh) - expected * height).abs() < 1e-9);
    }
    let (bands, areas) = check_bands(&two_cubes([20., 0., 0.]), Axis::Z, &[2., 6.]);
    assert_eq!(bands.len(), 3);
    assert!(areas.iter().all(|area| (area - 200.).abs() < 1e-9));
    let sphere = part(Shape::Sphere { diameter_mm: 20. });
    check_bands(&sphere, Axis::Z, &[3.5, 10., 16.5]);
}

#[test]
fn one_invalid_boundary_rejects_the_entire_color_request() {
    let body = part(Shape::Box { size: [10.; 3] });
    let original = body.clone();
    for offsets in [
        &[][..],
        &[1., 3., 6., 8.],
        &[1., 4., 4.],
        &[2., 6., 1.],
        &[2., 2. + FIT_EPSILON / 10.],
        &[0., 2.],
        &[-0.1, 3.],
        &[3., 10.],
        &[3., 11.],
        &[2., f64::NAN, 6.],
        &[2., f64::INFINITY],
    ] {
        assert!(body.color_bands(Axis::Z, offsets).is_err(), "{offsets:?}");
    }
    assert_eq!(body, original);
    let pin = part(Shape::Pin(PinRecipe::default()));
    assert!(pin.color_bands(Axis::Z, &[1., 2., 7.]).is_err());
    let islands = two_cubes([20., 0., 0.]);
    assert!(islands.color_bands(Axis::X, &[5., 15., 25.]).is_err());
}

#[test]
fn a_band_must_survive_single_precision_at_its_actual_bed_position() {
    let mut body = part(Shape::Box {
        size: [32., 21., 14.],
    });
    body.placement = Placement {
        xyz: [205., 167., 32.],
        rotation_deg: 0.,
        ..Default::default()
    };
    let original = body.clone();
    let offsets = [16., 16.000004];
    // These are distinct f64 coordinates above the geometric tolerance,
    // but Studio would load both X positions as exactly 221 mm.
    assert!(offsets[1] - offsets[0] > FIT_EPSILON);
    assert_eq!((205. + offsets[0]) as f32, (205. + offsets[1]) as f32);
    assert!(body
        .color_bands(Axis::X, &offsets)
        .unwrap_err()
        .contains("precision"));
    assert_eq!(body, original);
    let (bands, _) = check_bands(&body, Axis::X, &[16., 16.4]);
    assert!((volume(&bands[1]) - 21. * 14. * 0.4).abs() < 1e-8);
}

#[test]
fn ordinary_width_bands_can_still_cut_too_close_to_a_rotated_vertex() {
    let mut body = part(Shape::Cylinder {
        diameter_mm: 17.,
        height_mm: 31.,
    });
    body.placement = Placement {
        xyz: [130., 57., 0.],
        rotation_deg: 90.00001,
        ..Default::default()
    };
    let width = body.bounds().unwrap().size()[0];
    let offsets = [0.25, 0.5, 0.75].map(|f| width * f);
    assert!(body
        .color_bands(Axis::X, &offsets)
        .unwrap_err()
        .contains("precision"));
    // Moving the central boundary off the almost-tangent edge restores
    // watertight, registered regions without changing the cylinder.
    check_bands(&body, Axis::X, &[offsets[0], offsets[1] + 0.1, offsets[2]]);
}

#[test]
fn four_colors_on_tilted_clip_rack_and_hollow_parts_keep_every_seam_registered() {
    let rack = import_stl(include_bytes!("../../../fixtures/spice-rack.stl"), 1.).unwrap();
    let shapes = [
        Scene::clips().parts[4].shape.clone(),
        Shape::Mesh(rack),
        drilled_block().shape,
        Shape::Extrude {
            outline: vec![
                [0., 0.],
                [20., 0.],
                [20., 30.],
                [15., 30.],
                [15., 10.],
                [5., 10.],
                [5., 20.],
                [0., 20.],
            ],
            height_mm: 18.,
        },
    ];
    for shape in shapes {
        let mut body = part(Shape::Oriented {
            source: Box::new(shape),
            xyzw: DQuat::from_euler(glam::EulerRot::XYZ, 0.24, 0.13, 0.18).to_array(),
        });
        body.placement.rotation_deg = -5.15252;
        let minimum = body.bounds().unwrap().min;
        for (k, origin) in [10.625, 11.05, 0.].into_iter().enumerate() {
            body.placement.xyz[k] += origin - minimum[k];
        }
        let bounds = body.bounds().unwrap();
        for (k, axis) in [Axis::X, Axis::Y, Axis::Z].into_iter().enumerate() {
            let offsets = [0.18, 0.43, 0.71903].map(|f| bounds.size()[k] * f);
            let (bands, _) = check_bands(&body, axis, &offsets);
            assert!(bands.iter().all(|m| m
                .vertices
                .iter()
                .flatten()
                .all(|v| *v >= -FIT_EPSILON && *v <= 256.)));
        }
    }
}

#[test]
fn reversed_islands_are_rejected_while_a_true_internal_cavity_stays_empty() {
    let inverted = |shift: [f64; 3]| {
        let mut p = two_cubes([0.; 3]);
        let Shape::Mesh(mesh) = &mut p.shape else {
            unreachable!()
        };
        let half = mesh.vertices.len() / 2;
        for point in &mut mesh.vertices[half..] {
            *point = std::array::from_fn(|i| point[i] * 0.2 + shift[i]);
        }
        let half = mesh.triangles.len() / 2;
        for t in &mut mesh.triangles[half..] {
            t.swap(1, 2);
        }
        p
    };
    // The plane crosses only the larger, outward-facing component.
    let outside = inverted([20., 4., 4.]);
    assert!(outside.color_regions(Axis::X, 5.).is_err());
    let inside = inverted([4.; 3]);
    let (bands, areas) = check_bands(&inside, Axis::X, &[2., 5., 8.]);
    assert_eq!(areas, [100., 96., 100.]);
    for (band, expected) in bands.iter().zip([200., 296., 296., 200.]) {
        assert!((volume(band) - expected).abs() < 1e-9);
    }
    let (whole, _) = inspect(&inside, Axis::X, 2.);
    assert!((whole - 200. / 992.).abs() < 1e-9);
}
