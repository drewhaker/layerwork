//! The Spice rack's second plate. A straight U channel runs along Y,
//! leaving an open end at the front and a mounting bore through its roof.
use layerwork_domain::{Mesh, Placement, Scene, Shape};
use std::f64::consts::{FRAC_PI_2, TAU};

const HALF_WIDTH: f64 = 8.5;
const HALF_DEPTH: f64 = 10.;
const HEIGHT: f64 = 12.;
const HALF_GAP: f64 = 5.8;
const CEILING: f64 = 9.4;
const BEVEL: f64 = 0.25;
const SIDES: usize = 32;

pub(super) fn arrange(scene: &mut Scene) {
    let mesh = end_clip();
    for (i, part) in scene.parts.iter_mut().enumerate() {
        part.name = format!("End clip {}", i + 1);
        part.shape = Shape::Mesh(mesh.clone());
        part.placement = Placement {
            xyz: [30. + 34. * (i % 3) as f64, 30. + 52. * (i / 3) as f64, 0.],
            rotation_deg: -24.,
            ..Default::default()
        };
    }
}

fn end_clip() -> Mesh {
    let mut mesh = Mesh {
        vertices: Vec::new(),
        triangles: Vec::new(),
    };
    let front = section(&mut mesh, -HALF_DEPTH, BEVEL);
    let start = section(&mut mesh, -HALF_DEPTH + BEVEL, 0.);
    let end = section(&mut mesh, HALF_DEPTH - BEVEL, 0.);
    let back = section(&mut mesh, HALF_DEPTH, BEVEL);
    for pair in front.windows(2) {
        quad(&mut mesh, pair[0][0], pair[0][1], pair[1][1], pair[1][0]);
    }
    for pair in back.windows(2) {
        quad(&mut mesh, pair[0][0], pair[1][0], pair[1][1], pair[0][1]);
    }

    let bridge = start.len() / 2 - 1;
    let last = start.len() - 1;
    for (a, b, has_bore) in [
        (&front, &start, false),
        (&start, &end, true),
        (&end, &back, false),
    ] {
        for i in 0..last {
            if i == bridge && has_bore {
                continue; // Replace the flat central span with the bored roof.
            }
            quad(&mut mesh, a[i][1], b[i][1], b[i + 1][1], a[i + 1][1]);
            quad(&mut mesh, a[i][0], a[i + 1][0], b[i + 1][0], b[i][0]);
        }
        quad(&mut mesh, a[0][0], b[0][0], b[0][1], a[0][1]);
        quad(&mut mesh, a[last][1], b[last][1], b[last][0], a[last][0]);
    }
    let corners = |side: usize| {
        [
            end[bridge][side],
            end[bridge + 1][side],
            start[bridge + 1][side],
            start[bridge][side],
        ]
    };
    roof(&mut mesh, corners(1), corners(0));
    mesh
}

fn vertex(mesh: &mut Mesh, p: [f64; 3]) -> u32 {
    let index = mesh.vertices.len() as u32;
    mesh.vertices.push(p);
    index
}

fn quad(mesh: &mut Mesh, a: u32, b: u32, c: u32, d: u32) {
    mesh.triangles.extend([[a, b, c], [a, c, d]]);
}

// Pair inside and outside vertices across the wall, from the right foot
// around both bends to the left foot. Inset the two end faces for a bevel.
fn section(mesh: &mut Mesh, y: f64, inset: f64) -> Vec<[u32; 2]> {
    let inside = HALF_GAP + inset;
    let outside = HALF_WIDTH - inset;
    let mut leg = vec![
        [[inside + BEVEL, inset], [outside - BEVEL, inset]],
        [[inside, BEVEL + inset], [outside, BEVEL + inset]],
    ];
    let inner = 0.75;
    let outer = 2.45;
    for step in 0..=8 {
        let (s, c) = (FRAC_PI_2 * f64::from(step) / 8.).sin_cos();
        leg.push([
            [
                HALF_GAP - inner + (inner + inset) * c,
                CEILING - inner + (inner + inset) * s,
            ],
            [
                HALF_WIDTH - outer + (outer - inset) * c,
                HEIGHT - outer + (outer - inset) * s,
            ],
        ]);
    }
    leg.push([[4.8, CEILING + inset], [4.8, HEIGHT - inset]]);
    leg.iter()
        .copied()
        .chain(leg.iter().rev().map(|pair| pair.map(|[x, z]| [-x, z])))
        .map(|pair| pair.map(|[x, z]| vertex(mesh, [x, y, z])))
        .collect()
}

fn roof(mesh: &mut Mesh, top: [u32; 4], bottom: [u32; 4]) {
    let bore = 3.6;
    let rings: [[u32; SIDES]; 4] = [
        (bore + BEVEL, HEIGHT),
        (bore, HEIGHT - BEVEL),
        (bore, CEILING + BEVEL),
        (bore + BEVEL, CEILING),
    ]
    .map(|(r, z)| {
        std::array::from_fn(|i| {
            let (s, c) = (TAU * i as f64 / SIDES as f64).sin_cos();
            vertex(mesh, [r * c, r * s, z])
        })
    });

    // A quadrant fans out to each corner of the rectangular bridge.
    // Join adjacent fans at the four cardinal points of the bore.
    for i in 0..SIDES {
        let j = (i + 1) % SIDES;
        let q = i / (SIDES / 4);
        mesh.triangles.push([top[q], rings[0][j], rings[0][i]]);
        mesh.triangles.push([bottom[q], rings[3][i], rings[3][j]]);
        if i.is_multiple_of(SIDES / 4) {
            let prev = (q + 3) % 4;
            mesh.triangles.push([top[prev], top[q], rings[0][i]]);
            mesh.triangles.push([bottom[prev], rings[3][i], bottom[q]]);
        }
        for pair in rings.windows(2) {
            quad(mesh, pair[0][i], pair[0][j], pair[1][j], pair[1][i]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn closed_outward_shell_has_one_through_hole() {
        let mesh = end_clip();
        mesh.validate().unwrap();
        assert!((250..=650).contains(&mesh.triangles.len()));
        let mut directed = HashSet::new();
        let mut volume = 0.;
        for &[a, b, c] in &mesh.triangles {
            for edge in [(a, b), (b, c), (c, a)] {
                assert!(directed.insert(edge));
            }
            let [a, b, c] = [a, b, c].map(|i| mesh.vertices[i as usize]);
            volume += a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]);
        }
        assert!(directed.iter().all(|&(i, j)| directed.contains(&(j, i))));
        // Euler characteristic zero, with the bore passing through the roof.
        assert_eq!(
            mesh.vertices.len() + mesh.triangles.len(),
            directed.len() / 2
        );
        assert!(
            (1700.0..1800.0).contains(&(volume / 6.)),
            "{} mm³",
            volume / 6.
        );
    }

    #[test]
    fn centered_clip_sits_flat_and_fits_the_six_clip_plate() {
        let mut scene = Scene::clips();
        let mesh = end_clip();
        scene.parts[0].placement = Placement::default();
        scene.parts[0].shape = Shape::Mesh(mesh.clone());
        let bounds = scene.parts[0].bounds().unwrap();
        assert_eq!(bounds.min, [-8.5, -10., 0.]);
        assert_eq!(bounds.max, [8.5, 10., 12.]);
        arrange(&mut scene);
        assert!(scene.fit().errors.is_empty());
    }
}
