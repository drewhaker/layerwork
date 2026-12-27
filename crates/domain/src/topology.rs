//! Topology diagnostics are separate from the structural decoder so a
//! printable-boundary problem can still be inspected in the editor.
use crate::Mesh;
use std::collections::HashMap;

impl Mesh {
    /// Count boundary edges, overused edges and adjacent faces that disagree
    /// about orientation. Collapse coincident vertices from triangle soups.
    pub fn surface_issues(&self) -> Result<Vec<String>, String> {
        self.validate()?;
        let mut vertices = HashMap::new();
        let ids: Vec<_> = self
            .vertices
            .iter()
            .map(|point| {
                let key = point.map(|axis| if axis == 0. { 0 } else { axis.to_bits() });
                let next = vertices.len() as u32;
                *vertices.entry(key).or_insert(next)
            })
            .collect();
        let mut edges = HashMap::<(u32, u32), (usize, i32)>::new();
        for triangle in &self.triangles {
            let [a, b, c] = triangle.map(|v| ids[v as usize]);
            for (x, y) in [(a, b), (b, c), (c, a)] {
                let edge = edges.entry((x.min(y), x.max(y))).or_default();
                edge.0 += 1;
                edge.1 += if x < y { 1 } else { -1 };
            }
        }
        let (mut open, mut nonmanifold, mut flipped) = (0, 0, 0);
        for (uses, balance) in edges.into_values() {
            match uses {
                1 => open += 1,
                2 if balance != 0 => flipped += 1,
                2 => (),
                _ => nonmanifold += 1,
            }
        }
        Ok([
            (open, "open edges"),
            (nonmanifold, "non-manifold edges"),
            (flipped, "inconsistently oriented edges"),
        ]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, s)| format!("{n} {s}"))
        .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn diagnoses_holes_flipped_faces_and_duplicate_faces() {
        let mut part = Mesh {
            vertices: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            triangles: vec![[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]],
        };
        assert!(part.surface_issues().unwrap().is_empty());
        let face = part.triangles.pop().unwrap();
        assert_eq!(part.surface_issues().unwrap(), ["3 open edges"]);
        part.triangles.push([0, 2, 3]);
        assert_eq!(
            part.surface_issues().unwrap(),
            ["3 inconsistently oriented edges"]
        );
        part.triangles.push(face);
        assert_eq!(part.surface_issues().unwrap(), ["3 non-manifold edges"]);
    }
}
