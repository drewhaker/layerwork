use layerwork_studio::{launch, write_project, Material, Part, Plate};
use std::path::Path;
use std::{fs, os::unix::fs::PermissionsExt};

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
fn refuse_invalid_fit_references_and_slot_conflicts_before_writing() {
    let temp = tempfile::tempdir().unwrap();
    let base = sample(true);
    for change in 0..4 {
        let mut p = base.clone();
        match change {
            0 => p.parts[0].vertices[0][0] = 300.,
            1 => p.parts[0].triangles[0][0] = 77,
            2 => p.materials[1].slot = Some(1),
            _ => p.materials[1].slot = None,
        }
        assert!(write_project(temp.path(), &p).is_err());
    }
    assert_eq!(temp.path().read_dir().unwrap().count(), 0);
}

#[test]
fn retry_preserves_artifact_and_passes_one_absolute_argument() {
    let temp = tempfile::tempdir().unwrap();
    let a = write_project(temp.path(), &sample(false)).unwrap();
    let exe = temp.path().join("Fake Studio");
    assert!(launch(&exe, &a.path, &a.sha256).is_err());
    fs::write(
        &exe,
        "#!/bin/sh\ntest \"$#\" -eq 1 && test -f \"$1\" && test \"$1\" != \"${1#/}\"\n",
    )
    .unwrap();
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
    launch(&exe, &a.path, &a.sha256).unwrap();
    fs::write(&a.path, b"changed").unwrap();
    assert!(launch(&exe, &a.path, &a.sha256).is_err());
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
}
