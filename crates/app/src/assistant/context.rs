//! A compact, typed view of the project. Assets, source paths, private spool
//! records, authors and media never enter the serialized snapshot.
mod limits;
mod materials;
mod sections;
use super::*;
use layerwork_domain::Scene;

#[derive(Clone)]
pub(super) struct PlateScope {
    pub parts: BTreeSet<String>,
    pub complete: bool,
}

pub(super) struct Snapshot {
    pub text: String,
    pub targets: BTreeSet<String>,
    pub branches: BTreeSet<String>,
    pub full_plate: bool,
    pub others: Vec<(usize, PlateScope)>,
    pub available_colors: Vec<SharedColor>,
}

fn geometry(part: &Part, sample: bool) -> Result<Value> {
    let (mesh, b) = part.placed_geometry().map_err(anyhow::Error::msg)?;
    let scale = part.placement.scale;
    let feature = match &part.shape {
        Shape::Pin(recipe) => json!({"pin":recipe.scaled_dimensions(scale)}),
        Shape::Box { size } => json!({"box":size.map(|v|v * scale)}),
        Shape::Cylinder {
            diameter_mm,
            height_mm,
        } => json!({"cylinder":[diameter_mm * scale,height_mm * scale]}),
        Shape::Sphere { diameter_mm } => json!({"sphere":diameter_mm * scale}),
        Shape::Clip { tongue_mm, peg_mm } => json!({"clip":[tongue_mm * scale,peg_mm * scale]}),
        Shape::Mesh(mesh) => json!({"mesh_triangles":mesh.triangles.len()}),
        Shape::Extrude { outline, height_mm } => {
            json!({"extrude_mm":height_mm * scale,"outline_points":outline.len()})
        }
        Shape::Boolean {
            op, tool_placement, ..
        } => json!({"boolean":op,"tool_placement":Placement {
            xyz:tool_placement.xyz.map(|mm|mm*scale),
            rotation_deg:tool_placement.rotation_deg,
            scale:tool_placement.scale * scale
        }}),
        Shape::Section {
            axis,
            offset_mm,
            upper,
            rotation_deg,
            ..
        } => {
            json!({"section":axis,"offset_mm":offset_mm * scale,"upper":upper,"rotation_deg":rotation_deg})
        }
        Shape::Oriented { xyzw, .. } => json!({"orientation_xyzw":xyzw}),
    };
    let mut row = json!({"id":part.id, "name":part.name, "feature":feature,
        "size":b.size(),"min":b.min,"max":b.max,"placement":part.placement,"scale_percent":scale*100.});
    if let Shape::Extrude { outline, .. } = &part.shape {
        if outline.len() <= 128 {
            row["feature"]["local_outline_mm"] = json!(outline
                .iter()
                .map(|p| p.map(|n| n * scale))
                .collect::<Vec<_>>());
        }
    }
    if sample {
        row["surface_samples"] = json!(sections::sample(&mesh, b));
    }
    Ok(row)
}

fn plate(d: &Design, scene: &Scene, number: usize, selected: Option<usize>) -> Result<Value> {
    let complex = |part: &Part| {
        matches!(
            part.shape,
            Shape::Mesh(_) | Shape::Boolean { .. } | Shape::Oriented { .. } | Shape::Section { .. }
        )
    };
    let reserved = selected.filter(|&i| scene.parts.get(i).is_some_and(complex));
    let mut sampled = 0;
    let parts = scene
        .parts
        .iter()
        .enumerate()
        .map(|(index, part)| {
            let focused = reserved == Some(index);
            let sample =
                focused || (sampled < 4 - usize::from(reserved.is_some()) && complex(part));
            sampled += usize::from(sample && !focused);
            let mut row = geometry(part, sample)?;
            row["material"] = json!(part.material);
            row["current_colors"] = current_colors(d, part)?;
            if let Some(link) = d.link(&part.id) {
                row["link"] = json!(link.id);
            }
            if let Some(bands) = d.colors.get(&part.id) {
                row["bands"] = json!(bands);
            }
            Ok(row)
        })
        .collect::<Result<Vec<_>>>()?;
    let fit = scene.fit_with(&d.clearance_for(scene.printer, &d.clearance));
    let mut summary = json!({"conflict_count":fit.errors.len(),"warning_count":fit.warnings.len()});
    if !parts.is_empty() {
        summary["min"] = json!(fit.min);
        summary["max"] = json!(fit.max);
    }
    let active = number == d.plate();
    summary["conflicts"] = json!(fit
        .errors
        .into_iter()
        .take(if active { 12 } else { 3 })
        .collect::<Vec<_>>());
    summary["warnings"] = json!(fit
        .warnings
        .into_iter()
        .take(if active { 8 } else { 2 })
        .collect::<Vec<_>>());
    let hardware = d.hardware.get(scene.printer);
    Ok(
        json!({"plate":number,"full_plate":false,"printer":printer_name(&scene.printer),
        "surface":hardware.surface.studio_name(),"nozzle_mm":hardware.nozzle.mm(),
        "bed_mm":scene.printer.volume_mm(),
        "excluded_corner_from_origin_mm":scene.printer.excluded_corner_mm(),
        "spacing_mm":scene.spacing_mm,"fit":summary,"part_count":parts.len(),"parts":parts}),
    )
}

/// Resolve relative comparisons against the displayed revision. A historical
/// request may never reach forward into a later branch or the live draft.
fn history(
    b: &Bench,
    checkpoint: &str,
    pinned: bool,
    compare: &str,
    data: &mut Value,
) -> Result<()> {
    let commits = b.project.history(checkpoint)?;
    let (branches, tags) = if pinned {
        b.project.history_names(checkpoint)?
    } else {
        (b.project.branches()?, b.project.tags()?)
    };
    if !compare.is_empty() {
        let revision = if pinned {
            let expression = match compare.strip_prefix("HEAD") {
                Some(s) if s.is_empty() || s.starts_with(['~', '^']) => format!("{checkpoint}{s}"),
                _ => compare.to_owned(),
            };
            let rev = b.project.resolve(&expression)?;
            ensure!(
                commits.iter().any(|(id, _)| id == &rev),
                "Choose a comparison from this checkpoint's history"
            );
            rev
        } else {
            b.project.resolve(compare)?
        };
        let old = Design::read_supported(&b.project.scene(&revision)?)?;
        let mut parts = Vec::new();
        for (i, scene) in old.plates().enumerate() {
            for part in &scene.parts {
                let mut row = geometry(part, false)?;
                row["plate"] = json!(i + 1);
                row["current_colors"] = current_colors(&old, part)?;
                parts.push(row);
            }
        }
        data["comparison"] = json!({"revision":revision,"part_count":parts.len(),"parts":parts});
    }
    data["history"] = json!({"commits":commits,"tags":tags,"branches":branches});
    data["tests"] = json!(b.project.tests(checkpoint)?.into_iter().map(|t|
        json!({"part":t.part_id,"outcome":t.outcome,"notes":t.notes,"recorded":t.recorded_at})
    ).collect::<Vec<_>>());
    Ok(())
}

pub(super) fn snapshot(
    b: &Bench,
    d: &Design,
    selected: usize,
    checkpoint: &str,
    pinned: bool,
    compare: &str,
    mut data: Value,
) -> Result<Snapshot> {
    let mut project = plate(d, &d.scene, d.plate(), Some(selected))?;
    project["other_plates"] = json!(d
        .plates()
        .enumerate()
        .filter(|(i, _)| *i + 1 != d.plate())
        .map(|(i, scene)| plate(d, scene, i + 1, None))
        .collect::<Result<Vec<_>>>()?);
    project["checkpoint"] = json!(checkpoint);
    project["total_plates"] = json!(d.count());
    project["selected_id"] = json!(d.scene.parts.get(selected).map(|p| &p.id));
    project["read_only"] = json!(pinned);
    project["dirty"] = json!(!pinned && b.project.draft()?.is_some());
    project["units"] = json!("mm");
    project["clearance"] = json!(d.effective_clearance(&d.clearance));
    // Reserve the longer JSON boolean until the transmitted targets are known.
    project["full_plate"] = json!(false);
    if !pinned {
        project["name"] = json!(b.project.name());
        project["branch"] = json!(b.project.branch()?);
    }
    data["project"] = project;
    history(b, checkpoint, pinned, compare.trim(), &mut data)?;
    let mut colors = materials::add(b, d, pinned, &mut data)?;
    limits::fit(&mut data)?;

    // Derive permissions from the exact transmitted subset after compaction.
    // Whole-plate operations need all IDs, including on non-active plates.
    let scope = |plate: &mut Value| {
        let parts: BTreeSet<String> = plate["parts"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|part| part["id"].as_str())
            .filter(|id| !id.is_empty())
            .map(String::from)
            .collect();
        let complete = plate["part_count"] == parts.len();
        plate["full_plate"] = json!(complete);
        PlateScope { parts, complete }
    };
    let active = scope(&mut data["project"]);
    let others = data["project"]["other_plates"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .map(|plate| (plate["plate"].as_u64().unwrap() as usize, scope(plate)))
        .collect();
    if !pinned {
        colors.truncate(data["available_colors"].as_array().unwrap().len());
        colors.retain(|color| !color.compatible_plates.is_empty());
    }
    let text = serde_json::to_string(&data)?;
    bounded(&text, limits::MAX_TEXT)
        .context("Project context exceeds the ChatGPT request limits")?;
    Ok(Snapshot {
        text,
        targets: active.parts,
        branches: data["history"]["branches"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        full_plate: active.complete,
        others,
        available_colors: colors,
    })
}
