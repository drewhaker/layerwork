use super::*;

#[test]
fn provider_selection_is_local_and_survives_restart() -> Result<()> {
    isolated(
        "providers::provider_selection_is_local_and_survives_restart",
        |_| {
            let mut d = Desktop::new();
            d.app.manage_account = true;
            d.draw(vec![]);
            d.click("Gemini");
            d.click("flash");
            d.click("Done");
            let mut next = Desktop::new();
            assert_eq!(next.app.assistant.provider().name(), "Gemini");
            next.app.manage_account = true;
            next.draw(vec![]);
            assert!(next.targets.contains_key("flash"));
            assert!(!next.targets.contains_key("Continue with ChatGPT"));
            next.click("Claude");
            next.click("opus");
            next.click("Done");
            let saved = std::fs::read_to_string(
                preferences::config_dir()?.join("assistant-provider.json"),
            )?;
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&saved)?,
                serde_json::json!({"provider":"Claude","model":"opus"})
            );
            Ok(())
        },
    )
}

#[cfg(unix)]
#[test]
fn cli_proposal_needs_review_and_is_invalidated_on_provider_switch() -> Result<()> {
    use std::{fs, os::unix::fs::PermissionsExt};
    isolated(
        "providers::cli_proposal_needs_review_and_is_invalidated_on_provider_switch",
        |root| {
            let bin = root.join(".local/bin");
            fs::create_dir_all(&bin)?;
            let cli = bin.join("claude");
            fs::write(
                &cli,
                r#"#!/usr/bin/env python3
import sys,json
request = json.loads(json.load(sys.stdin)["message"]["content"][0]["text"])
assert request["request"] == "Make a block"
assert not request.get("conversation")
op={"tool":"add_box","name":"Suggested box","xyz":[10,10,0],"size_mm":[10,20,5]}
reply={"request_id":request["request_id"], "source_sha256":request["source_sha256"], "rationale":"Block preview","operations":[op],"affected_ids":[],"assumptions":[]}
print(json.dumps({"type":"result","subtype":"success","is_error":False,"result":json.dumps(reply)}))
"#,
            )?;
            fs::set_permissions(&cli, fs::Permissions::from_mode(0o700))?;
            let mut d = Desktop::new();
            d.replace("Drawer organizer", "Provider test");
            d.click("Create project");
            d.alt(Key::Num3);
            d.app.manage_account = true;
            d.draw(vec![]);
            d.click("Claude");
            d.click("Done");
            assert!(d.targets.contains_key("Claude · sonnet"));
            assert!(!d.targets.contains_key("ChatGPT weekly"));
            d.replace("Ask about this plate…", "Make a block");
            d.click(crate::skin::glyph("send"));
            let deadline = Instant::now() + Duration::from_secs(10);
            while d.app.assistant.sending() {
                assert!(Instant::now() < deadline);
                d.draw(vec![]);
            }
            d.draw(vec![]);
            assert_eq!(
                d.app
                    .preview
                    .as_ref()
                    .context("No CLI preview")?
                    .design()
                    .scene
                    .parts[0]
                    .name,
                "Suggested box"
            );
            assert!(d.view().design.scene.parts.is_empty());
            d.app.manage_account = true;
            d.draw(vec![]);
            d.click("Gemini");
            d.click("Done");
            assert!(d.app.preview.is_none());
            assert!(d.view().design.scene.parts.is_empty());
            assert!(!d.targets.contains_key("Block preview"));
            Ok(())
        },
    )
}
