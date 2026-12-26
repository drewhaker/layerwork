//! Checkpoint assignments are immutable. The live inventory is descriptive
//! unless a compatible, in-stock revision survives request compaction.
use super::*;
use crate::{colors::Shelf, materials::Observation};

fn palette(b: &Bench, d: &Design) -> Result<Vec<SharedColor>> {
    let lib = b.materials().lib;
    let rows = lib.profile_records()?;
    let shelf = Shelf::from_library(lib, &rows)?;
    let mut colors = Vec::new();
    for row in rows {
        if !shelf.eligible.contains(&row.id) || bounded(&row.id, 128).is_err() {
            continue;
        }
        let f: Filament = serde_json::from_slice(&row.profile)?;
        ensure!(f.id == row.id, "A library revision has the wrong identity");
        let compatible_plates = d
            .plates()
            .enumerate()
            .filter(|(_, scene)| f.compatible(scene.printer, d.wall_speed).is_ok())
            .map(|(i, _)| i + 1)
            .collect::<Vec<_>>();
        let compatible = compatible_plates.contains(&d.plate());
        colors.push(SharedColor {
            profile_id: f.id,
            name: f.name,
            family: f.family,
            hex: f.color,
            compatible,
            compatible_plates,
        });
    }
    // Prefer actionable choices if a very large library needs shortening.
    colors.sort_by_key(|c| (!c.compatible, c.compatible_plates.is_empty()));
    Ok(colors)
}

fn profile(f: &Filament) -> Value {
    let x = f.properties();
    let c = x.claims;
    json!({
        "revision":f.id,"name":f.name,"family":f.family,"color":f.color,
        "nozzle_c":f.nozzle_c,"bed_c":f.bed_c,"printer":x.printer,
        "tuning":x.tuning,"wall_limit_mm_s":x.wall_limit_mm_s,
        "diameter_mm":x.diameter_mm,"nozzle_mm":x.nozzle_mm,"surface":x.surface,
        "printed_ranges":{"nozzle":c.nozzle,"first_nozzle":c.first_nozzle,
            "bed":c.bed,"first_bed":c.first_bed,"speed":c.speed}
    })
}

pub(super) fn add(
    b: &Bench,
    d: &Design,
    pinned: bool,
    data: &mut Value,
) -> Result<Vec<SharedColor>> {
    let mut profiles = BTreeSet::new();
    let mut links = BTreeSet::new();
    let mut settings = Vec::new();
    let mut pairs = Vec::new();
    // Put the active plate's material settings first. Repeated parts share
    // one profile and one link entry, including when used on other plates.
    let other = d
        .plates()
        .enumerate()
        .filter(|(i, _)| i + 1 != d.plate())
        .map(|(_, p)| p);
    for scene in std::iter::once(&d.scene).chain(other) {
        for id in d.material_order(scene) {
            if !profiles.contains(&id) {
                settings.push(profile(
                    d.profiles.get(&id).context("Missing assigned material")?,
                ));
                profiles.insert(id);
            }
        }
        for part in &scene.parts {
            if let Some(link) = d.link(&part.id) {
                if links.insert(&link.id) {
                    pairs.push(json!({
                        "id":link.id,"members":link.members,"printer":link.printer,
                        "common_bed":[link.first_bed,link.bed],"process":link.process,
                        "rationale":link.rationale,"confirmed":link.confirmed,
                        "wall_limit_mm_s":link.limit(&d.profiles)?,
                        "compatibility_unknown":link.validate(&d.profiles)?
                    }));
                }
            }
        }
    }
    // Mirror the effective standard settings used for Studio handoff when
    // the project has no explicitly pinned process revision.
    let mut process = d.process.clone().unwrap_or_default();
    if d.process.is_none() {
        process.outer_mm_s = d.wall_speed;
        process.settings.brim_mm = d.clearance.brim_mm;
    }
    data["materials"] = json!({"profiles":settings,"links":pairs,
        "outer_wall_mm_s":d.wall_speed,"process":process,"process_pinned":d.process.is_some()});
    if pinned {
        return Ok(Vec::new());
    }
    let colors = palette(b, d)?;
    data["available_color_count"] = json!(colors.len());
    data["available_colors"] = json!(colors);
    let lib = b.materials().lib;
    data["materials"]["confirmed_trays"] =
        json!(lib.slot_confirmation(printer_name(&d.scene.printer))?);
    let mut tests = Vec::new();
    for row in lib.material_tests()? {
        let t = row.test;
        if !t
            .profile_id
            .as_ref()
            .is_some_and(|id| profiles.contains(id))
            && !t.link_id.as_ref().is_some_and(|id| links.contains(id))
        {
            continue;
        }
        let mut result = json!({
            "profile":t.profile_id,"link":t.link_id,"process":t.process_id,
            "printer":t.printer,"surface":t.surface,"nozzle_mm":t.nozzle_mm,
            "outcome":t.outcome,"notes":t.notes,"recorded":row.recorded_at
        });
        if let Ok(o) = serde_json::from_slice::<Observation>(&t.details) {
            result["measurements"] = json!({
                "band_map":o.band_map,"speed_strip":o.speed_strip,
                "candidates_c":o.candidates_c,"confirmed_c":o.confirmed_c,"joint":o.joint
            });
        }
        tests.push(result);
    }
    data["materials"]["tests"] = Value::Array(tests);
    Ok(colors)
}
