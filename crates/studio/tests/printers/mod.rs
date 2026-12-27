//! Cross-check the generated package against the BBL profile catalogue.
use super::*;
use layerwork_domain::Printer;
use serde_json::{json, Value};
use std::io::Read;

fn config(path: &Path) -> Value {
    let mut archive = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    serde_json::from_reader(archive.by_name("Metadata/project_settings.config").unwrap()).unwrap()
}

#[test]
fn every_machine_and_nozzle_selects_its_installed_process() {
    let temp = tempfile::tempdir().unwrap();
    check_catalog(temp.path());
}

#[test]
#[ignore = "writes the full printer and nozzle catalog for a real Studio round trip"]
fn studio_catalog_plates() {
    let dst = std::env::var_os("LAYERWORK_REFERENCE_DIR").expect("set LAYERWORK_REFERENCE_DIR");
    check_catalog(Path::new(&dst));
}

fn check_catalog(output: &Path) {
    // Model names, process IDs and print envelopes are independent inputs
    // here so a profile mapping error cannot pass the encoder's own checks.
    let machines = [
        ("A1", "A1", [256, 256, 256]),
        ("A1 mini", "A1M", [180, 180, 180]),
        ("A2L", "A2L", [330, 320, 325]),
        ("P1P", "P1P", [256, 256, 250]),
        ("P1S", "X1C", [256, 256, 250]),
        ("P2S", "P2S", [256, 256, 256]),
        ("P3C", "P3C", [256, 256, 260]),
        ("X1", "X1C", [256, 256, 250]),
        ("X1 Carbon", "X1C", [256, 256, 250]),
        ("X1E", "X1C", [256, 256, 250]),
        ("X2D", "X2D", [256, 256, 261]),
        ("H2S", "H2S", [340, 320, 340]),
        ("H2D", "H2D", [350, 320, 325]),
        ("H2D Pro", "H2DP", [350, 320, 325]),
        ("H2C", "H2C", [330, 320, 325]),
        ("H3C", "H3C", [330, 320, 325]),
    ];
    assert_eq!(
        machines.len(),
        Printer::ALL
            .iter()
            .filter(|p| p.brand() == layerwork_domain::Brand::BambuLab)
            .count()
    );
    let mut plate = sample(true);
    for part in &mut plate.parts {
        for point in &mut part.vertices {
            point[1] += 30.;
        }
    }
    let mut settings = grouped_settings();
    for (name, model, [width, depth, height]) in machines {
        plate.printer = name.into();
        for nozzle in Nozzle::ALL {
            settings.hardware.nozzle = nozzle;
            settings.process.layer_height_mm = nozzle.mm() / 2.;
            let artifact = write_project_with(output, &plate, &settings).unwrap();
            assert_eq!(artifact.manifest["printer"], name);
            let cfg = config(&artifact.path);
            let mm = nozzle.mm().to_string();
            assert_eq!(
                cfg["printer_settings_id"],
                format!("Bambu Lab {name} {mm} nozzle")
            );
            let large = if name == "X1" { "X1" } else { model };
            let strength = if name == "A1" { "Strength" } else { "Standard" };
            let process = match nozzle {
                Nozzle::Mm02 => format!("0.10mm Standard @BBL {model} 0.2 nozzle"),
                Nozzle::Mm04 => format!("0.20mm Standard @BBL {model}"),
                Nozzle::Mm06 => format!("0.30mm {strength} @BBL {large} 0.6 nozzle"),
                Nozzle::Mm08 => format!("0.40mm Standard @BBL {large} 0.8 nozzle"),
            };
            assert_eq!(cfg["print_settings_id"], process);
            assert_eq!(
                cfg["printable_area"],
                json!([
                    "0x0",
                    format!("{width}x0"),
                    format!("{width}x{depth}"),
                    format!("0x{depth}")
                ])
            );
            assert_eq!(cfg["printable_height"], height.to_string());
            let corner = matches!(name, "P1P" | "P1S" | "X1" | "X1 Carbon" | "X1E");
            assert_eq!(
                cfg.get("bed_exclude_area"),
                corner
                    .then(|| json!(["0x0", "18x0", "18x28", "0x28"]))
                    .as_ref()
            );
            let reach = match name {
                "X2D" => Some(json!([
                    "0x0,256x0,256x256,0x256",
                    "20.5x0,256x0,256x256,20.5x256"
                ])),
                "H2D" | "H2D Pro" => Some(json!([
                    "0x0,325x0,325x320,0x320",
                    "25x0,350x0,350x320,25x320"
                ])),
                "H2C" => Some(json!([
                    "0x0,325x0,325x320,0x320",
                    "25x0,330x0,330x320,25x320"
                ])),
                _ => None,
            };
            assert_eq!(cfg.get("extruder_printable_area"), reach.as_ref());
            let dual = reach.is_some();
            assert_eq!(
                cfg["nozzle_diameter"],
                json!(vec![mm; if dual { 2 } else { 1 }])
            );
            assert_eq!(cfg["wipe_tower_x"], json!([if dual { "40" } else { "15" }]));
            assert_eq!(cfg["wipe_tower_y"], json!([(depth - 50).to_string()]));
        }
    }
}

#[test]
fn rectangular_plates_have_distinct_column_and_row_offsets() {
    let temp = tempfile::tempdir().unwrap();
    for (model, x) in [("H2D", 420.), ("H2S", 408.), ("A2L", 396.)] {
        let mut plates = multi_plate(false);
        for (plate, _) in &mut plates {
            plate.printer = model.into();
        }
        let export = write_plates_tracked(temp.path(), &plates, |_| Ok(())).unwrap();
        let origins = &export.manifest["plates"];
        assert_eq!(origins[1]["origin_mm"], json!([x, 0.]));
        assert_eq!(origins[2]["origin_mm"], json!([0., -384.]));
        assert_eq!(
            config(&export.path)["wipe_tower_y"],
            json!(["270", "270", "270"])
        );
        let mut archive = zip::ZipArchive::new(fs::File::open(&export.path).unwrap()).unwrap();
        let mut xml = String::new();
        archive
            .by_name("3D/3dmodel.model")
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        let document = roxmltree::Document::parse(&xml).unwrap();
        let offsets = document
            .descendants()
            .filter(|n| n.has_tag_name("item"))
            .filter_map(|n| n.attribute("transform"))
            .collect::<Vec<_>>();
        assert_eq!(
            offsets,
            [
                format!("1 0 0 0 1 0 0 0 1 {x} 0 0"),
                "1 0 0 0 1 0 0 0 1 0 -384 0".into()
            ]
        );
    }
}

#[test]
fn envelopes_check_xyz_separately_and_reject_unknown_models() {
    let temp = tempfile::tempdir().unwrap();
    let mut plate = sample(false);
    plate.printer = "H2D".into();
    for v in &mut plate.parts[0].vertices {
        v[0] += 330.;
        v[1] += 300.;
        v[2] += 315.;
    }
    write_project(temp.path(), &plate).unwrap();
    for (index, axis) in [(1, 0), (2, 1), (3, 2)] {
        let mut out = plate.clone();
        out.parts[0].vertices[index][axis] += 0.01;
        assert!(write_project(temp.path(), &out).is_err());
    }
    let mut invalid = sample(false);
    invalid.printer = "Unknown".into();
    assert!(write_project(temp.path(), &invalid).is_err());
}

#[test]
fn a_corner_crossing_or_brim_blocks_publication_even_on_a_later_plate() {
    let temp = tempfile::tempdir().unwrap();
    let mut plates = multi_plate(false);
    for (plate, _) in &mut plates {
        plate.printer = "P1S".into();
    }
    let mut last = plates[0].clone();
    last.1.process.brim_mm = 0.;
    let part = &mut last.0.parts[0];
    part.triangles = vec![[0, 1, 2]];
    // All three vertices are outside the corner, yet the edge crosses it.
    part.vertices = vec![[10., 30., 0.], [20., 10., 0.], [30., 35., 0.]];
    assert!(write_project(temp.path(), &last.0).is_err());
    // This diagonal passes clear with no brim, even though its bounding
    // rectangle overlaps the exclusion. The 2.5 mm brim reaches the corner.
    last.0.parts[0].vertices = vec![[10., 40., 0.], [27., 20., 0.], [37., 31., 0.]];
    write_project_with(temp.path(), &last.0, &last.1).unwrap();
    last.1.process.brim_mm = 2.5;
    plates.push(last);
    let error = write_plates_tracked(temp.path(), &plates, |_| {
        panic!("Published a blocked plate")
    })
    .unwrap_err();
    let reason = format!("{error:#}");
    assert!(
        reason.contains("Plate 4") && reason.contains("reserved front-left corner"),
        "{reason}"
    );
}
