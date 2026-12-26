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
