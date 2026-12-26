use crate::{FitOptions, Mesh, Part, Scene, FIT_EPSILON};

pub(crate) const MAX_PLATE_FACES: usize = crate::MAX_PROJECT_TRIANGLES;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Bounds {
    pub fn size(self) -> [f64; 3] {
        std::array::from_fn(|i| self.max[i] - self.min[i])
    }

    /// The center of the bottom face stays fixed during uniform scaling.
    pub fn base_center(self) -> [f64; 3] {
        [
            (self.min[0] + self.max[0]) * 0.5,
            (self.min[1] + self.max[1]) * 0.5,
            self.min[2],
        ]
    }
}

impl Mesh {
    /// Caller supplies a validated mesh so all three extrema are finite.
    pub(crate) fn extents(&self) -> Bounds {
        let mut min = self.vertices[0];
        let mut max = min;
        for v in &self.vertices {
            for axis in 0..3 {
                min[axis] = min[axis].min(v[axis]);
                max[axis] = max[axis].max(v[axis]);
            }
        }
        Bounds { min, max }
    }
}

impl Part {
    /// Measure the transformed part in printer coordinates, including rotation.
    pub fn bounds(&self) -> Result<Bounds, String> {
        self.placed_geometry().map(|(_, bounds)| bounds)
    }

    /// Measure and inspect the same transformed geometry without evaluating
    /// a solid's full feature tree a second time.
    pub fn placed_geometry(&self) -> Result<(Mesh, Bounds), String> {
        let mesh = self.placed_mesh()?;
        let bounds = mesh.extents();
        Ok((mesh, bounds))
    }
}

#[derive(Default)]
struct Plate {
    // Occupied rectangles include the brim and required gap to the next part.
    occupied: Vec<([f64; 2], [f64; 2])>,
    parts: Vec<(usize, Part)>,
    faces: usize,
}

impl Plate {
    fn next_position(&self, bed: [f64; 2], width: f64, depth: f64) -> Option<[f64; 2]> {
        // A bottom-left placement lies against the bed edge or the top/right
        // edge of an obstacle. Sweep the sorted occupied intervals at each row.
        let mut rows = vec![0.];
        rows.extend(
            self.occupied
                .iter()
                .map(|(_, hi)| hi[1])
                .filter(|&y| y > 0.),
        );
        rows.sort_unstable_by(f64::total_cmp);
        rows.dedup();
        for y in rows {
            if y + depth > bed[1] + FIT_EPSILON {
                break;
            }
            let mut x: f64 = 0.;
            for (lo, hi) in &self.occupied {
                if lo[0] >= x + width - FIT_EPSILON {
                    break;
                }
                if hi[1] > y + FIT_EPSILON && lo[1] < y + depth - FIT_EPSILON {
                    x = x.max(hi[0]);
                }
            }
            if x + width <= bed[0] + FIT_EPSILON {
                return Some([x, y]);
            }
        }
        None
    }
}

impl Scene {
    /// Preview conservative bottom-left packing. Parts retain dimensions, IDs,
    /// rotations, material assignments and the relative order on each new plate.
    pub fn pack_plates(&self, opts: &FitOptions) -> Result<Vec<Scene>, String> {
        self.check_layout(opts)?;
        let bed = self.printer.bed_mm();
        let height = self.printer.volume_mm()[2];
        let mut queue = Vec::with_capacity(self.parts.len());
        for (index, part) in self.parts.iter().enumerate() {
            let mesh = part.placed_mesh()?;
            let bounds = mesh.extents();
            let [w, d, h] = bounds.size();
            if h > height + FIT_EPSILON
                || w + 2. * opts.brim_mm > bed[0] + FIT_EPSILON
                || d + 2. * opts.brim_mm > bed[1] + FIT_EPSILON
            {
                return Err(format!(
                    "{} is too large for this orientation. Rotate, split or change printer.",
                    part.name
                ));
            }
            queue.push((index, bounds, mesh.triangles.len(), w * d));
        }
        queue.sort_by(|a, b| b.3.total_cmp(&a.3));
        let mut plates: Vec<Plate> = Vec::new();
        let mut reserved: Vec<_> = self.printer.reserved_areas(opts).collect();
        reserved.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
        for (index, bounds, faces, _) in queue {
            let mut part = self.parts[index].clone();
            let [w, d, _] = bounds.size();
            let width = w + 2. * opts.brim_mm;
            let depth = d + 2. * opts.brim_mm;
            let mut placement = None;
            for (i, plate) in plates.iter().enumerate() {
                if plate.faces + faces > MAX_PLATE_FACES {
                    continue;
                }
                if let Some(xy) = plate.next_position(bed, width, depth) {
                    placement = Some((i, xy));
                    break;
                }
            }
            let (i, [x, y]) = match placement {
                Some(pos) => pos,
                None => {
                    let plate = Plate {
                        occupied: reserved.clone(),
                        ..Default::default()
                    };
                    let pos = plate.next_position(bed, width, depth).ok_or_else(|| {
                        format!("{} will not fit around the reserved areas", part.name)
                    })?;
                    plates.push(plate);
                    (plates.len() - 1, pos)
                }
            };
            let dest = [x + opts.brim_mm, y + opts.brim_mm, 0.];
            for (i, value) in part.placement.xyz.iter_mut().enumerate() {
                *value += dest[i] - bounds.min[i];
            }
            let plate = &mut plates[i];
            plate.parts.push((index, part));
            plate.faces += faces;
            let gap = self.spacing_mm;
            let at = plate.occupied.partition_point(|(lo, _)| lo[0] < x - gap);
            plate
                .occupied
                .insert(at, ([x - gap, y - gap], [x + width + gap, y + depth + gap]));
        }
        plates
            .into_iter()
            .map(|mut plate| {
                plate.parts.sort_by_key(|(index, _)| *index);
                let scene = Self {
                    printer: self.printer,
                    spacing_mm: self.spacing_mm,
                    parts: plate.parts.into_iter().map(|(_, part)| part).collect(),
                };
                if let Some(error) = scene.fit_with(opts).errors.first() {
                    return Err(error.clone());
                }
                Ok(scene)
            })
            .collect()
    }
}
