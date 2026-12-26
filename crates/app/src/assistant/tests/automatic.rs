use super::*;

#[test]
fn one_composer_routes_questions_designs_history_tests_labels_and_exports() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let b = Bench::create(&temp.path().join("fixture"), true, temp.path())?;
    let input = Input {
        prompt: "Use this photo".into(),
        ..Default::default()
    };
    let request = Request::capture(&b, &input, 0, &["Photo 1".into()])?;
    assert_eq!(request.intent, Intent::Auto);
    assert!(matches!(
        request.interpret(&b, &reply(&request, json!([]), &[]))?,
        Answer::Explanation(_)
    ));
    let design = reply(&request, json!([pin(8.8)]), &["pin-3"]);
    assert!(matches!(request.interpret(&b, &design)?, Answer::Draft(_)));
    for (op, kind) in [
        (json!({"tool":"tag","name":"baseline"}), Intent::History),
        (json!({"tool":"prepare_export"}), Intent::Export),
        (
            json!({"tool":"record_test","outcome":"success","notes":"Fits","id":"pin-3"}),
            Intent::Test,
        ),
        (
            json!({"tool":"label","fields":{"color":"Ocean blue"}}),
            Intent::Label,
        ),
    ] {
        let ids: &[&str] = if kind == Intent::Test {
            &["pin-3"]
        } else {
            &[]
        };
        let Answer::Approval(action) = request.interpret(&b, &reply(&request, json!([op]), ids))?
        else {
            panic!()
        };
        assert_eq!(action.intent(), kind);
    }
    let no_image = Request::capture(&b, &input, 0, &[])?;
    let label = reply(
        &no_image,
        json!([{"tool":"label","fields":{"color":"Blue"}}]),
        &[],
    );
    assert!(no_image.interpret(&b, &label).is_err());
    assert!(b.project.draft()?.is_none());
    assert!(b.project.tests("HEAD")?.is_empty());
    Ok(())
}

#[test]
fn operations_can_use_other_plates_without_borrowing_the_wrong_part_ids() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut b = Bench::create(&temp.path().join("fixture"), true, temp.path())?;
    let mut design = b.design.clone();
    design.add_plate()?;
    b.draft(design)?;
    let request = make_request(&b, Intent::Auto)?;
    let apply = |ops| request.interpret(&b, &reply(&request, ops, &["pin-3"]));
    assert!(apply(json!([pin(9.)])).is_err());
    assert!(apply(json!([{"tool":"select_plate","plate":3},pin(9.)])).is_err());
    assert!(apply(json!([{"tool":"select_plate","plate":1},pin(9.),{"tool":"select_plate","plate":2},pin(9.1)])).is_err());
    let Answer::Draft(review) = apply(json!([
        {"tool":"select_plate","plate":1},pin(9.),{"tool":"add_plate"},
        {"tool":"add_box","name":"Base","size_mm":[40,20,6],"xyz":[30,30,0]}
    ]))?
    else {
        panic!()
    };
    assert_eq!(b.design.count(), 2);
    assert_eq!(b.design.plate(), 2);
    b.accept(*review)?;
    assert_eq!(b.design.nonempty_plates(), [1, 3]);
    assert_eq!(b.design.plate(), 3);
    let original = &b.design.plates().next().unwrap().parts[0];
    assert!(matches!(original.shape,Shape::Pin(p) if p.shank_mm == 9.));
    b.undo()?;
    assert_eq!(b.design.count(), 2);
    assert_eq!(b.design.plate(), 2);
    Ok(())
}
