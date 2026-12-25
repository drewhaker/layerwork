use super::{Builder, Mesh, PI, TAU};

const SEGMENTS: usize = 64;
const SKETCH_LIMIT: usize = 1024;
type Point = [f64; 2];

fn dimension(v: f64) -> Result<(), String> {
    if (0.001..=1e6).contains(&v) {
        Ok(())
    } else {
        Err("Enter a dimension between 0.001 and 1,000,000 mm".into())
    }
}

fn circle(radius: f64) -> Vec<Point> {
    (0..SEGMENTS)
        .map(|i| {
            let (sin, cos) = (i as f64 * TAU / SEGMENTS as f64).sin_cos();
            [radius * cos, radius * sin]
        })
        .collect()
}

pub(crate) fn cylinder(diameter: f64, height: f64) -> Result<Mesh, String> {
    dimension(diameter)?;
    dimension(height)?;
    let outline = circle(diameter / 2.);
    let mut b = Builder::new();
    let base = b.ring(&outline, 0.);
    let top = b.ring(&outline, height);
    b.sides(&base, &top);
    b.cap(&base, false);
    b.cap(&top, true);
    b.mesh.validate()?;
    Ok(b.mesh)
}

pub(crate) fn sphere(diameter: f64) -> Result<Mesh, String> {
    dimension(diameter)?;
    let r = diameter / 2.;
    let mut b = Builder::new();
    let south = b.vertex([0., 0., 0.]);
    let north = b.vertex([0., 0., diameter]);
    let mut lower = Vec::new();
    for band in 1..SEGMENTS / 2 {
        let (sin, cos) = (band as f64 * TAU / SEGMENTS as f64 - PI / 2.).sin_cos();
        let upper = b.ring(&circle(r * cos), r * (1. + sin));
        if lower.is_empty() {
            for i in 0..SEGMENTS {
                b.mesh
                    .triangles
                    .push([south, upper[(i + 1) % SEGMENTS], upper[i]]);
            }
        } else {
            b.sides(&lower, &upper);
        }
        lower = upper;
    }
    for i in 0..SEGMENTS {
        b.mesh
            .triangles
            .push([north, lower[i], lower[(i + 1) % SEGMENTS]]);
    }
    b.mesh.validate()?;
    Ok(b.mesh)
}

pub(crate) fn cross(a: Point, b: Point, c: Point) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn intersects(a: Point, b: Point, c: Point, d: Point) -> bool {
    // Test the projected extents as well as orientations to distinguish disjoint
    // edges on one line from a repeated vertex or an overlapping segment.
    (0..2).all(|i| a[i].min(b[i]) <= c[i].max(d[i]) && c[i].min(d[i]) <= a[i].max(b[i]))
        && cross(a, b, c) * cross(a, b, d) <= 0.
        && cross(c, d, a) * cross(c, d, b) <= 0.
}

fn validated_outline(input: &[Point]) -> Result<Vec<Point>, String> {
    if !(3..=SKETCH_LIMIT).contains(&input.len())
        || input
            .iter()
            .flatten()
            .any(|v| !v.is_finite() || v.abs() > 1e6)
    {
        return Err(format!(
            "Use 3 to {SKETCH_LIMIT} finite sketch points within ±1,000,000 mm"
        ));
    }
    let n = input.len();
    let mut area = 0.;
    for i in 0..n {
        let a = input[i];
        let b = input[(i + 1) % n];
        if cross(a, b, input[(i + 2) % n]).abs() < 1e-11 {
            return Err("Remove duplicate points or intermediate points on a straight edge".into());
        }
        area += cross(input[0], a, b);
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            if intersects(a, b, input[j], input[(j + 1) % n]) {
                return Err(format!("Sketch edges {} and {} intersect", i + 1, j + 1));
            }
        }
    }
    if area.abs() < 1e-11 {
        return Err("Sketch area is too small".into());
    }
    let mut points = input.to_vec();
    if area < 0. {
        points.reverse();
    }
    Ok(points)
}

pub(crate) fn extrude(input: &[Point], height: f64) -> Result<Mesh, String> {
    dimension(height)?;
    let outline = validated_outline(input)?;
    let indices = earcutr::earcut(outline.as_flattened(), &[], 2)
        .map_err(|_| "Cannot triangulate this sketch")?;
    if indices.len() != 3 * (outline.len() - 2) {
        return Err("Could not close this sketch. Check narrow corners and overlaps".into());
    }
    let mut b = Builder::new();
    let base = b.ring(&outline, 0.);
    let top = b.ring(&outline, height);
    b.sides(&base, &top);
    for &[i, j, k] in indices.as_chunks::<3>().0 {
        b.mesh.triangles.push([base[k], base[j], base[i]]);
        b.mesh.triangles.push([top[i], top[j], top[k]]);
    }
    b.mesh.validate()?;
    Ok(b.mesh)
}
