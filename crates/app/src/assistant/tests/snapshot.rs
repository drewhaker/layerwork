//! Stress the actual provider boundary using local Git projects and JSON.
use super::*;
use crate::materials::{example_filaments, Observation, EXAMPLE_PROCESS, SURFACE};
use layerwork_storage::MaterialTest;
use std::collections::BTreeMap;

fn capture(b: &Bench, selected: usize, input: Input) -> Result<(Request, Value)> {
    let request = Request::capture(b, &input, selected, &[])?;
    assert!(request.text.len() + INSTRUCTIONS.len() <= 128 * 1024);
    let data = serde_json::from_str(&request.text)?;
    Ok((request, data))
}

fn design() -> Input {
    Input {
        prompt: "Make the selected part narrower".into(),
        ..Default::default()
    }
}

fn boxes(b: &mut Bench, count: usize) -> Result<()> {
    let mut d = b.design.clone();
    d.scene.parts = (0..count)
        .map(|i| Part {
            id: format!("block-{i}"),
            name: format!("Position {i} of the full plate test assembly, top and bottom faces"),
            shape: Shape::Box { size: [3.; 3] },
            placement: Placement {
                xyz: [10. * (i % 24) as f64 + 6., 10. * (i / 24) as f64 + 6., 0.],
                ..Default::default()
            },
            material: Filament::default().id,
        })
        .collect();
    b.draft(d)
}

#[test]
fn a_large_plate_keeps_the_selected_part_and_never_authorizes_omitted_targets() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut b = Bench::create(&tmp.path().join("Boxes"), false, tmp.path())?;
    boxes(&mut b, 80)?;
    let (req, data) = capture(&b, 79, design())?;
    assert_eq!(req.targets.len(), 80);
    assert!(req.full_plate);
    assert_eq!(data["project"]["selected_id"], "block-79");
    assert_eq!(data["available_colors"], json!([]));
    assert_eq!(data["materials"]["process_pinned"], false);
    assert_eq!(
        data["materials"]["process"]["settings"]["layer_height_mm"],
        0.2
    );
    assert_eq!(data["context_limited"], false);

    boxes(&mut b, 512)?;
    let (r, data) = capture(&b, 511, design())?;
    let plate = &data["project"];
    assert_eq!(data["context_limited"], true);
    assert_eq!(plate["part_count"], 512);
    assert_eq!(plate["full_plate"], false);
    assert!(!r.full_plate);
    assert!(r.targets.contains("block-511"));
    assert_eq!(plate["parts"].as_array().unwrap().len(), r.targets.len());
    let omitted = b
        .design
        .scene
        .parts
        .iter()
        .find(|p| !r.targets.contains(&p.id))
        .unwrap();
    let change = |id: &str| {
        let ops = json!([{"tool":"resize_box","id":id,"size_mm":[2,3,3]}]);
        r.interpret(&b, &reply(&r, ops, &[id]))
    };
    assert!(change(&omitted.id).is_err());
    assert!(matches!(change("block-511")?, Answer::Draft(_)));
    let arrange = json!([{"tool":"arrange","spacing_mm":3}]);
    assert!(r.interpret(&b, &reply(&r, arrange, &[])).is_err());
    Ok(())
}

#[test]
fn long_conversations_keep_the_latest_complete_pairs_with_an_omission_count() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let b = Bench::create(&tmp.path().join("Chat"), true, tmp.path())?;
    let exchanges: Vec<_> = (0..40)
        .map(|n| {
            (
                format!("Question {n}"),
                format!("Answer {n} {}", "形".repeat(3000)),
            )
        })
        .collect();
    let (_, data) = capture(
        &b,
        0,
        Input {
            conversation: exchanges.clone(),
            ..design()
        },
    )?;
    let sent = data["conversation"].as_array().unwrap();
    let omitted = data["conversation_omitted"].as_u64().unwrap() as usize;
    assert!(omitted > 0 && !sent.is_empty());
    assert_eq!(data["context_limited"], true);
    assert_eq!(sent.len() + omitted, exchanges.len());
    for (turn, (user, assistant)) in sent.iter().zip(&exchanges[omitted..]) {
        assert_eq!(turn["user"], *user);
        assert_eq!(turn["assistant"], *assistant);
    }
    Ok(())
}

#[test]
fn oversized_stock_keeps_only_transmitted_ids_eligible_for_edits() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let b = Bench::create(&tmp.path().join("Colors"), true, tmp.path())?;
    let mut saved = Vec::new();
    for n in 0..400 {
        let f = Filament {
            name: format!("PLA {n} {}", "蓝".repeat(72)),
            ..Default::default()
        };
        saved.push(b.save_profile(f)?);
    }
    let (r, data) = capture(&b, 0, design())?;
    let rows = data["available_colors"].as_array().unwrap();
    assert!(rows.len() < saved.len() && !rows.is_empty());
    assert_eq!(data["context_limited"], true);
    assert_eq!(data["available_color_count"], 400);
    assert_eq!(rows.len(), r.shared_colors().len());
    for (row, c) in rows.iter().zip(r.shared_colors()) {
        assert_eq!(row["profile_id"], c.profile_id);
    }
    let id = saved
        .iter()
        .find(|id| !rows.iter().any(|c| c["profile_id"] == **id))
        .unwrap();
    let recolor = json!([{"tool":"recolor","id":"pin-3","profile_id":id}]);
    assert!(r.interpret(&b, &reply(&r, recolor, &["pin-3"])).is_err());
    Ok(())
}

#[test]
fn live_tests_and_trays_share_measurements_without_attachments_or_local_identifiers() -> Result<()>
{
    let tmp = tempfile::tempdir()?;
    let mut b = Bench::create(&tmp.path().join("Model"), true, tmp.path())?;
    let [first, other] = example_filaments();
    let profile = b.save_profile(first)?;
    let unrelated = b.save_profile(other)?;
    b.assign(0, &profile)?;
    b.commit("Check /home/drew/private-fixture.stl")?;
    b.project.record_test(
        "HEAD",
        "pin-3",
        "success",
        "Authorization: Bearer hidden",
        None,
    )?;
    for (id, note) in [
        (&profile, "Strong edges"),
        (&unrelated, "Different spool test"),
    ] {
        let details = Observation {
            author: "Private author".into(),
            candidates_c: vec![195, 205, 215],
            confirmed_c: Some(205),
            ..Default::default()
        };
        b.lib.record_material_test(
            &MaterialTest {
                profile_id: Some(id.clone()),
                link_id: None,
                process_id: EXAMPLE_PROCESS.into(),
                printer: "A1".into(),
                nozzle_mm: 0.4,
                surface: SURFACE.into(),
                outcome: "success".into(),
                notes: note.into(),
                details: serde_json::to_vec(&details)?,
            },
            None,
        )?;
    }
    let plan = BTreeMap::from([(profile.clone(), Some(3))]);
    b.export("HEAD", 1, None, &plan, tmp.path())?;
    let (r, data) = capture(&b, 0, design())?;
    for private in [
        "private-fixture",
        "/home/",
        "Bearer",
        "Private author",
        "Different spool test",
        "photo_sha256",
    ] {
        assert!(!r.text.contains(private), "Unexpected {private}");
    }
    assert_eq!(data["tests"][0]["outcome"], "success");
    assert!(data["tests"][0]["notes"].is_null());
    let materials = &data["materials"];
    assert_eq!(materials["tests"][0]["notes"], "Strong edges");
    assert_eq!(materials["tests"][0]["measurements"]["confirmed_c"], 205);
    assert_eq!(materials["confirmed_trays"]["slots"][0]["slot"], 3);
    assert_eq!(
        materials["confirmed_trays"]["slots"][0]["profile_revision_id"],
        profile
    );
    Ok(())
}

#[test]
fn automatic_context_suppresses_local_paths_without_rejecting_multiline_prompts() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut b = Bench::create(&tmp.path().join("Pin"), true, tmp.path())?;
    let mut d = b.design.clone();
    d.scene.parts[0].name = "/scratch/Private/order.step".into();
    b.draft(d)?;
    let prompt = "Dimensions:\n4 mm at 30 mm/s".to_owned();
    let (r, data) = capture(
        &b,
        0,
        Input {
            prompt: prompt.clone(),
            ..design()
        },
    )?;
    assert_eq!(data["request"], prompt);
    assert!(data["project"]["parts"][0]["name"].is_null());
    assert_eq!(data["context_limited"], true);
    assert!(!r.text.contains("Private"));
    for path in [
        r"C:\secret\order.step",
        "/scratch/Private/order.step",
        "~/secret",
        "password: sensitive",
    ] {
        assert!(Request::capture(
            &b,
            &Input {
                prompt: path.into(),
                ..design()
            },
            0,
            &[]
        )
        .is_err());
    }
    Ok(())
}
