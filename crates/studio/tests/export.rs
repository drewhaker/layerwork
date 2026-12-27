use layerwork_domain::{BuildSurface, Hardware, Nozzle};
use layerwork_studio::{
    launch, write_plates_tracked, write_project, write_project_tracked, write_project_with,
    ExportSettings, FilamentSettings, Material, Part, Plate, ProcessSettings,
};
use std::fs;
use std::path::Path;

mod printers;
mod prusa;

fn sample(dual: bool) -> Plate {
    let material = Material {
        revision: "pla-r1".into(),
        name: "Layerwork PLA".into(),
        family: "PLA".into(),
        color: "#149944".into(),
        nozzle_c: 205,
        bed_c: 55,
        slot: if dual { Some(1) } else { None },
    };
    let part = Part {
        id: "p1".into(),
        name: "Body & <pin>".into(),
        vertices: vec![
            [10., 10., 0.],
            [20., 10., 0.],
            [10., 20., 0.],
            [10., 10., 10.],
        ],
        triangles: vec![[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]],
        material: 0,
    };
    let mut p = Plate {
        project_id: "example".into(),
        revision: "checkpoint".into(),
        printer: "A1".into(),
        materials: vec![material],
        parts: vec![part],
        outer_wall_mm_s: 40.,
    };
    if dual {
        p.materials.push(Material {
            revision: "silk-r1".into(),
            name: "Layerwork Silk".into(),
            color: "#8811CC".into(),
            slot: Some(3),
            nozzle_c: 220,
            ..p.materials[0].clone()
        });
        let mut second = p.parts[0].clone();
        second.material = 1;
        second.name = "Accent".into();
        second.id = "p2".into();
        second.vertices.iter_mut().for_each(|v| v[0] += 24.);
        p.parts.push(second);
    }
    p
}

#[test]
fn equivalent_snapshots_generate_identical_packages_at_fresh_paths() {
    let temp = tempfile::tempdir().unwrap();
    for dual in [false, true] {
        let p = sample(dual);
        let a = write_project(temp.path(), &p).unwrap();
        let b = write_project(temp.path(), &p).unwrap();
        assert_ne!(a.path, b.path);
        assert_eq!(a.sha256, b.sha256);
        // Actual legacy bytes from the tagged standalone and dual fixtures.
        let expected = if dual {
            "495ce96c99cea54f2e48876d77f8e3ce863ccc278349cc2757f0cf18f53cc8b5"
        } else {
            "2ebcb8368bdfc3e234677a9d1da88b45c0ec1b1bda16a49c566b5eb7426863cd"
        };
        assert_eq!(a.sha256, expected);
        assert_eq!(
            a.manifest["materials"][0]["slot"],
            if dual {
                serde_json::json!(1)
            } else {
                serde_json::Value::Null
            }
        );
        assert!(a.path.parent().unwrap().join("manifest.json").is_file());
    }
}

#[test]
fn recorded_and_returned_export_paths_agree_through_an_indirect_parent() {
    let temp = tempfile::tempdir().unwrap();
    let parent = temp.path().join("nested");
    fs::create_dir(&parent).unwrap();
    let mut recorded = None;
    let artifact = write_project_tracked(&parent.join(".."), &sample(false), None, |a| {
        recorded = Some(a.path.clone());
        Ok(())
    })
    .unwrap();
    let actual = artifact.path.canonicalize().unwrap();
    assert_eq!(recorded.as_ref(), Some(&actual));
    assert_eq!(artifact.path, actual);
}

#[test]
fn aborting_a_tracked_export_keeps_the_destination_clean() {
    let temp = tempfile::tempdir().unwrap();
    let failed = write_project_tracked(temp.path(), &sample(false), None, |artifact| {
        assert!(!artifact.path.exists());
        assert_eq!(artifact.sha256, artifact.manifest["sha256"]);
        assert_eq!(
            artifact.path.file_name().unwrap().to_str().unwrap(),
            artifact.manifest["file"]
        );
        anyhow::bail!("journal unavailable")
    });
    assert_eq!(failed.unwrap_err().to_string(), "journal unavailable");
    assert_eq!(temp.path().read_dir().unwrap().count(), 0);
    let mut occupied = None;
    let raced = write_project_tracked(temp.path(), &sample(false), None, |artifact| {
        let dir = artifact.path.parent().unwrap();
        fs::create_dir(dir)?;
        occupied = Some(dir.to_owned());
        Ok(())
    });
    assert!(raced.is_err());
    assert_eq!(temp.path().read_dir().unwrap().count(), 1);
    assert_eq!(occupied.unwrap().read_dir().unwrap().count(), 0);
}

fn grouped_settings() -> ExportSettings {
    ExportSettings {
        hardware: Default::default(),
        filaments: vec![
            FilamentSettings {
                first_nozzle_c: 207,
                first_bed_c: 58,
                flow_ratio: 0.98,
                cooling_percent: 80,
                max_volumetric_mm3_s: 14.5,
                measured_k: None,
            },
            FilamentSettings {
                first_nozzle_c: 225,
                first_bed_c: 58,
                flow_ratio: 1.02,
                cooling_percent: 65,
                max_volumetric_mm3_s: 9.2,
                measured_k: None,
            },
        ],
        process: ProcessSettings {
            layer_height_mm: 0.16,
            inner_wall_mm_s: 72.,
            first_layer_mm_s: 22.,
            brim_mm: 2.5,
            support: true,
            prime_tower: true,
        },
        groups: vec![vec!["p1".into(), "p2".into()]],
    }
}

fn inlay_plate(mini: bool) -> Plate {
    use layerwork_domain::{PinRecipe, Placement, Shape};
    let center = if mini { 90. } else { 128. };
    let mut plate = sample(true);
    if mini {
        plate.printer = "A1 mini".into();
    }
    let model = layerwork_domain::Part {
        id: plate.parts[0].id.clone(),
        name: "Pin body".into(),
        shape: Shape::Pin(PinRecipe::default()),
        placement: Placement {
            xyz: [center, center, 0.],
            rotation_deg: 0.,
            ..Default::default()
        },
        material: plate.materials[0].revision.clone(),
    };
    let (body, ring) = model.inlaid_pin().unwrap();
    for (part, (name, mesh)) in plate
        .parts
        .iter_mut()
        .zip([("Pin body", body), ("Annular inlay", ring)])
    {
        part.vertices = mesh.vertices;
        part.triangles = mesh.triangles;
        part.name = name.into();
    }
    plate.materials[0].name = "Layerwork PLA+".into();
    plate.materials[0].color = "#187B82".into();
    plate.materials[1].name = "Layerwork Silk PLA".into();
    plate.materials[1].color = "#F6A036".into();
    plate
}

#[test]
fn hardware_presets_and_plate_specific_bed_temperatures_survive_packaging() {
    let temp = tempfile::tempdir().unwrap();
    let mut plate = sample(true);
    let mut settings = grouped_settings();
    for model in ["A1", "A1 mini"] {
        plate.printer = model.into();
        for (surface, key) in [
            (BuildSurface::Textured, "textured_plate_temp"),
            (BuildSurface::Smooth, "hot_plate_temp"),
            (BuildSurface::SuperTack, "supertack_plate_temp"),
            (BuildSurface::Cool, "cool_plate_temp"),
            (BuildSurface::Engineering, "eng_plate_temp"),
        ] {
            for nozzle in Nozzle::ALL {
                settings.hardware = Hardware { nozzle, surface };
                settings.process.layer_height_mm = nozzle.mm() / 2.;
                let result = write_project_with(temp.path(), &plate, &settings);
                if model == "A1 mini"
                    && matches!(surface, BuildSurface::Cool | BuildSurface::Engineering)
                {
                    assert!(result.is_err());
                    continue;
                }
                let artifact = result.unwrap();
                assert_eq!(artifact.manifest["nozzle_mm"], nozzle.mm());
                assert_eq!(artifact.manifest["surface"], surface.studio_name());
                let mut zip = zip::ZipArchive::new(fs::File::open(artifact.path).unwrap()).unwrap();
                let cfg: serde_json::Value = serde_json::from_reader(
                    zip.by_name("Metadata/project_settings.config").unwrap(),
                )
                .unwrap();
                assert_eq!(cfg["curr_bed_type"], surface.studio_name());
                assert_eq!(
                    cfg["printer_settings_id"],
                    format!("Bambu Lab {model} {} nozzle", nozzle.mm())
                );
                assert_eq!(cfg["nozzle_diameter"][0], nozzle.mm().to_string());
                assert_eq!(cfg[key], serde_json::json!(["55", "55"]));
                assert_eq!(
                    cfg[format!("{key}_initial_layer")],
                    serde_json::json!(["58", "58"])
                );
                if surface != BuildSurface::Textured {
                    assert!(cfg.get("textured_plate_temp").is_none());
                }
                let overrides = cfg["different_settings_to_system"][1].as_str().unwrap();
                assert!(overrides.contains(&format!("{key}_initial_layer")));
            }
        }
    }
    settings.hardware = Hardware {
        nozzle: Nozzle::Mm02,
        ..Default::default()
    };
    settings.process.layer_height_mm = 0.2;
    assert!(write_project_with(temp.path(), &plate, &settings).is_err());
}

#[test]
fn inlaid_pin_reopens_from_immutable_settings() {
    let temp = tempfile::tempdir().unwrap();
    for (mini, y) in [(false, "206"), (true, "130")] {
        let plate = inlay_plate(mini);
        let first = write_project_with(temp.path(), &plate, &grouped_settings()).unwrap();
        let legacy_v2 = if mini {
            "9743ce68439e17cad23d56aea9167123d5482a2647166575d63f9c606e8820fc"
        } else {
            "2b02b9cd47d2171f430ea78b49a0140d415738ed9ec18ffe623c8fe0721e1052"
        };
        assert_eq!(first.sha256, legacy_v2);
        let settings = serde_json::from_value(first.manifest["settings"].clone()).unwrap();
        let second = write_project_with(temp.path(), &inlay_plate(mini), &settings).unwrap();
        assert_eq!(first.sha256, second.sha256);
        assert_ne!(first.path, second.path);
        let mut zip = zip::ZipArchive::new(fs::File::open(first.path).unwrap()).unwrap();
        let config: serde_json::Value =
            serde_json::from_reader(zip.by_name("Metadata/project_settings.config").unwrap())
                .unwrap();
        assert_eq!(config["wipe_tower_x"], serde_json::json!(["15"]));
        assert_eq!(config["wipe_tower_y"], serde_json::json!([y]));
    }
}

fn multi_plate(mini: bool) -> Vec<(Plate, ExportSettings)> {
    let mut swatch = sample(false);
    let inlay = inlay_plate(mini);
    swatch.printer = inlay.printer.clone();
    swatch.materials[0] = inlay.materials[1].clone();
    swatch.parts[0].name = "Silk sample".into();
    for p in &mut swatch.parts[0].vertices {
        p[0] += 65.;
        p[1] += 65.;
    }
    let mut single = grouped_settings();
    single.filaments.remove(0);
    single.groups.clear();
    let mut second = inlay.clone();
    second.parts[0].name = "Copper pin".into();
    second.materials[0] = Material {
        revision: "copper-r1".into(),
        name: "Copper PLA".into(),
        slot: Some(4),
        color: "#B96348".into(),
        ..inlay.materials[0].clone()
    };
    vec![
        (swatch, single),
        (inlay, grouped_settings()),
        (second, grouped_settings()),
    ]
}

#[test]
fn multi_plate_groups_reindex_and_keep_local_ids() {
    let temp = tempfile::tempdir().unwrap();
    for (mini, stride) in [(false, 307.2), (true, 216.)] {
        let plates = multi_plate(mini);
        let a = write_plates_tracked(temp.path(), &plates, |artifact| {
            assert!(!artifact.path.exists());
            assert_eq!(artifact.manifest["plate_count"], 3);
            assert_eq!(artifact.manifest["sha256"], artifact.sha256);
            Ok(())
        })
        .unwrap();
        let m = a.manifest;
        assert_eq!(m["serializer"], "layerwork-multiplate-v3");
        assert_eq!(m["materials"][0]["slot"], 3);
        assert_eq!(m["materials"][1]["slot"], 1);
        assert_eq!(m["materials"][2]["slot"], 4);
        assert_eq!(m["plates"][1]["origin_mm"], serde_json::json!([stride, 0.]));
        assert_eq!(
            m["plates"][2]["origin_mm"],
            serde_json::json!([0., -stride])
        );
        assert_eq!(
            m["plates"][1]["material_indices"],
            serde_json::json!([2, 1])
        );
        assert_eq!(
            m["plates"][2]["material_indices"],
            serde_json::json!([3, 1])
        );
        let expected = [
            (1, 1, 1, "p1"),
            (2, 6, 2, "p1"),
            (2, 6, 1, "p2"),
            (3, 7, 3, "p1"),
            (3, 7, 1, "p2"),
        ];
        assert_eq!(m["assignments"].as_array().unwrap().len(), expected.len());
        for (i, (bed, object, material, id)) in expected.into_iter().enumerate() {
            assert_eq!(
                m["assignments"][i],
                serde_json::json!({
                    "part":id,"plate":bed,"object_id":object,"material_index":material,"mesh_id":i+1
                })
            );
        }
        let b = write_plates_tracked(temp.path(), &plates, |_| Ok(())).unwrap();
        assert_eq!(a.sha256, b.sha256);
        assert_ne!(a.path, b.path);
        let c = write_plates_tracked(temp.path(), &plates[1..2], |_| Ok(())).unwrap();
        let d = write_project_with(temp.path(), &plates[1].0, &plates[1].1).unwrap();
        assert_eq!(c.sha256, d.sha256);
        assert_eq!(c.manifest["serializer"], "layerwork-multipart-v2");
    }
}

#[test]
fn one_profile_revision_cannot_map_to_two_slots_on_any_plate() {
    let temp = tempfile::tempdir().unwrap();
    let mut p = sample(true);
    p.materials[1].revision = p.materials[0].revision.clone();
    let bad = (p, grouped_settings());
    let valid = (sample(true), grouped_settings());
    for inputs in [
        vec![bad.clone()],
        vec![bad.clone(), valid.clone()],
        vec![valid, bad],
    ] {
        let err = write_plates_tracked(temp.path(), &inputs, |_| {
            panic!("Ambiguous revision published")
        })
        .unwrap_err();
        assert!(format!("{err:#}").contains("single slot"));
    }
    assert_eq!(temp.path().read_dir().unwrap().count(), 0);
}

#[test]
fn global_material_order_is_independent_of_later_plate_local_order() {
    let temp = tempfile::tempdir().unwrap();
    let mut plates = vec![(sample(true), grouped_settings()); 2];
    // Distinct revisions can have identical display names and colors.
    for (p, _) in &mut plates {
        p.materials[1].name = p.materials[0].name.clone();
        p.materials[1].color = p.materials[0].color.clone();
    }
    let original = write_plates_tracked(temp.path(), &plates, |_| Ok(())).unwrap();
    let (second, settings) = &mut plates[1];
    second.materials.reverse();
    settings.filaments.reverse();
    for part in &mut second.parts {
        part.material = 1 - part.material;
    }
    let reordered = write_plates_tracked(temp.path(), &plates, |_| Ok(())).unwrap();
    assert_eq!(original.sha256, reordered.sha256);
    assert_eq!(
        reordered.manifest["plates"][1]["material_indices"],
        serde_json::json!([2, 1])
    );
    let assignments = reordered.manifest["assignments"].as_array().unwrap();
    for (index, entry) in assignments.iter().enumerate() {
        assert_eq!(entry["mesh_id"], index + 1);
        assert_eq!(entry["object_id"], 5 + index / 2);
        assert_eq!(entry["material_index"], 1 + index % 2);
        assert_eq!(entry["plate"], 1 + index / 2);
    }
}

#[test]
fn only_compatible_plates_can_reach_the_publication_hook() {
    let temp = tempfile::tempdir().unwrap();
    for case in 0..15 {
        let mut plates = multi_plate(false);
        match case {
            0 => plates.clear(),
            1 => plates.resize(37, plates[0].clone()),
            2 => plates[1].0.printer = "A1 mini".into(),
            3 => plates[2].0.revision = "detached".into(),
            4 => plates[2].0.project_id = "different project".into(),
            5 => plates[1].1.process.brim_mm = 0.,
            6 => plates[1].0.outer_wall_mm_s = 60.,
            7 => plates[1].0.materials[1].slot = Some(2),
            8 => plates[0].0.materials[0].slot = None,
            9 => plates[2].0.materials[0].slot = Some(1),
            10 => plates[1].1.filaments[1].cooling_percent = 60,
            11 => plates[1].1.groups[0].push("missing".into()),
            12 => plates[0].1.hardware.surface = BuildSurface::Smooth,
            13 => plates[0].1.hardware.nozzle = Nozzle::Mm06,
            _ => plates[0].1.filaments[0].first_bed_c = 57,
        }
        let result = write_plates_tracked(temp.path(), &plates, |_| {
            panic!("Accepted invalid case {case}")
        });
        assert!(result.is_err());
        assert_eq!(temp.path().read_dir().unwrap().count(), 0);
    }
    let failed = write_plates_tracked(temp.path(), &multi_plate(false), |_| {
        anyhow::bail!("canceled")
    });
    assert_eq!(failed.unwrap_err().to_string(), "canceled");
    assert_eq!(temp.path().read_dir().unwrap().count(), 0);
}

#[test]
fn external_spool_across_beds_and_grid_wrap() {
    let temp = tempfile::tempdir().unwrap();
    let mut s = grouped_settings();
    s.groups.clear();
    s.filaments.truncate(1);
    s.process.prime_tower = false;
    let plates = vec![(sample(false), s); 36];
    let a = write_plates_tracked(temp.path(), &plates, |_| Ok(())).unwrap();
    assert_eq!(a.manifest["materials"].as_array().unwrap().len(), 1);
    assert_eq!(
        a.manifest["plates"][35]["origin_mm"],
        serde_json::json!([1536., -1536.])
    );
}

#[test]
fn reject_conflicting_settings_and_broken_component_membership() {
    let temp = tempfile::tempdir().unwrap();
    let plate = sample(true);
    for case in 0..10 {
        let mut s = grouped_settings();
        match case {
            0 => s.filaments[1].first_bed_c = 101,
            1 => s.filaments[0].flow_ratio = f64::NAN,
            2 => s.filaments[1].measured_k = Some(0.021),
            3 => s.process.layer_height_mm = 0.52,
            4 => s.filaments[0].cooling_percent = 120,
            5 => s.filaments[0].max_volumetric_mm3_s = 0.,
            6 => s.groups[0][1] = "lost".into(),
            7 => s.groups[0][1] = "p1".into(),
            8 => s.groups.push(s.groups[0].clone()),
            _ => s.filaments.clear(),
        }
        assert!(
            write_project_with(temp.path(), &plate, &s).is_err(),
            "case {case}"
        );
    }
    assert_eq!(temp.path().read_dir().unwrap().count(), 0);
}

#[test]
fn grouped_parts_share_a_single_build_item_and_keep_distinct_extruders() {
    use std::io::Read;
    let temp = tempfile::tempdir().unwrap();
    let mut plate = sample(true);
    let mut standalone = plate.parts[0].clone();
    standalone.id = "p3".into();
    standalone.name = "Spacer".into();
    for v in &mut standalone.vertices {
        v[1] += 40.;
    }
    plate.parts.insert(1, standalone);
    let settings = grouped_settings();
    let artifact = write_project_with(temp.path(), &plate, &settings).unwrap();
    let assignments = artifact.manifest["assignments"].as_array().unwrap();
    assert_eq!(assignments[0]["object_id"], 4);
    assert_eq!(assignments[1]["object_id"], 4);
    assert_eq!(assignments[1]["mesh_id"], 3);
    assert_eq!(assignments[1]["material_index"], 2);
    assert_eq!(assignments[2]["object_id"], 2);
    assert_eq!(artifact.manifest["materials"][1]["slot"], 3);
    let mut zip = zip::ZipArchive::new(fs::File::open(&artifact.path).unwrap()).unwrap();
    let mut read = |name: &str| {
        let mut text = String::new();
        zip.by_name(name)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        text
    };
    let model = read("3D/3dmodel.model");
    assert!(model.contains(
        r#"<components><component objectid="1"/><component objectid="3"/></components>"#
    ));
    assert!(model.contains(r#"<build><item objectid="4"/><item objectid="2"/></build>"#));
    let config: serde_json::Value =
        serde_json::from_str(&read("Metadata/project_settings.config")).unwrap();
    assert_eq!(config["fan_min_speed"], serde_json::json!(["80", "65"]));
    assert_eq!(
        config["filament_flow_ratio"],
        serde_json::json!(["0.98", "1.02"])
    );
    assert_eq!(config["layer_height"], "0.16");
    assert_eq!(config["enable_support"], "1");
    let overrides = config["different_settings_to_system"].as_array().unwrap();
    assert_eq!(overrides.len(), 4);
    assert_eq!(overrides[3], "");
    assert_eq!(overrides[1], overrides[2]);
    for (keys, required) in [
        (
            &overrides[0],
            ["layer_height", "outer_wall_speed", "enable_support"],
        ),
        (
            &overrides[1],
            ["nozzle_temperature", "filament_flow_ratio", "fan_max_speed"],
        ),
    ] {
        let keys = keys.as_str().unwrap().split(';').collect::<Vec<_>>();
        assert!(required.iter().all(|name| keys.contains(name)));
        assert!(keys.iter().all(|name| config.get(name).is_some()));
    }
}

#[test]
fn refuse_invalid_fit_references_and_slot_conflicts_before_writing() {
    let temp = tempfile::tempdir().unwrap();
    let base = sample(true);
    for change in 0..5 {
        let mut p = base.clone();
        match change {
            0 => p.parts[0].vertices[0][0] = 300.,
            1 => p.parts[0].triangles[0][0] = 77,
            2 => p.materials[1].slot = Some(1),
            3 => p.materials[1].slot = Some(5),
            _ => p.materials[1].slot = Some(0),
        }
        assert!(write_project(temp.path(), &p).is_err());
    }
    assert_eq!(temp.path().read_dir().unwrap().count(), 0);
}

mod filaments;

#[test]
fn retry_preserves_artifact_and_passes_one_absolute_argument() {
    let temp = tempfile::tempdir().unwrap();
    let a = write_project(temp.path(), &sample(false)).unwrap();
    let exe = temp.path().join("Fake Studio");
    assert!(launch(&exe, &a.path, &a.sha256).is_err());
    #[cfg(unix)]
    {
        use std::os::unix::fs::{symlink, PermissionsExt};
        fs::write(
            &exe,
            "#!/bin/sh\ntest \"$#\" -eq 1 && test -f \"$1\" && test \"$1\" != \"${1#/}\"\n",
        )
        .unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
        launch(&exe, &a.path, &a.sha256).unwrap();
        let link = temp.path().join("Alias.3mf");
        symlink(&a.path, &link).unwrap();
        assert!(launch(&exe, &link, &a.sha256).is_err());
    }
    fs::write(&a.path, b"changed").unwrap();
    let error = launch(&exe, &a.path, &a.sha256).unwrap_err();
    assert!(error.to_string().contains("checksum"));
}

#[test]
#[ignore = "writes artifacts used for a manual or real Studio round trip"]
fn studio_reference_plates() {
    let dst = std::env::var_os("LAYERWORK_REFERENCE_DIR").expect("set LAYERWORK_REFERENCE_DIR");
    for dual in [false, true] {
        let a = write_project(Path::new(&dst), &sample(dual)).unwrap();
        println!(
            "{} {}",
            if dual { "dual" } else { "single" },
            a.path.display()
        );
    }
    for mini in [false, true] {
        let plate = inlay_plate(mini);
        let a = write_project_with(Path::new(&dst), &plate, &grouped_settings()).unwrap();
        println!("inlay {} {}", plate.printer, a.path.display());
        let multi = write_plates_tracked(Path::new(&dst), &multi_plate(mini), |_| Ok(())).unwrap();
        println!("three plates {} {}", plate.printer, multi.path.display());
    }
}
