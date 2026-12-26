//! Exercise the real worker, conversation, geometry, branch approval and
//! branch reopening with an offline provider. No account or network connection.
use super::*;
use layerwork_domain::{BooleanOp, Edit, Part, Placement};
use serde_json::{json, Value};

#[test]
fn snap_in_holder_uses_another_plate_and_branches_on_approval() -> Result<()> {
    isolated(
        "holder::snap_in_holder_uses_another_plate_and_branches_on_approval",
        |_| {
            let mut d = Desktop::new();
            d.replace("Drawer organizer", "Mounting panel");
            d.click("Create project");
            d.app.act("Add slotted panel", |b| {
                let mut panel = Part {
                    id: "panel".into(),
                    name: "Slot".into(),
                    material: Filament::default().id,
                    placement: Placement {
                        xyz: [10., 10., 0.],
                        ..Default::default()
                    },
                    shape: Shape::Boolean {
                        op: BooleanOp::Cut,
                        base: Box::new(Shape::Box {
                            size: [40., 20., 3.],
                        }),
                        tool: Box::new(Shape::Box {
                            size: [12., 10., 5.],
                        }),
                        tool_placement: Placement {
                            xyz: [14., 5., -1.],
                            ..Default::default()
                        },
                    },
                };
                panel.shape = Shape::Mesh(panel.mesh().map_err(anyhow::Error::msg)?);
                let mut design = b.design.clone();
                design.apply_edit(Edit::Add(panel))?;
                design.add_plate()?;
                b.draft(design)?;
                Ok(note("Added panel to plate 1"))
            });
            d.draw(vec![]);
            d.alt(Key::Num3);
            let original = d.view().head.clone();
            let first = "Create a snap-in headphone holder for plate 1 on a new branch";
            d.app.assistant.fixture(move |body, _| {
                let data: Value = serde_json::from_str(body)?;
                let project = &data["project"];
                assert_eq!(project["plate"], 2);
                let panel = &project["other_plates"][0]["parts"][0];
                assert_eq!(
                    panel["surface_samples"][0]["crossings_mm"],
                    json!([10., 24., 36., 50.])
                );
                let (answer, ops) = if data["request"] == first {
                    (
                        "I see a 12 by 10 mm opening. Which way does the panel face?",
                        json!([]),
                    )
                } else {
                    assert_eq!(data["conversation"][0]["user"], first);
                    assert_eq!(data["request"], "Vertical. Make it.");
                    (
                        "Test the two retaining fingers before loading the hook.",
                        json!([
                            {"tool":"branch","name":"headphone-holder"},
                            {"tool":"add_solid","name":"Snap hook","xyz":[25,25,0],
                             "base":{"kind":"extrusion","height_mm":11.4,"outline_mm":[
                                [11.5,0],[17.5,0],[17.5,28],[28,38],[77,38],[82,41],[82,53],
                                [77,53],[75,46],[24,46],[17.5,51],[17.5,61],[11.5,61],[11.5,35.7],
                                [8.2,35.7],[8.2,36.6],[4,36.6],[0,34],[0,33],[11.5,33],
                                [11.5,29],[0,29],[0,28],[4,25.4],[8.2,25.4],[8.2,26.3],[11.5,26.3]
                            ]}}
                        ]),
                    )
                };
                Ok(
                    json!({"request_id":data["request_id"],"source_sha256":data["source_sha256"],
                "rationale":answer,"assumptions":[],"affected_ids":[],"operations":ops})
                    .to_string(),
                )
            });
            d.draw(vec![]);
            for prompt in [first, "Vertical. Make it."] {
                d.replace("Ask about this plate…", prompt);
                d.click(crate::skin::glyph("send"));
                let until = Instant::now() + Duration::from_secs(10);
                while d.app.assistant.sending() {
                    assert!(Instant::now() < until);
                    d.draw(vec![]);
                }
                d.draw(vec![]);
            }
            let p = d.app.preview.as_ref().context("Missing hook preview")?;
            assert!(p.errors.is_empty());
            assert_eq!(p.design().nonempty_plates(), [1, 2]);
            let hook = &p.design().scene.parts[0];
            assert_eq!(hook.name, "Snap hook");
            assert_eq!(
                hook.mesh().map_err(anyhow::Error::msg)?.triangles.len(),
                104
            );
            assert_eq!(d.view().branch, "main");
            assert!(d.view().dirty);
            d.click("Plate 2");
            d.click("Plate 1");
            assert_eq!(d.app.preview.as_ref().unwrap().design().plate(), 1);
            assert_eq!(d.view().design.plate(), 2);
            d.click("Plate 1");
            d.click("Plate 2");
            assert_eq!(d.app.preview.as_ref().unwrap().design().plate(), 2);
            let caption = if d.targets.contains_key("Save, branch and apply") {
                "Save, branch and apply"
            } else {
                "Save & branch"
            };
            d.click(caption);
            assert_eq!(d.view().branch, "headphone-holder");
            assert!(d.view().dirty);
            assert_ne!(d.view().head, original);
            assert_eq!(d.view().design.nonempty_plates(), [1, 2]);
            d.app.switch_to("main".into(), None);
            d.draw(vec![]);
            assert!(!d.view().dirty);
            assert_eq!(d.view().design.nonempty_plates(), [1]);
            assert_eq!(d.view().design.count(), 2);
            d.app.switch_to("headphone-holder".into(), None);
            d.draw(vec![]);
            assert_eq!(d.view().design.scene.parts[0].name, "Snap hook");
            Ok(())
        },
    )
}
