//! Filament indices in Studio must survive a partial or absent AMS tray plan.
use super::*;
use layerwork_studio::MAX_PROJECT_FILAMENTS;
use serde_json::{json, Value};

fn palette(numbers: impl IntoIterator<Item = usize>) -> (Plate, ExportSettings) {
    let mut plate = sample(false);
    let mut settings = grouped_settings();
    settings.groups.clear();
    let base = plate.materials.pop().unwrap();
    let mesh = plate.parts.pop().unwrap();
    let tuning = settings.filaments.remove(0);
    settings.filaments.clear();
    for (i, n) in numbers.into_iter().enumerate() {
        plate.materials.push(Material {
            name: format!("Sample {n}"),
            revision: format!("sample-{n}"),
            color: format!("#{n:06X}"),
            slot: match n {
                1 => Some(4),
                3 => Some(1),
                _ => None,
            },
            nozzle_c: 190 + n as u16,
            bed_c: 45 + n as u16,
            ..base.clone()
        });
        settings.filaments.push(FilamentSettings {
            first_nozzle_c: 200 + n as u16,
            first_bed_c: 50 + n as u16,
            cooling_percent: 40 + n as u8,
            ..tuning.clone()
        });
        let mut part = mesh.clone();
        part.material = i;
        part.id = format!("part-{n}");
        for v in &mut part.vertices {
            v[0] += (i % 8 * 22) as f64;
            v[1] += (i / 8 * 22) as f64;
        }
        plate.parts.push(part);
    }
    (plate, settings)
}

fn project_settings(path: &Path) -> Value {
    let mut zip = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    serde_json::from_reader(zip.by_name("Metadata/project_settings.config").unwrap()).unwrap()
}

#[test]
fn five_and_thirty_two_filaments_keep_their_settings_and_replay_exactly() {
    assert_eq!(MAX_PROJECT_FILAMENTS, 32);
    let dir = tempfile::tempdir().unwrap();
    for count in [5, 32] {
        let (mut plate, settings) = palette(1..=count);
        let export = write_project_with(dir.path(), &plate, &settings).unwrap();
        let review = &export.manifest["filament_review"];
        assert_eq!(review["filament_count"], count);
        assert_eq!(review["first_layer_bed_temperatures_differ"], true);
        assert_eq!(review["bed_temperatures_differ"], true);
        assert_eq!(
            review["unassigned_material_indices"],
            json!((1..=count)
                .filter(|n| *n != 1 && *n != 3)
                .collect::<Vec<_>>())
        );
        assert!(export.manifest["advisory"]
            .as_str()
            .unwrap()
            .contains("Assign"));
        let cfg = project_settings(&export.path);
        assert_eq!(
            cfg["different_settings_to_system"]
                .as_array()
                .unwrap()
                .len(),
            count + 2
        );
        for (i, (m, f)) in plate.materials.iter().zip(&settings.filaments).enumerate() {
            assert_eq!(export.manifest["assignments"][i]["material_index"], i + 1);
            assert_eq!(export.manifest["materials"][i]["slot"], json!(m.slot));
            assert_eq!(cfg["filament_colour"][i], m.color);
            assert_eq!(cfg["nozzle_temperature"][i], m.nozzle_c.to_string());
            assert_eq!(
                cfg["nozzle_temperature_initial_layer"][i],
                f.first_nozzle_c.to_string()
            );
            assert_eq!(cfg["textured_plate_temp"][i], m.bed_c.to_string());
            assert_eq!(
                cfg["textured_plate_temp_initial_layer"][i],
                f.first_bed_c.to_string()
            );
            assert_eq!(cfg["fan_max_speed"][i], f.cooling_percent.to_string());
        }
        let receipt: Value = serde_json::from_reader(
            fs::File::open(export.path.parent().unwrap().join("manifest.json")).unwrap(),
        )
        .unwrap();
        plate.materials = serde_json::from_value(receipt["materials"].clone()).unwrap();
        let saved = serde_json::from_value(receipt["settings"].clone()).unwrap();
        let replay = write_project_with(dir.path(), &plate, &saved).unwrap();
        assert_eq!(
            fs::read(&export.path).unwrap(),
            fs::read(replay.path).unwrap()
        );
        for m in &mut plate.materials {
            m.slot = None;
        }
        let unassigned = write_project_with(dir.path(), &plate, &saved).unwrap();
        assert_eq!(unassigned.sha256, export.sha256);
    }
}

#[test]
fn later_plates_can_reuse_unassigned_filaments_and_add_new_temperatures() {
    let dir = tempfile::tempdir().unwrap();
    let plates = [palette(1..=4), palette((5..=32).chain([3, 2]))];
    let export = write_plates_tracked(dir.path(), &plates, |_| Ok(())).unwrap();
    assert_eq!(export.manifest["filament_review"]["filament_count"], 32);
    assert_eq!(
        export.manifest["plates"][1]["material_indices"],
        json!((5..=32).chain([3, 2]).collect::<Vec<_>>())
    );
    let cfg = project_settings(&export.path);
    assert_eq!(cfg["textured_plate_temp"][31], "77");
    assert_eq!(cfg["textured_plate_temp_initial_layer"][31], "82");
    let replay = write_plates_tracked(dir.path(), &plates, |_| Ok(())).unwrap();
    assert_eq!(
        fs::read(export.path).unwrap(),
        fs::read(replay.path).unwrap()
    );
}

#[test]
fn the_thirty_third_distinct_filament_stops_publication() {
    let dir = tempfile::tempdir().unwrap();
    for plates in [vec![palette(1..=33)], vec![palette(1..=32), palette([33])]] {
        let error = write_plates_tracked(dir.path(), &plates, |_| {
            panic!("published an oversized palette")
        })
        .unwrap_err();
        assert!(format!("{error:#}").contains("32"), "{error:#}");
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
    }
}

#[test]
fn a_receipt_distinguishes_the_two_bed_stages_and_the_external_spool() {
    let dir = tempfile::tempdir().unwrap();
    let single = write_project(dir.path(), &sample(false)).unwrap();
    assert!(single.manifest.get("filament_review").is_none());
    let mut plate = sample(true);
    let mut settings = grouped_settings();
    for (first, later) in [(false, false), (true, false), (false, true)] {
        settings.filaments[1].first_bed_c = if first { 60 } else { 58 };
        plate.materials[1].bed_c = if later { 65 } else { 55 };
        let export = write_project_with(dir.path(), &plate, &settings).unwrap();
        let review = &export.manifest["filament_review"];
        assert_eq!(review["unassigned_material_indices"], json!([]));
        assert_eq!(review["first_layer_bed_temperatures_differ"], first);
        assert_eq!(review["bed_temperatures_differ"], later);
        assert!(export.manifest["advisory"]
            .as_str()
            .unwrap()
            .contains("Multiple filaments"));
    }
    // A settings-free project uses each material's bed temperature for both stages.
    plate.materials[1].slot = None;
    let export = write_project(dir.path(), &plate).unwrap();
    let review = &export.manifest["filament_review"];
    assert_eq!(review["unassigned_material_indices"], json!([2]));
    assert_eq!(review["first_layer_bed_temperatures_differ"], true);
    assert_eq!(review["bed_temperatures_differ"], true);
}
