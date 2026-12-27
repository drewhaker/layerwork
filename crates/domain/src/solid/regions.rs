//! A color boundary needs the same triangles on both sides. Independent
//! boolean sections can simplify collinear boundary vertices differently.
use super::{cut_coordinate, signed_volume};
use crate::{mesh::Builder, Axis, Mesh, Part, FIT_EPSILON};
use glam::DVec3;
use spade::{ConstrainedDelaunayTriangulation, Point2, Triangulation};
use std::collections::{HashMap, HashSet};

const CLOSED: &str = "Color regions need a closed, outward-facing mesh with consistent edges";
const AMBIGUOUS: &str =
    "Move the color plane away from flat faces, tangencies or overlapping contours";
const BUDGET: &str = "Color region exceeds the triangle budget. Simplify the source mesh.";
type Point = [f64; 3];
const MAX_BANDS: usize = 4;
const MAX_REGION_TRIANGLES: usize = 250_000;

impl Part {
    /// Cut in printer coordinates, offset from the placed part's minimum on
    /// the selected axis. Both meshes retain the original placement. The
    /// lower mesh ends at the plane and the upper mesh starts there.
    pub fn color_regions(&self, axis: Axis, offset_mm: f64) -> Result<(Mesh, Mesh), String> {
        let [lower, upper] = self
            .color_bands(axis, &[offset_mm])?
            .try_into()
            .map_err(|_| "A single color boundary requires two regions")?;
        Ok((lower, upper))
    }

    /// Form two to four contiguous bands in increasing printer-axis order.
    /// Each offset is in mm from the minimum of the original placed part.
    /// Every shared interface is triangulated once, with opposite winding
    /// on the two volumes. No region is translated or reseated on the bed.
    pub fn color_bands(&self, axis: Axis, offsets_mm: &[f64]) -> Result<Vec<Mesh>, String> {
        if !(1..MAX_BANDS).contains(&offsets_mm.len()) {
            return Err("Choose one to three color boundaries".into());
        }
        let mut source = self.placed_mesh()?;
        if source.triangles.len() > MAX_REGION_TRIANGLES {
            return Err("Color regions support up to 250,000 triangles per part. Choose a simpler mesh or apply one color to the whole part.".into());
        }
        let bounds = source.extents();
        let planes = offsets_mm
            .iter()
            .map(|&offset| cut_coordinate(bounds, axis, offset))
            .collect::<Result<Vec<_>, _>>()?;
        if planes
            .windows(2)
            .any(|pair| pair[1] - pair[0] <= FIT_EPSILON)
        {
            return Err(
                "Use increasing color offsets with a distinct region between each pair".into(),
            );
        }
        let k = axis.index();
        let original = signed_volume(&source);
        // Weld exact duplicate positions from triangle soups. Snap only at
        // floating point roundoff, e.g. a vertex rotated through 90 degrees.
        let scale = bounds.min[k].abs().max(bounds.max[k].abs()).max(1.);
        let tolerance = (scale * f64::EPSILON * 16.).max(1e-12);
        weld(&mut source, k, &planes, tolerance);
        check_solid(&source)?;
        check_shells(&source)?;

        let mut bands = (0..=planes.len())
            .map(|_| Builder::new())
            .collect::<Vec<_>>();
        for indices in &source.triangles {
            let points = indices.map(|i| source.vertices[i as usize]);
            clip(points, k, &planes, &mut bands)?;
        }
        for (i, &plane) in planes.iter().enumerate() {
            let (before, after) = bands.split_at_mut(i + 1);
            cap(&mut before[i], &mut after[0], k, plane)?;
        }
        let mut volume = 0.;
        let mut extent = crate::Bounds {
            min: [f64::INFINITY; 3],
            max: [f64::NEG_INFINITY; 3],
        };
        let mut regions = Vec::with_capacity(bands.len());
        let mut start = bounds.min[k];
        for (i, band) in bands.into_iter().enumerate() {
            let end = planes.get(i).copied().unwrap_or(bounds.max[k]);
            volume += check_solid(&band.mesh)?;
            check_precision(&band.mesh)?;
            let b = band.mesh.extents();
            if b.min[k] != start || b.max[k] != end {
                return Err("The color boundary does not meet both neighboring regions".into());
            }
            for dim in 0..3 {
                extent.min[dim] = extent.min[dim].min(b.min[dim]);
                extent.max[dim] = extent.max[dim].max(b.max[dim]);
            }
            regions.push(band.mesh);
            start = end;
        }
        if extent != bounds || (volume - original).abs() > original * 1e-8 {
            return Err("The color regions would change the part bounds or volume".into());
        }
        Ok(regions)
    }
}

fn weld(source: &mut Mesh, k: usize, planes: &[f64], tolerance: f64) {
    let mut welded = Builder::new();
    let remap = source
        .vertices
        .iter()
        .copied()
        .map(|mut p| {
            if let Some(&plane) = planes
                .iter()
                .find(|&&plane| (p[k] - plane).abs() <= tolerance)
            {
                p[k] = plane;
            }
            welded.vertex(p)
        })
        .collect::<Vec<_>>();
    source.vertices = welded.mesh.vertices;
    for tri in &mut source.triangles {
        *tri = tri.map(|i| remap[i as usize]);
    }
}

// At each vertex the oriented links must form one closed cycle. In addition
// to missing or doubled edges, this detects shells touching at one vertex.
fn check_solid(mesh: &Mesh) -> Result<f64, String> {
    mesh.validate()?;
    let volume = signed_volume(mesh);
    if volume <= 0. {
        return Err(CLOSED.into());
    }
    let mut next = HashMap::with_capacity(mesh.triangles.len() * 3);
    let mut first = vec![0; mesh.vertices.len()];
    for &[a, b, c] in &mesh.triangles {
        for (i, j, k) in [(a, b, c), (b, c, a), (c, a, b)] {
            if next.insert((i, j), k).is_some() {
                return Err(CLOSED.into());
            }
            first[i as usize] = j;
        }
    }
    for (i, start) in first.into_iter().enumerate() {
        let mut j = start;
        loop {
            j = next.remove(&(i as u32, j)).ok_or(CLOSED)?;
            if j == start {
                break;
            }
        }
    }
    if !next.is_empty() {
        return Err(CLOSED.into());
    }
    Ok(volume)
}

// The total signed volume can hide a small, inside-out island in an
// imported mesh. Check each disconnected shell separately. A negative
// shell is valid only when it bounds a void inside material.
fn check_shells(mesh: &Mesh) -> Result<(), String> {
    fn root(parents: &mut [usize], mut i: usize) -> usize {
        while parents[i] != i {
            parents[i] = parents[parents[i]];
            i = parents[i];
        }
        i
    }
    let mut parent = (0..mesh.vertices.len()).collect::<Vec<_>>();
    for t in &mesh.triangles {
        let [a, b, c] = t.map(|i| root(&mut parent, i as usize));
        let first = a.min(b).min(c);
        parent[a] = first;
        parent[b] = first;
        parent[c] = first;
    }
    for i in 0..parent.len() {
        parent[i] = root(&mut parent, i);
    }
    if parent.iter().all(|&r| r == 0) {
        return Ok(());
    }

    let points = |tri: &[u32; 3], origin: usize| {
        let offset = DVec3::from_array(mesh.vertices[origin]);
        tri.map(|i| DVec3::from_array(mesh.vertices[i as usize]) - offset)
    };
    let mut volumes = HashMap::<usize, f64>::new();
    for t in &mesh.triangles {
        let component = parent[t[0] as usize];
        let [a, b, c] = points(t, component);
        *volumes.entry(component).or_default() += a.dot(b.cross(c));
    }
    // Bound the number of triangle visits for pathological nested files.
    let inverted = volumes.iter().filter(|(_, v)| **v <= 0.);
    if inverted
        .clone()
        .count()
        .saturating_mul(mesh.triangles.len())
        > 64_000_000
    {
        return Err(BUDGET.into());
    }
    for (&component, &volume) in inverted {
        if volume == 0. {
            return Err(CLOSED.into());
        }
        // Sum oriented solid angles at one vertex. All other shells
        // together must have winding one around a cavity.
        let mut angle = 0.;
        for t in &mesh.triangles {
            if parent[t[0] as usize] == component {
                continue;
            }
            let [a, b, c] = points(t, component);
            let [x, y, z] = [a, b, c].map(DVec3::length);
            angle += a
                .dot(b.cross(c))
                .atan2(x * y * z + a.dot(b) * z + b.dot(c) * x + c.dot(a) * y);
        }
        if (angle / std::f64::consts::TAU - 1.).abs() > 1e-6 {
            return Err(CLOSED.into());
        }
    }
    Ok(())
}

// Studio imports 3MF vertices as floats. A mathematically closed band can
// collapse in that representation, especially at the far end of a bed or
// when a cut passes just beside a vertex. Check a disposable projection and
// keep full precision for shared interfaces in the actual result.
fn check_precision(mesh: &Mesh) -> Result<(), String> {
    const TOO_FINE: &str =
        "Color geometry collapses at Studio precision. Move the boundary away from nearby edges or widen the band.";
    let mut positions = HashSet::with_capacity(mesh.vertices.len());
    let mut rounded = Vec::with_capacity(mesh.vertices.len());
    for point in &mesh.vertices {
        let p = point.map(|value| value as f32);
        if !positions.insert(p.map(|v| if v == 0. { 0 } else { v.to_bits() })) {
            return Err(TOO_FINE.into());
        }
        rounded.push(p.map(f64::from));
    }
    let projected = Mesh {
        vertices: rounded,
        triangles: mesh.triangles.clone(),
    };
    projected.validate().map_err(|_| TOO_FINE)?;
    if signed_volume(&projected) <= 0. {
        return Err(TOO_FINE.into());
    }
    Ok(())
}

fn append(mesh: &mut Mesh, triangle: [u32; 3]) -> Result<(), String> {
    if mesh.triangles.len() >= MAX_REGION_TRIANGLES {
        return Err(BUDGET.into());
    }
    mesh.triangles.push(triangle);
    Ok(())
}

// A triangle clipped by a band has at most five vertices. Cut all planes
// against the original edges to avoid introducing vertices on diagonals
// generated by a previous cut.
fn clip(points: [Point; 3], k: usize, planes: &[f64], bands: &mut [Builder]) -> Result<(), String> {
    if planes
        .iter()
        .any(|&plane| points.iter().all(|p| p[k] == plane))
    {
        return Err(AMBIGUOUS.into());
    }
    let mut faces = [[[0.; 3]; 5]; MAX_BANDS];
    let mut counts = [0_usize; MAX_BANDS];
    let mut push = |index: usize, point: Point| {
        faces[index][counts[index]] = point;
        counts[index] += 1;
    };
    for i in 0..3 {
        let (p, q) = (points[i], points[(i + 1) % 3]);
        let band = planes.partition_point(|&cut| cut < p[k]);
        push(band, p);
        if planes.get(band) == Some(&p[k]) {
            push(band + 1, p);
        }
        // Evaluate from the same endpoint for neighboring triangles,
        // visiting intersections in the original winding order.
        let ascending = p[k] < q[k];
        let (a, b) = if ascending { (p, q) } else { (q, p) };
        for j in 0..planes.len() {
            let index = if ascending { j } else { planes.len() - 1 - j };
            let plane = planes[index];
            if plane <= a[k] || plane >= b[k] {
                continue;
            }
            let t = (plane - a[k]) / (b[k] - a[k]);
            let mut vertex = std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
            vertex[k] = plane;
            push(index, vertex);
            push(index + 1, vertex);
        }
    }
    for (side, builder) in bands.iter_mut().enumerate() {
        let face = &faces[side][..counts[side]];
        for i in 2..face.len() {
            let triangle = [face[0], face[i - 1], face[i]].map(|p| builder.vertex(p));
            append(&mut builder.mesh, triangle)?;
        }
    }
    Ok(())
}

type Cut = ConstrainedDelaunayTriangulation<Point2<f64>>;

fn cap(lower: &mut Builder, upper: &mut Builder, k: usize, plane: f64) -> Result<(), String> {
    let mut ids = Vec::new();
    let mut local = vec![usize::MAX; lower.mesh.vertices.len()];
    let mut points = Vec::new();
    for (i, p) in lower.mesh.vertices.iter().enumerate() {
        if p[k] == plane {
            local[i] = points.len();
            // Cyclic projection makes CCW normals point along the positive axis.
            points.push(Point2::new(p[(k + 1) % 3], p[(k + 2) % 3]));
            ids.push(i as u32);
        }
    }
    if ids.len() < 3 || upper.mesh.vertices.iter().filter(|p| p[k] == plane).count() != ids.len() {
        return Err("The color plane must cross printable material on both sides".into());
    }
    let mut edges = vec![];
    let mut neighbor = vec![usize::MAX; ids.len()];
    for &[a, b, c] in &lower.mesh.triangles {
        for (i, j) in [(a, b), (b, c), (c, a)] {
            let (i, j) = (local[i as usize], local[j as usize]);
            if i != usize::MAX && j != usize::MAX {
                if neighbor[i] != usize::MAX || neighbor[j] == i {
                    return Err(AMBIGUOUS.into());
                }
                neighbor[i] = j;
                edges.push([i, j]);
            }
        }
    }
    if edges.len() != ids.len() {
        return Err(AMBIGUOUS.into());
    }
    let triangulation = std::panic::catch_unwind(move || {
        let mut conflict = false;
        let cdt =
            Cut::try_bulk_load_cdt(points, edges, |_| conflict = true).map_err(|_| AMBIGUOUS)?;
        if conflict {
            return Err(AMBIGUOUS);
        }
        Ok(cdt)
    })
    .map_err(|_| AMBIGUOUS)??;
    if triangulation.num_vertices() != ids.len() || triangulation.num_constraints() != ids.len() {
        return Err(AMBIGUOUS.into());
    }
    let inside = classify(&triangulation)?;
    for face in triangulation.inner_faces() {
        if inside[face.index()] == Some(true) {
            let [a, b, c] = face.vertices().map(|v| ids[v.index()]);
            append(&mut lower.mesh, [a, b, c])?;
            let opposite = [a, c, b].map(|id| upper.vertex(lower.mesh.vertices[id as usize]));
            append(&mut upper.mesh, opposite)?;
        }
    }
    Ok(())
}

// Cross each contour exactly once per material transition. Starting outside
// the convex hull keeps bores empty and also handles multiple separate islands.
fn classify(cut: &Cut) -> Result<Vec<Option<bool>>, String> {
    let mut inside = vec![None; cut.num_all_faces()];
    inside[cut.outer_face().index()] = Some(false);
    let mut stack = cut
        .convex_hull()
        .map(|e| (e.rev().face(), e.is_constraint_edge()))
        .collect::<Vec<_>>();
    while let Some((face, fill)) = stack.pop() {
        if let Some(known) = inside[face.index()] {
            if known != fill {
                return Err(AMBIGUOUS.into());
            }
            continue;
        }
        inside[face.index()] = Some(fill);
        for edge in face.as_inner().ok_or(AMBIGUOUS)?.adjacent_edges() {
            stack.push((edge.rev().face(), fill ^ edge.is_constraint_edge()));
        }
    }
    Ok(inside)
}
