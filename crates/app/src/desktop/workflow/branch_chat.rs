use super::*;
use serde_json::{json, Value};

fn ask(d: &mut Desktop, prompt: &str) {
    d.replace("Ask about this plate…", prompt);
    d.click(crate::skin::glyph("send"));
    let until = Instant::now() + Duration::from_secs(10);
    while d.app.assistant.sending() {
        assert!(Instant::now() < until);
        d.draw(vec![]);
    }
    d.draw(vec![]);
    assert!(d.app.model_state.branch_review.is_some());
    assert!(d.app.panel == Panel::Assistant);
}

#[test]
fn chat_uses_the_same_merge_conflicts_and_deletion_confirmation_as_history() -> Result<()> {
    isolated(
        "branch_chat::chat_uses_the_same_merge_conflicts_and_deletion_confirmation_as_history",
        |_| {
            let mut d = conflicting_branches();
            let before = d.view().head.clone();
            d.alt(Key::Num3);
            d.app.assistant.fixture(|body, _| {
                let data: Value = serde_json::from_str(body)?;
                assert_eq!(data["history"]["branches"], json!(["main", "taller"]));
                let tool = match data["request"].as_str() {
                    Some("Delete taller") => "delete_branch",
                    Some("Merge taller into main") => "merge_into_main",
                    _ => panic!("Unexpected test request"),
                };
                Ok(json!({
                    "request_id":data["request_id"],"source_sha256":data["source_sha256"],
                    "rationale":"Review the branch changes before applying.",
                    "assumptions":[], "affected_ids":[],
                    "operations":[{"tool":tool, "name":"taller"}]
                })
                .to_string())
            });
            ask(&mut d, "Delete taller");
            d.replace("Branch name", "other");
            d.click("Delete taller");
            assert_eq!(d.view().branches, ["main", "taller"]);
            d.click("Cancel");
            assert_eq!(d.view().head, before);

            ask(&mut d, "Merge taller into main");
            d.click("Use taller");
            d.click("Preview merge");
            d.draw(vec![]);
            assert!(d.app.panel == Panel::Assistant);
            assert_eq!(d.view().head, before);
            d.click("Merge into main");
            assert_ne!(d.view().head, before);
            assert_eq!(d.view().design.scene.parts[0].placement.scale, 1.5);
            assert_eq!(d.view().branches, ["main", "taller"]);

            ask(&mut d, "Delete taller");
            assert_eq!(d.view().branches, ["main", "taller"]);
            d.click("Delete taller");
            assert_eq!(d.view().branches, ["main"]);
            Ok(())
        },
    )
}
