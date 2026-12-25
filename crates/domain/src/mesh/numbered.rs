//! Flush ID numbers on the back lobe of the existing slotted pin.
//! Unroll its facets in increasing azimuth, with right = -Y and up = +Z.
use super::{pin, profile, Builder, Mesh, PinRecipe};
use crate::{Part, Shape};
use spade::{ConstrainedDelaunayTriangulation, Point2, Triangulation};

const DEPTH: f64 = 0.6;
const BACKING: f64 = 0.8;
const UNITS: f64 = 40.; // 25 μm per drawing unit
const BASELINE: f64 = 4.8;
const NARROW: &str = "A pin number needs a wider shank or narrower slot for 0.8 mm of backing";
const INVALID: &str = "Could not fit a number to the pin surface";
type Point = [f64; 3];
type Sketch = Point2<f64>;
type Contour = &'static [[i8; 2]];

impl Part {
    /// A closed pin body and a matching 0.6 mm deep numeral (1–5), both
    /// in the part's placed coordinates. The local -X lobe carries the ID.
    pub fn numbered_pin(&self, digit: u8) -> Result<(Mesh, Mesh), String> {
        let Shape::Pin(recipe) = self.shape else {
            return Err("Select a parametric pin for a number inlay".into());
        };
        let glyph = numeral(digit)?;
        let original = pin(recipe)?;
        let wall = Wall::new(recipe)?;
        let mut body = wall.open_panel(&original)?;
        let mut number = Builder::new();
        wall.inlay(glyph, &mut body, &mut number)?;
        Ok((
            body.mesh.placed(self.placement)?,
            number.mesh.placed(self.placement)?,
        ))
    }
}

// Original bold outlines in tenths of a millimetre. The cap height is
// 5.4 mm, with approximately 1 mm strokes. The 4 has a separate counter.
#[rustfmt::skip]
fn numeral(digit: u8) -> Result<&'static [Contour], String> {
    match digit {
        1 => Ok(&[&[
            [-15, 0], [15, 0], [15, 10], [6, 10], [6, 54], [-4, 54],
            [-17, 45], [-12, 36], [-5, 41], [-5, 10], [-15, 10],
        ]]),
        2 => Ok(&[&[
            [-19, 0], [19, 0], [19, 10], [-3, 10], [10, 22], [15, 27],
            [18, 32], [19, 38], [18, 44], [15, 49], [10, 52], [4, 54],
            [-4, 54], [-10, 52], [-15, 49], [-18, 44], [-19, 37], [-8, 37],
            [-7, 41], [-4, 44], [0, 45], [5, 44], [8, 41], [8, 36], [6, 32],
            [2, 28], [-19, 9],
        ]]),
        3 => Ok(&[&[
            [-19, 16], [-8, 16], [-7, 13], [-4, 10], [1, 9], [6, 10],
            [9, 13], [9, 18], [6, 21], [2, 23], [-5, 23], [-5, 32], [1, 32],
            [5, 33], [7, 36], [7, 40], [4, 43], [0, 44], [-5, 43], [-8, 39],
            [-8, 37], [-18, 37], [-17, 43], [-14, 48], [-8, 52], [-2, 54],
            [4, 54], [10, 52], [15, 49], [18, 44], [19, 38], [17, 32],
            [12, 28], [17, 24], [20, 19], [20, 12], [17, 6], [11, 2],
            [4, 0], [-4, 0], [-10, 2], [-16, 7], [-18, 11],
        ]]),
        4 => Ok(&[
            &[[3, 0], [14, 0], [14, 11], [20, 11], [20, 21], [14, 21],
              [14, 54], [-1, 54], [-20, 22], [-20, 11], [3, 11]],
            &[[3, 21], [-9, 21], [-3, 38], [3, 38]],
        ]),
        5 => Ok(&[&[
            [-18, 54], [17, 54], [17, 44], [-8, 44], [-9, 34], [-4, 36],
            [3, 36], [10, 34], [15, 30], [18, 25], [19, 18], [18, 11],
            [15, 6], [9, 2], [3, 0], [-5, 0], [-12, 3], [-17, 8], [-19, 15],
            [-8, 15], [-6, 12], [-2, 10], [3, 10], [7, 13], [8, 18], [7, 23],
            [3, 26], [-2, 27], [-6, 26], [-9, 23], [-19, 24],
        ]]),
        _ => Err("Choose a pin number from 1 to 5".into()),
    }
}

struct Wall {
    facets: Vec<[f64; 2]>,
    pitch: f64,
    inner_scale: f64,
}

impl Wall {
    fn new(recipe: PinRecipe) -> Result<Self, String> {
        let radius = recipe.shank_mm * 0.5;
        let slot = recipe.slot_mm * 0.5;
        // The negative-X lobe spans 26..=46. Leave the two outermost
        // facets and all of the geometry bordering the slot untouched.
        let facets = profile(radius, slot).get(27..=45).ok_or(INVALID)?.to_vec();
        let [x, y] = facets[0];
        let chord = (facets[1][0] - x).hypot(facets[1][1] - y);
        // Use an integer lattice for both facet seams and letter vertices
        // to avoid nearly coincident intersections on a range of diameters.
        let pitch = (chord * UNITS).round();
        let wall = Self {
            facets,
            pitch,
            inner_scale: (radius - DEPTH) / radius,
        };
        if pitch * 9. <= 2. * UNITS
            || -wall.outer(Sketch::new(2. * UNITS, 0.))[0] * wall.inner_scale < slot + BACKING
        {
            return Err(NARROW.into());
        }
        Ok(wall)
    }

    fn open_panel(&self, source: &Mesh) -> Result<Builder, String> {
        let mut body = Builder::new();
        let mut removed = 0;
        for triangle in &source.triangles {
            let points = triangle.map(|i| source.vertices[i as usize]);
            if points
                .iter()
                .all(|&[x, y, z]| [2., 6., 13.].contains(&z) && self.facets.contains(&[x, y]))
            {
                removed += 1;
            } else {
                face(&mut body, points);
            }
        }
        if removed != 4 * (self.facets.len() - 1) {
            return Err(INVALID.into());
        }
        Ok(body)
    }

    // Interpolate along each original flat facet, never along a new circle.
    fn outer(&self, p: Sketch) -> Point {
        let u = 9. + p.x / self.pitch;
        let i = u.floor() as usize;
        let t = u.fract();
        let a = self.facets[i];
        let b = self.facets[(i + 1).min(self.facets.len() - 1)];
        [
            a[0] + t * (b[0] - a[0]),
            a[1] + t * (b[1] - a[1]),
            p.y / UNITS,
        ]
    }

    fn inlay(
        &self,
        glyph: &[Contour],
        body: &mut Builder,
        number: &mut Builder,
    ) -> Result<(), String> {
        let mut panel = ConstrainedDelaunayTriangulation::<Sketch>::new();
        for i in -9_i32..=9 {
            let x = f64::from(i) * self.pitch;
            let bottom = panel
                .insert(Sketch::new(x, 2. * UNITS))
                .map_err(|_| INVALID)?;
            let top = panel
                .insert(Sketch::new(x, 13. * UNITS))
                .map_err(|_| INVALID)?;
            panel.add_constraint(bottom, top);
            if i.abs() == 9 {
                // Match the slot-floor seam on the two neighboring panels.
                panel
                    .insert(Sketch::new(x, 6. * UNITS))
                    .map_err(|_| INVALID)?;
            }
        }
        let point =
            |[x, y]: [i8; 2]| Sketch::new(f64::from(x) * 4., BASELINE * UNITS + f64::from(y) * 4.);
        let edges = || {
            glyph.iter().flat_map(|contour| {
                contour
                    .iter()
                    .zip(contour.iter().cycle().skip(1))
                    .map(|(&a, &b)| (point(a), point(b)))
            })
        };
        for (a, b) in edges() {
            // Cut at exact seam x coordinates. Even a tiny rounding error
            // here would leave a sliver when folded back onto a facet.
            let (a, b) = if a.x <= b.x { (a, b) } else { (b, a) };
            let mut start = panel.insert(a).map_err(|_| INVALID)?;
            for x in (-8..=8)
                .map(|i| f64::from(i) * self.pitch)
                .filter(|&x| a.x < x && x < b.x)
            {
                let y = a.y + (b.y - a.y) * (x - a.x) / (b.x - a.x);
                let next = panel.insert(Sketch::new(x, y)).map_err(|_| INVALID)?;
                panel.add_constraint(start, next);
                start = next;
            }
            let end = panel.insert(b).map_err(|_| INVALID)?;
            panel.add_constraint(start, end);
        }

        // Constraints make each face entirely inside or outside. Even/odd
        // crossings also return the central opening of 4 to the pin.
        let mut ink = vec![false; panel.num_all_faces()];
        for f in panel.inner_faces() {
            let p = f.center();
            ink[f.index()] = edges()
                .filter(|&(a, b)| {
                    (a.y > p.y) != (b.y > p.y)
                        && p.x < a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y)
                })
                .count()
                % 2
                == 1;
        }
        let inner = |[x, y, z]: Point| [x * self.inner_scale, y * self.inner_scale, z];
        for f in panel.inner_faces() {
            let front = f.positions().map(|p| self.outer(p));
            if !ink[f.index()] {
                face(body, front);
                continue;
            }
            face(number, front);
            contact(body, number, front.map(inner));
            for edge in f.adjacent_edges() {
                if !ink[edge.rev().face().index()] {
                    let [a, b] = edge.positions().map(|p| self.outer(p));
                    contact(body, number, [a, b, inner(a)]);
                    contact(body, number, [inner(a), b, inner(b)]);
                }
            }
        }
        Ok(())
    }
}

fn face(builder: &mut Builder, triangle: [Point; 3]) {
    let ids = triangle.map(|p| builder.vertex(p));
    builder.mesh.triangles.push(ids);
}

// Both volumes receive the exact same triangles, oppositely wound.
fn contact(body: &mut Builder, number: &mut Builder, points: [Point; 3]) {
    face(body, points);
    let [a, b, c] = points;
    face(number, [a, c, b]);
}
