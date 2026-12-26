//! Convert plate-local part IDs and material indices into one Studio namespace.
//! Meshes stay borrowed, in their original bed coordinates, until serialization.
use super::*;
use crate::settings::BuildObject;
use layerwork_domain::{BuildSurface, Hardware, Nozzle};

pub(crate) struct Bed<'a> {
    pub origin: [f64; 2],
    pub materials: Vec<usize>,
    pub groups: &'a [Vec<String>],
}

pub(crate) struct MeshRef<'a> {
    pub part: &'a Part,
    pub material: usize,
    pub bed: usize,
}

pub(crate) struct Project<'a> {
    pub revision: &'a str,
    pub project_id: &'a str,
    pub printer: Printer,
    pub outer_wall_mm_s: f64,
    pub materials: Vec<&'a Material>,
    pub settings: Option<ExportSettings>,
    pub parts: Vec<MeshRef<'a>>,
    pub objects: Vec<BuildObject>,
    pub beds: Vec<Bed<'a>>,
}

impl<'a> Project<'a> {
    pub fn hardware(&self) -> Hardware {
        self.settings
            .as_ref()
            .map(|s| s.hardware)
            .unwrap_or_default()
    }

    /// Default process IDs from the BBL machine profiles at 9d78c04efd9d.
    /// X1 has its own large-nozzle defaults but shares X1C for 0.2 and 0.4.
    pub fn process_preset(&self) -> String {
        let nozzle = self.hardware().nozzle;
        let model = match self.printer {
            Printer::A1Mini => "A1M",
            Printer::H2DPro => "H2DP",
            Printer::P1S | Printer::X1Carbon | Printer::X1E => "X1C",
            Printer::X1 if matches!(nozzle, Nozzle::Mm02 | Nozzle::Mm04) => "X1C",
            _ => self.printer.studio_name(),
        };
        match nozzle {
            Nozzle::Mm02 => format!("0.10mm Standard @BBL {model} 0.2 nozzle"),
            Nozzle::Mm04 => format!("0.20mm Standard @BBL {model}"),
            Nozzle::Mm06 if self.printer == Printer::A1 => {
                "0.30mm Strength @BBL A1 0.6 nozzle".into()
            }
            Nozzle::Mm06 => format!("0.30mm Standard @BBL {model} 0.6 nozzle"),
            Nozzle::Mm08 => format!("0.40mm Standard @BBL {model} 0.8 nozzle"),
        }
    }

    /// Reach along X for each physical nozzle. Both cover the full Y axis.
    /// Studio assigns materials to nozzles at slicing time.
    pub fn nozzle_ranges_mm(&self) -> Option<[[f64; 2]; 2]> {
        let width = self.printer.bed_mm()[0];
        match self.printer {
            Printer::X2D => Some([[0., width], [20.5, width]]),
            Printer::H2D | Printer::H2DPro | Printer::H2C => Some([[0., 325.], [25., width]]),
            _ => None,
        }
    }

    pub fn bed_temperature_key(&self) -> &'static str {
        match self.hardware().surface {
            BuildSurface::Textured => "textured_plate_temp",
            BuildSurface::Smooth => "hot_plate_temp",
            BuildSurface::Cool => "cool_plate_temp",
            BuildSurface::SuperTack => "supertack_plate_temp",
            BuildSurface::Engineering => "eng_plate_temp",
            BuildSurface::Effect => "effect_plate_temp",
        }
    }

    pub fn single(plate: &'a Plate, settings: Option<&'a ExportSettings>) -> Result<Self> {
        let printer = check(plate, settings)?;
        let groups = settings.map_or(&[][..], |s| s.groups.as_slice());
        Ok(Self {
            project_id: &plate.project_id,
            revision: &plate.revision,
            printer,
            outer_wall_mm_s: plate.outer_wall_mm_s,
            materials: plate.materials.iter().collect(),
            settings: settings.cloned(),
            parts: plate
                .parts
                .iter()
                .map(|part| MeshRef {
                    part,
                    material: part.material,
                    bed: 0,
                })
                .collect(),
            objects: settings::objects(plate, groups)?,
            beds: vec![Bed {
                origin: [0., 0.],
                materials: (0..plate.materials.len()).collect(),
                groups,
            }],
        })
    }

    pub fn multiple(plates: &'a [(Plate, ExportSettings)]) -> Result<Self> {
        ensure!(
            (2..=36).contains(&plates.len()),
            "Choose 1–36 nonempty plates"
        );
        let (first, settings) = &plates[0];
        let mut project = Self::single(first, Some(settings))?;
        let mut face_count = 0;
        let mut vertex_count = 0;
        let mut mesh_count = 0;
        for (plate, _) in plates {
            for part in &plate.parts {
                face_count += part.triangles.len();
                vertex_count += part.vertices.len();
                mesh_count += 1;
            }
        }
        ensure!(
            face_count <= 1_000_000 && vertex_count <= 3_000_000,
            "Project exceeds 1,000,000 triangles or 3,000,000 vertices"
        );
        // Mesh resource IDs come first. Move the initial plate's assembly
        // references beyond all meshes, leaving its component order intact.
        for object in &mut project.objects {
            if object.members.len() > 1 {
                object.id += mesh_count - first.parts.len();
            }
        }
        let mut groups_before = settings.groups.len();
        let mut slots: HashSet<_> = first.materials.iter().filter_map(|m| m.slot).collect();
        let shared = project
            .settings
            .as_mut()
            .context("Missing project settings")?;
        shared.groups.clear(); // scopes are recorded separately for each bed
        let [stride_x, stride_y] = project.printer.bed_mm().map(|mm| mm * 1.2);
        let columns = (plates.len() as f64).sqrt().ceil() as usize;
        for (index, (plate, local)) in plates.iter().enumerate().skip(1) {
            let number = index + 1;
            check(plate, Some(local)).with_context(|| format!("Plate {number}"))?;
            ensure!(
                plate.project_id == first.project_id && plate.revision == first.revision,
                "Plate {number} belongs to another project or snapshot"
            );
            ensure!(
                plate.printer == first.printer && local.hardware == settings.hardware,
                "Plate {number} uses another printer, nozzle or build surface"
            );
            ensure!(
                plate.outer_wall_mm_s == first.outer_wall_mm_s && local.process == settings.process,
                "Plate {number} requires different process settings"
            );
            let mut materials = Vec::with_capacity(plate.materials.len());
            for (material, profile) in plate.materials.iter().zip(&local.filaments) {
                let global = if let Some(i) = project
                    .materials
                    .iter()
                    .position(|m| m.revision == material.revision)
                {
                    ensure!(
                        project.materials[i] == material && shared.filaments[i] == *profile,
                        "Plate {number} has a conflicting profile or slot for {}",
                        material.name
                    );
                    i
                } else {
                    ensure!(
                        project.materials.len() < MAX_PROJECT_FILAMENTS,
                        "Plate {number} exceeds the project limit of {MAX_PROJECT_FILAMENTS} filaments"
                    );
                    if let Some(slot) = material.slot {
                        ensure!(
                            slots.insert(slot),
                            "Plate {number} reuses another material's slot"
                        );
                    }
                    let i = project.materials.len();
                    project.materials.push(material);
                    shared.filaments.push(profile.clone());
                    i
                };
                materials.push(global);
            }
            let offset = project.parts.len();
            for mut object in settings::objects(plate, &local.groups)
                .with_context(|| format!("Plate {number}"))?
            {
                if object.members.len() > 1 {
                    object.id = mesh_count + groups_before + (object.id - plate.parts.len());
                } else {
                    object.id += offset;
                }
                for member in &mut object.members {
                    *member += offset;
                }
                project.objects.push(object);
            }
            groups_before += local.groups.len();
            project.parts.extend(plate.parts.iter().map(|part| MeshRef {
                part,
                material: materials[part.material],
                bed: index,
            }));
            // Studio lays beds out in ceil(sqrt(count)) columns with gaps
            // equal to a fifth of the bed dimension. Rows extend toward −Y.
            let col = index % columns;
            let row = index / columns;
            project.beds.push(Bed {
                origin: [
                    col as f64 * stride_x,
                    if row == 0 {
                        0.
                    } else {
                        -(row as f64) * stride_y
                    },
                ],
                materials,
                groups: &local.groups,
            });
        }
        Ok(project)
    }
}
