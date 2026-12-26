//! Independent read-back of machine, process and extruder settings.
use crate::*;

// Studio represents scalar numbers as decimal strings in this format.
fn number<T: std::str::FromStr + PartialEq>(value: &Value, expected: T) -> bool {
    value
        .as_str()
        .and_then(|s| s.parse::<T>().ok())
        .is_some_and(|n| n == expected)
}

// Compare directly with immutable inputs. Re-evaluating the encoder alone
// could miss omitted fields and arrays in the wrong extruder order.
pub(super) fn settings_values(settings: &Value, p: &plan::Project<'_>) -> Result<()> {
    let hardware = p.hardware();
    let nozzle = hardware.nozzle.mm().to_string();
    let bed_key = p.bed_temperature_key();
    let initial_key = format!("{bed_key}_initial_layer");
    let model = p.printer.studio_name();
    let [width, depth, height] = p.printer.volume_mm();
    let nozzles = if p.printer.dual_nozzle() { 2 } else { 1 };
    ensure!(
        settings["printer_model"] == format!("Bambu Lab {model}")
            && settings["printer_settings_id"] == format!("Bambu Lab {model} {nozzle} nozzle")
            && settings["printer_variant"] == nozzle
            && settings["print_settings_id"] == p.process_preset()
            && settings["printable_area"]
                == json!([
                    "0x0",
                    format!("{width}x0"),
                    format!("{width}x{depth}"),
                    format!("0x{depth}")
                ])
            && number(&settings["printable_height"], height)
            && settings["curr_bed_type"] == hardware.surface.studio_name()
            && settings["nozzle_diameter"] == json!(vec![&nozzle; nozzles]),
        "Printer, plate or nozzle mismatch"
    );
    let corner = p.printer.excluded_corner_mm().map(|[x, y]| {
        json!([
            "0x0",
            format!("{x}x0"),
            format!("{x}x{y}"),
            format!("0x{y}")
        ])
    });
    ensure!(
        settings.get("bed_exclude_area") == corner.as_ref(),
        "Bed exclusion mismatch"
    );
    match (
        p.nozzle_ranges_mm(),
        settings.get("extruder_printable_area"),
    ) {
        (Some(ranges), Some(Value::Array(areas))) if areas.len() == nozzles => {
            for ([left, right], area) in ranges.into_iter().zip(areas) {
                ensure!(
                    area == &format!("{left}x0,{right}x0,{right}x{depth},{left}x{depth}"),
                    "Nozzle reach mismatch"
                );
            }
        }
        (None, None) if nozzles == 1 => {}
        _ => bail!("Nozzle reach count mismatch"),
    }
    ensure!(
        settings["outer_wall_speed"] == json!([p.outer_wall_mm_s.to_string()]),
        "Outer wall speed mismatch"
    );
    for (i, m) in p.materials.iter().enumerate() {
        let tuning = p.settings.as_ref().map(|s| &s.filaments[i]);
        let first_nozzle = tuning.map_or(m.nozzle_c, |t| t.first_nozzle_c);
        let first_bed = tuning.map_or(m.bed_c, |t| t.first_bed_c);
        ensure!(
            settings["filament_settings_id"][i] == m.name
                && settings["filament_type"][i] == m.family
                && settings["filament_colour"][i] == m.color
                && settings["filament_diameter"][i] == "1.75"
                && number(&settings["nozzle_temperature"][i], m.nozzle_c)
                && number(
                    &settings["nozzle_temperature_initial_layer"][i],
                    first_nozzle
                )
                && number(&settings[bed_key][i], m.bed_c)
                && number(&settings[&initial_key][i], first_bed),
            "Profile or temperature mismatch on filament {}",
            i + 1
        );
        if let Some(t) = tuning {
            ensure!(
                number(&settings["filament_flow_ratio"][i], t.flow_ratio)
                    && number(
                        &settings["filament_max_volumetric_speed"][i],
                        t.max_volumetric_mm3_s
                    )
                    && number(&settings["fan_min_speed"][i], t.cooling_percent)
                    && number(&settings["fan_max_speed"][i], t.cooling_percent),
                "Flow or cooling mismatch on filament {}",
                i + 1
            );
        }
    }
    if let Some(s) = &p.settings {
        // The desktop imports overrides only when their names appear in
        // the per-process and per-filament slots before the printer slot.
        let overrides = settings["different_settings_to_system"]
            .as_array()
            .context("Missing desktop preset overrides")?;
        ensure!(
            overrides.len() == p.materials.len() + 2,
            "Incomplete desktop preset overrides"
        );
        for (index, set) in overrides[..=p.materials.len()].iter().enumerate() {
            let keys = set
                .as_str()
                .context("Malformed desktop preset overrides")?
                .split(';')
                .collect::<HashSet<_>>();
            let required: &[&str] = if index == 0 {
                &[
                    "layer_height",
                    "outer_wall_speed",
                    "inner_wall_speed",
                    "initial_layer_speed",
                    "brim_type",
                    "brim_width",
                    "enable_support",
                    "enable_prime_tower",
                ]
            } else {
                &[
                    "filament_type",
                    "filament_diameter",
                    "filament_flow_ratio",
                    "filament_max_volumetric_speed",
                    "fan_min_speed",
                    "fan_max_speed",
                    "nozzle_temperature",
                    "nozzle_temperature_initial_layer",
                    bed_key,
                    &initial_key,
                ]
            };
            ensure!(
                required.iter().all(|key| keys.contains(key)),
                "Incomplete desktop override list at index {index}"
            );
        }
        let process = &s.process;
        ensure!(
            number(&settings["layer_height"], process.layer_height_mm)
                && settings["initial_layer_speed"] == json!([process.first_layer_mm_s.to_string()])
                && settings["inner_wall_speed"] == json!([process.inner_wall_mm_s.to_string()])
                && number(&settings["brim_width"], process.brim_mm)
                && settings["brim_type"]
                    == if process.brim_mm > 0. {
                        "outer_only"
                    } else {
                        "no_brim"
                    }
                && number(&settings["enable_support"], u8::from(process.support))
                && number(
                    &settings["enable_prime_tower"],
                    u8::from(process.prime_tower)
                ),
            "Process profile mismatch"
        );
        if process.prime_tower {
            let x = if p.printer.dual_nozzle() { "40" } else { "15" };
            for i in 0..p.beds.len() {
                ensure!(
                    settings["wipe_tower_x"][i] == x
                        && number(&settings["wipe_tower_y"][i], depth - 50.),
                    "Prime tower position mismatch on plate {}",
                    i + 1
                );
            }
        }
    }
    for (key, value) in settings
        .as_object()
        .context("Expected a Studio settings object")?
    {
        if key == "wipe_tower_x" || key == "wipe_tower_y" {
            ensure!(
                value.as_array().is_some_and(|v| v.len() == p.beds.len()),
                "Prime tower array length mismatch for {key}"
            );
        } else if key.starts_with("filament_")
            || key.starts_with("nozzle_temperature")
            || key.starts_with(bed_key)
            || key.starts_with("fan_")
        {
            ensure!(
                value
                    .as_array()
                    .is_some_and(|v| v.len() == p.materials.len()),
                "Per-material array length mismatch for {key}"
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_reader_rejects_missing_overrides_swapped_filaments_and_wrong_bed_positions() {
        let plates = [1, 3].map(|slot| {
            let material = Material {
                revision: format!("pla-{slot}"),
                name: "PLA".into(),
                family: "PLA".into(),
                color: "#008877".into(),
                nozzle_c: 200 + u16::from(slot),
                bed_c: 55,
                slot: Some(slot),
            };
            let profile = FilamentSettings {
                first_nozzle_c: 210 + u16::from(slot),
                first_bed_c: 58,
                flow_ratio: 0.99,
                cooling_percent: 60 + slot,
                max_volumetric_mm3_s: 12.,
                measured_k: None,
            };
            let plate = Plate {
                project_id: "sample".into(),
                revision: "r1".into(),
                printer: "A1 mini".into(),
                materials: vec![material],
                outer_wall_mm_s: 40.,
                parts: vec![Part {
                    id: "pin".into(),
                    name: "Pin".into(),
                    material: 0,
                    vertices: vec![[1., 1., 0.], [2., 1., 0.], [1., 2., 0.]],
                    triangles: vec![[0, 1, 2]],
                }],
            };
            let settings = ExportSettings {
                hardware: Default::default(),
                filaments: vec![profile],
                groups: vec![],
                process: ProcessSettings {
                    layer_height_mm: 0.16,
                    inner_wall_mm_s: 72.,
                    first_layer_mm_s: 22.,
                    brim_mm: 2.5,
                    support: true,
                    prime_tower: true,
                },
            };
            (plate, settings)
        });
        let project = plan::Project::multiple(&plates).unwrap();
        let original = package::settings(&project);
        settings_values(&original, &project).unwrap();
        for (key, value) in [
            ("printer_model", json!("Bambu Lab A1")),
            ("printer_variant", json!("0.8")),
            ("print_settings_id", json!("Unrelated")),
            ("curr_bed_type", json!("High Temp Plate")),
            ("nozzle_diameter", json!(["0.2"])),
            ("nozzle_temperature", json!(["203", "201"])),
            ("nozzle_temperature_initial_layer", json!(["213", "211"])),
            ("fan_min_speed", json!(["63", "61"])),
            ("textured_plate_temp_initial_layer", json!(["55", "55"])),
            ("filament_flow_ratio", json!([0.99, 0.99])),
            ("inner_wall_speed", json!(["40"])),
            ("different_settings_to_system", json!(["", "", "", ""])),
            ("wipe_tower_y", json!(["130", "206"])),
            ("wipe_tower_x", json!(["15"])),
        ] {
            let mut wrong = original.clone();
            wrong[key] = value;
            assert!(settings_values(&wrong, &project).is_err(), "{key}");
        }

        let (mut wide, settings) = plates[0].clone();
        wide.printer = "H2D".into();
        let project = plan::Project::single(&wide, Some(&settings)).unwrap();
        let original = package::settings(&project);
        settings_values(&original, &project).unwrap();
        for (key, value) in [
            (
                "printable_area",
                json!(["0x0", "350x0", "350x350", "0x350"]),
            ),
            ("printable_height", json!("350")),
            ("nozzle_diameter", json!(["0.4"])),
            (
                "extruder_printable_area",
                json!(["0x0,325x0,325x320,0x320"]),
            ),
            ("wipe_tower_x", json!(["15"])),
            ("bed_exclude_area", json!(["0x0", "18x0", "18x28", "0x28"])),
        ] {
            let mut wrong = original.clone();
            wrong[key] = value;
            assert!(settings_values(&wrong, &project).is_err(), "{key}");
        }

        let mut reserved = wide;
        reserved.printer = "X1 Carbon".into();
        for v in &mut reserved.parts[0].vertices {
            v[0] += 30.;
        }
        let project = plan::Project::single(&reserved, None).unwrap();
        let mut wrong = package::settings(&project);
        settings_values(&wrong, &project).unwrap();
        wrong.as_object_mut().unwrap().remove("bed_exclude_area");
        assert!(settings_values(&wrong, &project).is_err());
    }
}
