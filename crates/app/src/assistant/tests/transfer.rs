use super::*;

#[test]
fn exact_copy_preserves_the_import_and_scaled_orientation() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut b = Bench::create(&tmp.path().join("Copy"), false, tmp.path())?;
    let file =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/spice-rack.stl");
    b.accept(b.import_preview(&file, 1., Default::default(), &Default::default())?)?;
    let mut d = b.design.clone();
    let original = &mut d.scene.parts[0];
    original.placement = Placement {
        xyz: [100., 50., 0.],
        rotation_deg: 90.,
        scale: 0.5,
    };
    let original = original.clone();
    d.add_plate()?;
    b.draft(d)?;
    let req = make_request(&b, Intent::Auto)?;
    let copy = json!({"tool":"copy_part","source_plate":1,"id":original.id,"offset_mm":[5,2,0]});
    let Answer::Draft(review) = req.interpret(&b, &reply(&req, json!([copy]), &[&original.id]))?
    else {
        panic!()
    };
    let d = &review.next;
    let part = &d.scene.parts[0];
    assert_ne!(part.id, original.id);
    assert_eq!(
        part.placement,
        Placement {
            xyz: [105., 52., 0.],
            ..original.placement
        }
    );
    assert_eq!(part.shape, original.shape);
    assert_eq!(part.material, original.material);
    assert_eq!(d.sources[&part.id], d.sources[&original.id]);
    assert!(d.source(&part.id).is_some() && d.source(&part.id) == d.source(&original.id));
    assert_eq!(d.plates().next().unwrap().parts, [original]);
    Ok(())
}

#[test]
fn unions_validate_every_operand_plate_alias_and_overlap() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut b = Bench::create(&tmp.path().join("Union"), false, tmp.path())?;
    let mut d = b.design.clone();
    let cube = |id, x| mesh_part(id, [x, 20., 0.], Shape::Box { size: [10.; 3] });
    d.scene.parts.push(cube("reference", 20.));
    d.add_plate()?;
    d.scene.parts = vec![cube("a", 20.), cube("b", 25.), cube("c", 30.)];
    b.draft(d)?;
    let r = make_request(&b, Intent::Auto)?;
    let join = |tool| json!({"tool":"union","id":"a","tool_id":tool});
    let copy = json!({"tool":"copy_part","id":"reference","source_plate":1,"as_id":"$tmp","offset_mm":[4,0,0]});
    let pattern = |offsets: Value| json!({"tool":"union_pattern","id":"a","tool_id":"b","offsets_mm":offsets});
    let propose = |ops, ids: &[&str]| r.interpret(&b, &reply(&r, ops, ids));
    for (ops, ids) in [
        (json!([join("b")]), vec!["a"]),
        (json!([join("c")]), vec!["a", "c"]),
        (json!([join("reference")]), vec!["a", "reference"]),
        (json!([join("a")]), vec!["a"]),
        (json!([copy, copy]), vec!["reference"]),
        (json!([join("$tmp"), copy]), vec!["a", "reference"]),
        (
            json!([copy, join("$tmp"), join("$tmp")]),
            vec!["a", "reference"],
        ),
        (
            json!([copy,{"tool":"add_plate"},{"tool":"remove","id":"$tmp"}]),
            vec!["reference"],
        ),
        (
            json!([{"tool":"remove_parts","ids":["b","reference"]}]),
            vec!["b", "reference"],
        ),
        (json!([pattern(json!(vec![[1, 2, 3]; 17]))]), vec!["a", "b"]),
        (
            json!([pattern(json!([[0, 0, 0], [0, 0, 0]]))]),
            vec!["a", "b"],
        ),
    ] {
        assert!(propose(ops.clone(), &ids).is_err(), "{ops}");
    }
    let Answer::Draft(review) = propose(json!([join("b")]), &["a", "b"])? else {
        panic!()
    };
    let result = &review.next.scene.parts;
    assert_eq!(result.len(), 2);
    assert_eq!(result[0].id, "a");
    assert_eq!(result[0].bounds().unwrap().size(), [15., 10., 10.]);
    assert_eq!(result[1], b.design.scene.parts[2]);
    assert_eq!(b.design.scene.parts.len(), 3);
    Ok(())
}

fn mesh_part(id: &str, xyz: [f64; 3], shape: Shape) -> Part {
    let mut part = Part {
        id: id.into(),
        name: id.into(),
        shape,
        placement: Placement {
            xyz,
            ..Default::default()
        },
        material: Filament::default().id,
    };
    part.shape = Shape::Mesh(part.mesh().unwrap());
    part
}

#[test]
fn a_join_after_two_splits_measures_the_retained_piece_in_bed_coordinates() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut b = Bench::create(&tmp.path().join("Split"), false, tmp.path())?;
    let mut d = b.design.clone();
    d.scene.parts = vec![
        mesh_part(
            "base",
            [20., 20., 0.],
            Shape::Box {
                size: [10., 10., 4.],
            },
        ),
        mesh_part(
            "source",
            [60., 60., 0.],
            Shape::Box {
                size: [6., 6., 12.],
            },
        ),
    ];
    b.draft(d)?;
    let before = b.design.bytes()?;
    let request = make_request(&b, Intent::Auto)?;
    let propose = |z: f64| {
        let ops = json!([
            {"tool":"duplicate","id":"source","as_id":"$bottom","offset_mm":[15,0,0]},
            {"tool":"split","id":"$bottom","axis":"Z","offset_mm":4,"upper_as_id":"$middle"},
            {"tool":"split","id":"$middle","axis":"Z","offset_mm":4,"upper_as_id":"$top"},
            {"tool":"remove_parts","ids":["$bottom","$top"]},
            {"tool":"move","id":"$middle","xyz":[22,22,z],"rotation_deg":0},
            {"tool":"union","id":"base","tool_id":"$middle"}
        ]);
        request.interpret(&b, &reply(&request, ops, &["base", "source"]))
    };
    // The middle section still runs from 4 to 8 mm above the original origin.
    for (z, hint) in [(4., "−Z (gap 4.000 mm)"), (0., "−Z (bounds touch)")] {
        let Err(error) = propose(z) else {
            panic!("a join without shared volume reached review");
        };
        let message = error.to_string();
        assert!(
            message.contains("Step 6") && message.contains(hint),
            "{message}"
        );
        assert_eq!(
            error.root_cause().to_string(),
            layerwork_domain::JOIN_REQUIRES_OVERLAP
        );
        assert_eq!(b.design.bytes()?, before);
    }
    let Answer::Draft(review) = propose(-0.25)? else {
        panic!("real overlap should produce a preview");
    };
    let parts = &review.next.scene.parts;
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[1], b.design.scene.parts[1]);
    assert_eq!(parts[0].bounds().unwrap().max, [30., 30., 7.75]);
    assert!(parts[0]
        .placed_mesh()
        .unwrap()
        .surface_issues()
        .unwrap()
        .is_empty());
    assert_eq!(b.design.bytes()?, before);
    Ok(())
}

#[test]
fn join_hints_follow_bed_axes_and_never_assume_material_inside_a_bounds_box() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut b = Bench::create(&tmp.path().join("L"), false, tmp.path())?;
    let mut d = b.design.clone();
    let mut base = mesh_part(
        "bracket",
        [40., 20., 0.],
        Shape::Extrude {
            outline: vec![
                [0., 0.],
                [10., 0.],
                [10., 2.],
                [2., 2.],
                [2., 10.],
                [0., 10.],
            ],
            height_mm: 3.,
        },
    );
    base.placement.rotation_deg = 90.;
    base.placement.scale = 2.;
    d.scene.parts = vec![
        base,
        mesh_part("tool", [50., 8., 1.], Shape::Box { size: [3.; 3] }),
    ];
    b.draft(d)?;
    let before = b.design.bytes()?;
    let request = make_request(&b, Intent::Auto)?;
    let join = json!({"tool":"union","id":"bracket","tool_id":"tool"});
    let rejected = |bench: &Bench, ops| {
        let answer = reply(&request, ops, &["bracket", "tool"]);
        request.interpret(bench, &answer).err().unwrap().to_string()
    };
    let gap = rejected(&b, json!([join]));
    assert!(
        gap.contains("−X (gap 10.000 mm)") && gap.contains("+Y (gap 9.000 mm)"),
        "{gap}"
    );
    let empty = rejected(
        &b,
        json!([
            {"tool":"move","id":"tool","xyz":[25,26,1],"rotation_deg":0},join
        ]),
    );
    assert!(
        empty.contains("bounds overlap") && !empty.contains("toward"),
        "{empty}"
    );
    b.solid_budget = layerwork_domain::SolidBudget::from_bytes(0);
    let limit = rejected(&b, json!([join]));
    assert!(
        limit.starts_with("Solid input exceeds the triangle limit."),
        "{limit}"
    );
    assert_eq!(b.design.bytes()?, before);
    Ok(())
}

#[test]
fn replace_nine_connectors_in_one_review_and_reopen_the_export() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("Mount");
    let mut b = Bench::create(&path, false, tmp.path())?;
    let mut d = b.design.clone();
    d.add_plate()?;
    d.scene.parts.push(mesh_part(
        "holder",
        [20., 20., 6.5],
        Shape::Box {
            size: [84., 84., 4.],
        },
    ));
    let offsets: Vec<_> = (0..9).map(|i| [28 * (i % 3), 28 * (i / 3), 0]).collect();
    let old: Vec<_> = (0..9).map(|i| format!("old{i}")).collect();
    for (id, &[x, y, _]) in old.iter().zip(&offsets) {
        d.scene.parts.push(mesh_part(
            id,
            [22. + x as f64, 22. + y as f64, 0.],
            Shape::Box {
                size: [21., 21., 6.5],
            },
        ));
    }
    d.add_plate()?;
    // An asymmetric notch distinguishes the actual mesh from its bounding box.
    let clamp = mesh_part(
        "clamp",
        [30., 30., 0.],
        Shape::Extrude {
            outline: vec![
                [0., 0.],
                [25.6, 0.],
                [25.6, 25.6],
                [8., 25.6],
                [8., 17.],
                [0., 17.],
            ],
            height_mm: 14.,
        },
    );
    d.scene.parts.push(clamp.clone());
    b.draft(d)?;
    let before = b.design.bytes()?;
    let req = make_request(&b, Intent::Auto)?;
    let mut ids = vec!["holder", "clamp"];
    ids.extend(old.iter().map(String::as_str));
    let mut ops = json!([
        {"tool":"select_plate","plate":2},
        {"tool":"remove_parts","ids":old},
        {"tool":"copy_part","source_plate":3,"id":"clamp","offset_mm":[-8,-8,0],"as_id":"$base"},
        {"tool":"split","id":"$base","axis":"Z","offset_mm":6.8,"upper_as_id":"$top"},
        {"tool":"remove","id":"$top"},
        {"tool":"union_pattern","id":"holder","tool_id":"$base","offsets_mm":offsets}
    ]);
    let Answer::Draft(review) = req.interpret(&b, &reply(&req, ops.clone(), &ids))? else {
        panic!()
    };
    assert_eq!(review.next.plate(), 2);
    assert_eq!(review.next.scene.parts.len(), 1);
    assert_eq!(review.next.scene.parts[0].id, "holder");
    assert_eq!(review.next.plates().nth(2).unwrap().parts, [clamp]);
    assert!(review.warnings.join(" ").contains("9 placements"));
    ops[5]["offsets_mm"][8] = json!([200, 200, 0]);
    let Err(error) = req.interpret(&b, &reply(&req, ops, &ids)) else {
        panic!()
    };
    assert!(error.to_string().contains("position 9"), "{error}");
    assert_eq!(b.design.bytes()?, before);
    b.accept(*review)?;
    let after = b.design.bytes()?;
    b.undo()?;
    assert_eq!(b.design.bytes()?, before);
    b.redo()?;
    let revision = b.commit("Repeat the base")?;
    drop(b);
    let b = Bench::open(&path, tmp.path())?;
    assert_eq!(b.design.bytes()?, after);
    let material = b.design.scene.parts[0].material.clone();
    let file = b.export(
        &revision,
        2,
        None,
        &[(material, None)].into(),
        &tmp.path().join("out"),
    )?;
    let imported = layerwork_import::read(&file.path, 1.)?;
    assert_eq!(imported.parts.len(), 1);
    let vertices = &imported.parts[0].mesh.vertices;
    for [x, y, _] in offsets {
        assert!(vertices.iter().any(|v| (v[0] - 30. - x as f64).abs() < 1e-5
            && (v[1] - 39. - y as f64).abs() < 1e-5
            && v[2].abs() < 1e-5));
    }
    Ok(())
}

#[test]
fn duplicate_and_join_coincident_origins_without_a_rounding_sliver() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut b = Bench::create(&tmp.path().join("Corners"), false, tmp.path())?;
    let mut d = b.design.clone();
    d.scene.parts = vec![
        mesh_part(
            "body",
            [55., 20., 0.],
            Shape::Box {
                size: [20., 4., 12.],
            },
        ),
        mesh_part(
            "mount",
            [139.54, 12., 0.],
            Shape::Box {
                size: [20., 8.01, 12.],
            },
        ),
    ];
    b.draft(d)?;
    let r = make_request(&b, Intent::Auto)?;
    let before = b.design.bytes()?;
    let ops = json!([
        {"tool":"duplicate","id":"mount","as_id":"$mount","offset_mm":[-84.54,0,0]},
        {"tool":"union","id":"body","tool_id":"$mount"}
    ]);
    let answer = r.interpret(&b, &reply(&r, ops.clone(), &["mount", "body"]))?;
    let Answer::Draft(review) = answer else {
        panic!()
    };
    let joined = &review.next.scene.parts[0];
    let Shape::Boolean { tool_placement, .. } = &joined.shape else {
        panic!()
    };
    assert_eq!(tool_placement.xyz, [0., -8., 0.]);
    assert_eq!(joined.bounds().unwrap().size(), [20., 12., 12.]);
    assert_eq!(review.next.scene.parts[1], b.design.scene.parts[1]);
    let mut shifted = ops;
    shifted[0]["offset_mm"][0] = json!(-84.539);
    let Answer::Draft(offset) = r.interpret(&b, &reply(&r, shifted, &["mount", "body"]))? else {
        panic!()
    };
    let Shape::Boolean { tool_placement, .. } = &offset.next.scene.parts[0].shape else {
        panic!()
    };
    assert!((tool_placement.xyz[0] - 0.001).abs() < 1e-12);
    assert_eq!(b.design.bytes()?, before);
    Ok(())
}

#[test]
fn detailed_copies_join_a_scaled_rotated_base_without_losing_their_surfaces() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("Detailed mount");
    let mut b = Bench::create(&path, false, tmp.path())?;
    let mut d = b.design.clone();
    let mut mount = mesh_part(
        "mount",
        [95., 20., 0.],
        Shape::Box {
            size: [32., 60., 3.],
        },
    );
    mount.placement.scale = 1.25;
    mount.placement.rotation_deg = 90.;
    // Three curved studs on one tool produce 11,520 triangles. After one
    // placement, multiplying both complete meshes exceeds 64 million.
    let mut tool = mesh_part("studs", [30., 30., 3.5], Shape::Sphere { diameter_mm: 6. });
    let Shape::Mesh(mesh) = &mut tool.shape else {
        unreachable!()
    };
    let stud = mesh.clone();
    for y in [10., 20.] {
        let start = mesh.vertices.len() as u32;
        mesh.vertices
            .extend(stud.vertices.iter().map(|&[x, v, z]| [x, v + y, z]));
        mesh.triangles
            .extend(stud.triangles.iter().map(|t| t.map(|i| i + start)));
    }
    let tool_faces = mesh.triangles.len();
    d.scene.parts = vec![mount, tool];
    b.draft(d)?;
    let before = b.design.bytes()?;
    let req = make_request(&b, Intent::Auto)?;
    // The first placement fits the small allowance. Count the complete
    // inputs again at position 2, even when the pair filter can skip faces.
    b.solid_budget = layerwork_domain::SolidBudget::from_bytes(64 * 1024 * 1024);
    let ops = json!([{"tool":"union_pattern","id":"mount","tool_id":"studs","offsets_mm":[[0,0,0],[28,0,0]]}]);
    let Err(reason) = req.interpret(&b, &reply(&req, ops, &["mount", "studs"])) else {
        panic!("the assistant ignored the geometry memory preference");
    };
    assert!(
        reason
            .to_string()
            .contains("Pattern position 2 · Solid input exceeds the triangle limit."),
        "{reason}"
    );
    assert!(reason.to_string().contains("Settings → Advanced"));
    assert_eq!(b.design.bytes()?, before);
    b.solid_budget = Default::default();
    let pattern = |second| {
        let ops = json!([{"tool":"union_pattern","id":"mount","tool_id":"studs","offsets_mm":[[0,0,0],second]}]);
        req.interpret(&b, &reply(&req, ops, &["mount", "studs"]))
    };
    let Answer::Draft(review) = pattern([28, 0, 0])? else {
        panic!()
    };
    assert_eq!(review.next.scene.parts.len(), 1);
    let part = &review.next.scene.parts[0];
    assert_eq!(part.id, "mount");
    assert_eq!(part.placement, b.design.scene.parts[0].placement);
    let joined = part.placed_mesh().unwrap();
    assert!(joined.surface_issues().unwrap().is_empty());
    assert!(joined.triangles.len() > tool_faces * 18 / 10);
    // A detached copy still fails. An almost coincident dense copy must
    // keep the pair guard, even when it is separated along Z.
    for (offset, reason) in [([120, 0, 0], "overlap"), ([0, 0, 20], "detail budget")] {
        let Err(error) = pattern(offset) else {
            panic!()
        };
        assert!(error.to_string().contains("Pattern position 2"), "{error}");
        assert!(error.to_string().contains(reason), "{error}");
    }
    assert_eq!(b.design.bytes()?, before);
    b.accept(*review)?;
    let revision = b.commit("Add two rows of studs")?;
    b.reload()?;
    let material = b.design.scene.parts[0].material.clone();
    let file = b.export(
        &revision,
        1,
        None,
        &[(material, None)].into(),
        &tmp.path().join("out"),
    )?;
    let imported = layerwork_import::read(&file.path, 1.)?;
    assert_eq!(imported.parts.len(), 1);
    let result = &imported.parts[0].mesh;
    assert_eq!(result.triangles.len(), joined.triangles.len());
    for x in [30., 58.] {
        for y in [30., 40., 50.] {
            assert!(result.vertices.iter().any(|p| (p[0] - x).abs() < 1e-5
                && (p[1] - y).abs() < 1e-5
                && (p[2] - 9.5).abs() < 1e-5));
        }
    }
    Ok(())
}
