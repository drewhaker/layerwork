use glam::DVec3;
use golf_boolmesh::prelude::Manifold;
use layerwork_domain::{Mesh, Scene};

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
            assert!((volume(&body) + volume(&number) - volume(&original)).abs() < 1e-7);
        }
    }
}
