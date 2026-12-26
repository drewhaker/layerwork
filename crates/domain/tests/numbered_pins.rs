use glam::{DVec2, DVec3};
use golf_boolmesh::prelude::Manifold;
use layerwork_domain::{Mesh, Part, PinRecipe, Placement, Scene, Shape};
use std::collections::HashSet;

fn volume(mesh: &Mesh) -> f64 {
    let origin = DVec3::from_array(mesh.vertices[0]);
    mesh.triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| DVec3::from_array(mesh.vertices[i as usize]) - origin);
            a.dot(b.cross(c))
        })
        .sum::<f64>()
        / 6.
}

fn check_solid(mesh: &Mesh) {
    mesh.validate().unwrap();
    let indices: Vec<_> = mesh
        .triangles
        .as_flattened()
        .iter()
        .map(|&i| i as usize)
        .collect();
    let solid = Manifold::new(mesh.vertices.as_flattened(), &indices).unwrap();
    assert!(solid.is_manifold());
    assert!(volume(mesh) > 0.);

    // A disconnected island is also a valid manifold. Require one piece.
    let mut neighbors = vec![vec![]; mesh.vertices.len()];
    for &[a, b, c] in &mesh.triangles {
        for (i, j) in [(a, b), (b, c), (c, a)] {
            neighbors[i as usize].push(j as usize);
        }
    }
    let mut seen = HashSet::new();
    let mut stack = vec![0];
    while let Some(i) = stack.pop() {
        if seen.insert(i) {
            stack.extend(&neighbors[i]);
        }
    }
    assert_eq!(seen.len(), mesh.vertices.len());

    // Studio reads single precision coordinates.
    let mut rounded = mesh.clone();
    let mut points = HashSet::new();
    for p in &mut rounded.vertices {
        *p = p.map(|v| f64::from(v as f32));
        assert!(points.insert(p.map(f64::to_bits)));
    }
    rounded.validate().unwrap();
}

#[test]
fn every_digit_partitions_every_sample_pin() {
    for mut part in Scene::pins().parts {
        part.placement.rotation_deg = 63.;
        let original = part.placed_mesh().unwrap();
        for digit in 1..=5 {
            let (body, number) = part.numbered_pin(digit).unwrap();
            check_solid(&body);
            check_solid(&number);
            let placed = Part {
                shape: Shape::Mesh(body.clone()),
                placement: Placement::default(),
                ..part.clone()
            };
            assert_eq!(placed.bounds(), part.bounds());
            assert!((volume(&body) + volume(&number) - volume(&original)).abs() < 1e-7);
        }
    }
}

fn local_pin() -> Part {
    let mut pin = Scene::pins().parts.remove(2);
    pin.placement = Placement::default();
    pin
}

#[test]
fn only_the_original_facet_planes_are_exposed_and_all_contacts_match() {
    let part = local_pin();
    let original = part.mesh().unwrap();
    let panels = original
        .triangles
        .iter()
        .filter_map(|t| {
            let [a, b, c] = t.map(|i| DVec3::from_array(original.vertices[i as usize]));
            let normal = (b - a).cross(c - a).normalize();
            (normal.x < 0. && normal.z.abs() < 1e-10 && a.x < 0.).then_some((a, normal))
        })
        .collect::<Vec<_>>();
    for digit in 1..=5 {
        let (body, number) = part.numbered_pin(digit).unwrap();
        let surfaces = body
            .triangles
            .iter()
            .map(|t| t.map(|i| body.vertices[i as usize].map(f64::to_bits)))
            .collect::<HashSet<_>>();
        for &[x, y, z] in &number.vertices {
            assert!(x < -1.8 && (4.8..=10.2).contains(&z));
            let r = x.hypot(y);
            assert!((4.43..=4.4500001).contains(&r) || (3.83..=3.8500001).contains(&r));
        }
        for t in &number.triangles {
            let face = t.map(|i| number.vertices[i as usize]);
            if face.iter().all(|[x, y, _]| x.hypot(*y) > 4.4) {
                assert!(panels
                    .iter()
                    .any(|(a, n)| face
                        .iter()
                        .all(|&p| (DVec3::from_array(p) - a).dot(*n).abs() < 1e-10)));
            } else {
                let [a, b, c] = face.map(|p| p.map(f64::to_bits));
                assert!([[a, c, b], [c, b, a], [b, a, c]]
                    .iter()
                    .any(|t| surfaces.contains(t)));
            }
        }
    }
}

#[test]
fn front_view_has_upright_distinct_numbers_and_an_open_four() {
    for (digit, stroke, second_stroke, gap) in [
        (1, [0.1, 2.8], [-1., 4.45], [1., 4.45]),
        (2, [1.3, 3.8], [-1.1, 0.4], [1.2, 1.35]),
        (3, [0., 2.7], [1.3, 1.5], [-1.3, 2.7]),
        (4, [0.85, 0.45], [-1.1, 1.55], [-0.2, 2.8]),
        (5, [-1.3, 3.9], [1.3, 1.4], [1.3, 3.9]),
    ] {
        let (_, number) = local_pin().numbered_pin(digit).unwrap();
        let colored = |[right, up]: [f64; 2]| {
            let p = DVec2::new(right, 4.8 + up);
            number.triangles.iter().any(|t| {
                let face = t.map(|i| number.vertices[i as usize]);
                if face.iter().any(|[x, y, _]| x.hypot(*y) < 4.4) {
                    return false;
                }
                let [a, b, c] = face.map(|[_, y, z]| DVec2::new(-y, z));
                [(a, b), (b, c), (c, a)]
                    .iter()
                    .all(|&(i, j)| (j - i).perp_dot(p - i) >= -1e-10)
            })
        };
        assert!(
            colored(stroke) && colored(second_stroke) && !colored(gap),
            "digit {digit}"
        );
    }
}

#[test]
fn both_volumes_follow_edited_dimensions_and_placement() {
    for (shank_mm, slot_mm) in [(6.25, 2.), (7.6, 1.1), (12.8, 2.8), (16., 4.)] {
        let mut part = local_pin();
        part.shape = Shape::Pin(PinRecipe {
            shank_mm,
            slot_mm,
            lip_mm: 0.8,
            head_mm: shank_mm + 7.,
        });
        let (body, number) = part.numbered_pin(4).unwrap();
        check_solid(&body);
        check_solid(&number);
        assert!((volume(&body) + volume(&number) - volume(&part.mesh().unwrap())).abs() < 1e-7);
        part.placement = Placement {
            xyz: [234.25, 199.2, 2.7],
            rotation_deg: -47.5,
            ..Default::default()
        };
        let place = |mesh| {
            Part {
                shape: Shape::Mesh(mesh),
                ..part.clone()
            }
            .placed_mesh()
            .unwrap()
        };
        assert_eq!(part.numbered_pin(4).unwrap(), (place(body), place(number)));
    }
}

#[test]
fn reject_non_pins_invalid_inputs_and_insufficient_backing() {
    assert!(Scene::rack().parts[0].numbered_pin(3).is_err());
    let mut part = local_pin();
    for digit in [0, 6, 255] {
        assert!(part.numbered_pin(digit).is_err());
    }
    part.placement.rotation_deg = f64::INFINITY;
    assert!(part.numbered_pin(2).is_err());
    part.placement = Placement::default();
    for (shank_mm, slot_mm) in [(5., 2.), (8.9, 6.5)] {
        part.shape = Shape::Pin(PinRecipe {
            shank_mm,
            slot_mm,
            ..Default::default()
        });
        assert!(part.mesh().is_ok());
        assert!(part.numbered_pin(4).unwrap_err().contains("backing"));
    }
    part.shape = Shape::Pin(PinRecipe {
        head_mm: f64::NAN,
        ..Default::default()
    });
    assert!(part.numbered_pin(1).is_err());
}
