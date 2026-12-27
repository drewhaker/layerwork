use super::*;
use serde_json::{json, Value};

fn ask(d: &mut Desktop) {
    d.replace("Ask about this plate…", "Change Teal to 215 °C");
    d.click(crate::skin::glyph("send"));
    let until = Instant::now() + Duration::from_secs(15);
    while !d.targets.contains_key("Reject") {
        assert!(
            Instant::now() < until,
            "Missing filament consent card {:?}",
            d.targets.keys()
        );
        d.draw(vec![]);
    }
}

#[test]
fn direct_edit_never_grants_shared_library_consent() -> Result<()> {
    isolated(
        "filament_chat::direct_edit_never_grants_shared_library_consent",
        |_| {
            let mut d = Desktop::new();
            d.replace("Drawer organizer", "Filament approval");
            d.click("Create project");
            d.alt(Key::Num2);
            d.add_spool("Teal", "#188080");
            let before = d.view().stock.palette().next().unwrap().0.clone();
            let head = d.view().head.clone();
            d.alt(Key::Num3);
            let config = crate::platform::config_dir()?;
            std::fs::create_dir_all(&config)?;
            std::fs::write(
                config.join("assistant-permissions.json"),
                br#"{"tasks":{"Model edits":{"access":"Execute","route":null}}}"#,
            )?;
            d.draw(vec![]);
            d.click("Direct edit");
            assert!(d.app.direct_edit);
            d.app.assistant.fixture(|body, _| {
                let data: Value = serde_json::from_str(body)?;
                let color = &data["available_colors"][0];
                let change = json!({
                    "scope": "color", "field": "Nozzle", "value": 215,
                    "profile_id": color["profile_id"]
                });
                Ok(json!({
                    "request_id": data["request_id"],
                    "source_sha256": data["source_sha256"],
                    "rationale": "Review the Teal override",
                    "assumptions": [], "affected_ids": [],
                    "operations": [{"tool": "filament", "change": change}]
                })
                .to_string())
            });
            ask(&mut d);
            assert_eq!(d.view().stock.palette().next().unwrap().0.id, before.id);
            d.click("Reject");
            assert_eq!(d.view().stock.palette().next().unwrap().0.id, before.id);
            ask(&mut d);
            d.click("Edit");
            let field = d
                .targets
                .keys()
                .find(|k| k.parse::<f64>().ok() == Some(215.0))
                .expect("Temperature control")
                .clone();
            d.replace(&field, "216");
            d.draw(key(Key::Enter, Modifiers::NONE).to_vec());
            d.click("Done");
            d.click("Apply");
            let revised = d.view().stock.palette().next().unwrap().0;
            assert_ne!(revised.id, before.id);
            assert_eq!(revised.nozzle_c, 216);
            assert_eq!(d.view().head, head);
            Ok(())
        },
    )
}
