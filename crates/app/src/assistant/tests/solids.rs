use super::*;

#[test]
fn recipe_examples_build_and_revisioned_features_can_be_changed_and_removed() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut b = Bench::create(&temp.path().join("mount"), false, temp.path())?;
    let request = make_request(&b, Intent::Auto)?;
    let example = INSTRUCTIONS
        .lines()
        .find(|s| s.starts_with(r#"{"tool":"add_solid","#))
        .unwrap();
    let solid: Value = serde_json::from_str(example)?;
    let response = reply(&request, json!([solid]), &[]);
    let Answer::Draft(review) = request.interpret(&b, &response)? else {
        panic!()
    };
    assert!(b.design.scene.parts.is_empty());
    assert!(review.next.fit().errors.is_empty());
    b.accept(*review)?;
    let part = &b.design.scene.parts[0];
    let id = part.id.clone();
    let written = part.mesh().map_err(anyhow::Error::msg)?;
    assert!(written.triangles.len() > 256);
    let material = b.save_profile(Filament {
        name: "Mount PLA".into(),
        ..Default::default()
    })?;
    b.assign(0, &material)?;
    let checkpoint = b.commit("Initial counterbored mount")?;
    b.export(
        &checkpoint,
        1,
        None,
        &std::collections::BTreeMap::from([(material, None)]),
        &temp.path().join("out"),
    )?;
    for tool in ["modify_solid", "remove"] {
        let r = make_request(&b, Intent::Auto)?;
        let mut op = if tool == "remove" {
            json!({"tool":tool})
        } else {
            let example = INSTRUCTIONS
                .lines()
                .find(|s| s.starts_with(r#"{"tool":"modify_solid","#))
                .unwrap();
            serde_json::from_str(example)?
        };
        op["id"] = json!(id);
        assert!(r.interpret(&b, &reply(&r, json!([op]), &[])).is_err());
        let Answer::Draft(review) = r.interpret(&b, &reply(&r, json!([op]), &[&id]))? else {
            panic!()
        };
        b.accept(*review)?;
        if tool == "modify_solid" {
            assert_ne!(
                b.design.scene.parts[0].mesh().map_err(anyhow::Error::msg)?,
                written
            );
        }
    }
    assert!(b.design.scene.parts.is_empty());
    b.undo()?;
    b.undo()?;
    assert_eq!(
        b.design.scene.parts[0].mesh().map_err(anyhow::Error::msg)?,
        written
    );
    Ok(())
}

#[test]
fn malformed_features_and_injected_geometry_never_reach_a_draft() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let b = Bench::create(&temp.path().join("mount"), false, temp.path())?;
    let request = make_request(&b, Intent::Auto)?;
    let slot = json!({"operation":"cut","shape":{"kind":"box","size_mm":[4,4,8]},"xyz":[2,2,-1]});
    let base = json!({"kind":"box","size_mm":[10,10,6]});
    for (shape, features) in [
        (json!({"kind":"mesh","filename":"example.stl"}), json!([])),
        (json!({"kind":"sphere","diameter_mm":-1}), json!([])),
        (
            json!({"kind":"extrusion","height_mm":6,"outline_mm":[[0,0],[10,10],[10,0],[0,10]]}),
            json!([]),
        ),
        (base.clone(), json!(vec![slot.clone(); 9])),
        (
            base.clone(),
            json!([{"operation":"join","shape":base,"xyz":[20,0,0]}]),
        ),
        (
            base.clone(),
            json!([{"operation":"join","shape":base,"xyz":[10,0,0]}]),
        ),
        (
            base.clone(),
            json!([{"operation":"join","shape":base,"xyz":[25,0,0]},slot]),
        ),
        (
            base.clone(),
            json!([{"operation":"delete","shape":base,"xyz":[1,2,3]}]),
        ),
        (
            base.clone(),
            json!([{"operation":"cut","shape":base,"xyz":[70,70,70]}]),
        ),
        (
            base.clone(),
            json!([{"operation":"join","shape":base,"xyz":[0,0,0],"path":"file"}]),
        ),
    ] {
        let ops = json!([{"tool":"branch","name":"draft"},{"tool":"add_solid","name":"Test","xyz":[12,12,0],"base":shape,"features":features}]);
        assert!(request.interpret(&b, &reply(&request, ops, &[])).is_err());
    }
    assert_eq!(b.project.branches()?, ["main"]);
    assert!(b.project.draft()?.is_none());
    Ok(())
}

#[test]
fn percentage_is_absolute_and_new_cuts_keep_their_physical_dimensions() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut b = Bench::create(&temp.path().join("Scaled"), false, temp.path())?;
    let mut next = b.design.clone();
    next.apply_edit(Edit::Add(Part {
        id: "plate".into(),
        name: "Mount".into(),
        shape: Shape::Box {
            size: [40., 20., 4.],
        },
        placement: Placement {
            xyz: [40., 40., 0.],
            ..Default::default()
        },
        material: Filament::default().id,
    }))?;
    next.scale_part("plate", 0.75)?;
    b.draft(next)?;
    let r = make_request(&b, Intent::Auto)?;
    let scale = |percent| json!({"tool":"scale","id":"plate","percent":percent});
    assert!(r
        .interpret(&b, &reply(&r, json!([scale(0)]), &["plate"]))
        .is_err());
    let cut = json!({"tool":"modify_solid","id":"plate","features":[
        {"operation":"cut","xyz":[35,15,-1],"shape":{"kind":"box","size_mm":[10,10,10]}}
    ]});
    let Answer::Draft(review) =
        r.interpret(&b, &reply(&r, json!([scale(200), cut]), &["plate"]))?
    else {
        panic!()
    };
    b.accept(*review)?;
    let data: Value = serde_json::from_str(&make_request(&b, Intent::Auto)?.text)?;
    let p = &data["project"]["parts"][0];
    assert_eq!(p["scale_percent"], 200.);
    assert_eq!(p["size"], json!([80., 40., 8.]));
    assert_eq!(
        p["feature"]["tool_placement"]["xyz"],
        json!([35., 15., -1.])
    );
    assert_eq!(
        p["surface_samples"][0]["crossings_mm"],
        json!([20., 55., 65., 100.])
    );
    b.undo()?;
    assert_eq!(b.design.scene.parts[0].placement.scale, 0.75);
    Ok(())
}
