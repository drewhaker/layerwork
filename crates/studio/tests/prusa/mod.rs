use super::*;
use std::io::Read;

fn fixture() -> (Plate, ExportSettings) {
    let mut plate = inlay_plate(false);
    plate.printer = "XL 2T".into();
    for material in &mut plate.materials {
        material.slot = None;
    }
    (plate, grouped_settings())
}

fn read(file: &Path, name: &str) -> String {
    let mut zip = zip::ZipArchive::new(fs::File::open(file).unwrap()).unwrap();
    let mut data = String::new();
    zip.by_name(name)
        .unwrap()
        .read_to_string(&mut data)
        .unwrap();
    data
}

// Independent expectations from PrusaResearch.ini supplied with 2.9.8.
fn check_prusa_catalog(dir: &Path) {
    let mut plate = sample(false);
    let mut settings = grouped_settings();
    settings.groups.clear();
    settings.filaments.truncate(1);
    settings.process.prime_tower = false;
    for (label, model, tools, [x, y, z]) in [
        ("MINI", "MINIIS", 1, [180, 180, 180]),
        ("MK3S", "MK3S", 1, [250, 210, 210]),
        ("MK4S", "MK4S", 1, [250, 210, 220]),
        ("MK4S MMU3", "MK4SMMU3", 5, [250, 210, 220]),
        ("CORE One", "COREONE", 1, [250, 220, 270]),
        ("CORE One L", "COREONEL", 1, [300, 300, 330]),
        ("XL", "XLIS", 1, [360, 360, 360]),
        ("XL 2T", "XL2IS", 2, [360, 360, 360]),
        ("XL 5T", "XL5IS", 5, [360, 360, 360]),
    ] {
        plate.printer = label.to_owned();
        for nozzle in Nozzle::ALL {
            settings.hardware.nozzle = nozzle;
            settings.process.layer_height_mm = nozzle.mm() / 2.;
            let result = write_project_with(dir, &plate, &settings);
            if nozzle == Nozzle::Mm02 || (label == "MK4S MMU3" && nozzle == Nozzle::Mm08) {
                assert!(result.is_err());
                continue;
            }
            let file = result.unwrap();
            let text = read(&file.path, "Metadata/Slic3r_PE.config");
            let nozzles = vec![nozzle.mm().to_string(); tools].join(",");
            for expected in [
                format!("printer_model = {model}"),
                format!("bed_shape = 0x0,{x}x0,{x}x{y},0x{y}"),
                format!("max_print_height = {z}"),
                format!("nozzle_diameter = {nozzles}"),
                format!(
                    "single_extruder_multi_material = {}",
                    u8::from(label == "MK4S MMU3")
                ),
            ] {
                assert!(
                    text.lines()
                        .any(|line| line.strip_prefix("; ") == Some(&expected)),
                    "{label}: {expected}"
                );
            }
        }
    }
}

#[test]
fn prusa_catalog_uses_supported_machine_ids_nozzles_and_dimensions() {
    check_prusa_catalog(tempfile::tempdir().unwrap().path());
}

#[test]
fn prusa_preserves_volumes_extruders_and_process() {
    let dir = tempfile::tempdir().unwrap();
    let (mut p, s) = fixture();
    p.parts[1].name = "Accent \"A\" & <pin>".into();
    p.materials[0].name = "Red; blue \"PLA\"".into();
    let a = write_project_with(dir.path(), &p, &s).unwrap();
    assert_eq!(a.manifest["serializer"], "layerwork-prusa-v1");
    let text = read(&a.path, "Metadata/Slic3r_PE.config");
    for row in [
        "printer_model = XL2IS",
        "temperature = 205,220",
        "first_layer_temperature = 207,225",
        "bed_temperature = 55,55",
        "layer_height = 0.16",
        "first_layer_height = 0.2",
        "extrusion_multiplier = 0.98,1.02",
        "brim_width = 2.5",
        "wipe_tower = 1",
        "support_material = 1",
        "filament_colour = \"#187B82\";\"#F6A036\"",
    ] {
        assert!(text.contains(row), "{row}");
    }
    let meta = read(&a.path, "Metadata/Slic3r_PE_model.config");
    let config = roxmltree::Document::parse(&meta).unwrap();
    let volumes = config
        .descendants()
        .filter(|n| n.has_tag_name("volume"))
        .collect::<Vec<_>>();
    assert_eq!(volumes.len(), 2);
    assert_eq!(
        volumes[1]
            .attribute("firstid")
            .unwrap()
            .parse::<usize>()
            .unwrap(),
        p.parts[0].triangles.len()
    );
    assert!(volumes[1]
        .children()
        .any(|m| m.attribute("key") == Some("extruder") && m.attribute("value") == Some("2")));
    let replay = write_project_with(dir.path(), &p, &s).unwrap();
    assert_eq!(a.sha256, replay.sha256);
}

#[test]
fn prusa_bed_grid_and_material_limits() {
    let dir = tempfile::tempdir().unwrap();
    let mut plates = vec![fixture(); 9];
    let a = write_plates_tracked(dir.path(), &plates, |_| Ok(())).unwrap();
    assert_eq!(
        a.manifest["plates"][2]["origin_mm"],
        serde_json::json!([0., 460.])
    );
    assert_eq!(
        a.manifest["plates"][8]["origin_mm"],
        serde_json::json!([920., 920.])
    );
    plates.push(fixture());
    assert!(write_plates_tracked(dir.path(), &plates, |_| panic!()).is_err());
    let (mut p, s) = fixture();
    p.printer = "MK4S".into();
    assert!(write_project_with(dir.path(), &p, &s).is_err());
    p.printer = "MK4S MMU3".into();
    assert!(write_project_with(dir.path(), &p, &s).is_ok());
}

#[test]
#[ignore = "write a fixture for the optional PrusaSlicer desktop and CLI checks"]
fn prusa_reference_plates() {
    let output = std::env::var_os("LAYERWORK_PRUSA_FIXTURES").unwrap();
    let dir = Path::new(&output);
    check_prusa_catalog(dir);
    for n in [1, 3, 9] {
        let a = write_plates_tracked(dir, &vec![fixture(); n], |_| Ok(())).unwrap();
        println!("{}", a.path.display());
    }
}
