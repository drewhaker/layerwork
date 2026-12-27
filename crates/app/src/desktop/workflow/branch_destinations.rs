use super::*;

fn actions(d: &mut Desktop, branch: &str) {
    let pos = d.targets[branch];
    let mut events = vec![Event::PointerMoved(pos)];
    events.extend([true, false].map(|pressed| Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Secondary,
        modifiers: Modifiers::NONE,
    }));
    d.draw(events);
}

#[test]
fn branch_menu_only_opens_the_chosen_destination_after_confirmation() -> Result<()> {
    isolated(
        "branch_destinations::branch_menu_only_opens_the_chosen_destination_after_confirmation",
        |_| {
            let mut d = conflicting_branches();
            let main = d.view().head.clone();
            d.app.act("Prepare another branch", |b| {
                b.project.fork("assembly/test", "main")?;
                b.reload()?;
                let mut target = b.design.clone();
                target.scale_part("block", 1.25)?;
                b.draft(target)?;
                b.commit("Choose an intermediate size")?;
                b.switch_branch("main")?;
                Ok(note("Branches ready"))
            });
            d.size = vec2(1280., 800.);
            d.draw(vec![]);
            let before = d.view().base.clone();
            for apply in [false, true] {
                let original = d.targets["taller"];
                actions(&mut d, "taller");
                assert!(d.targets.contains_key("Merge into main"));
                d.click(crate::skin::glyph("chevron-down"));
                assert!(d.targets.contains_key("Merge into"));
                assert!(
                    d.targets["taller"].distance(original) < 1.,
                    "source should not appear in picker"
                );
                d.click("assembly/test");
                assert!(d.targets.contains_key("Keep assembly/test"));
                assert!(!d.targets.contains_key("Keep main"));
                d.click("Use taller");
                d.click("Preview merge");
                d.draw(vec![]);
                assert!(d.view().base == before);
                assert!(d.targets.contains_key("Changes to assembly/test"));
                if apply {
                    d.click("Merge into assembly/test");
                } else {
                    d.click("Cancel");
                    assert!(d.view().base == before);
                }
            }
            assert_eq!(d.view().branch, "assembly/test");
            assert_eq!(d.view().design.scene.parts[0].placement.scale, 1.5);
            assert_eq!(d.view().branches, ["assembly/test", "main", "taller"]);
            d.app.act("Verify branches", move |b| {
                assert_eq!(b.project.resolve("main")?, main);
                assert_eq!(b.project.resolve("HEAD^2")?, b.project.resolve("taller")?);
                Ok(note("Verified"))
            });
            d.draw(vec![]);
            Ok(())
        },
    )
}

#[test]
fn history_tools_can_merge_main_into_another_branch() -> Result<()> {
    isolated(
        "branch_destinations::history_tools_can_merge_main_into_another_branch",
        |_| {
            let mut d = conflicting_branches();
            let before = d.view().base.clone();
            actions(&mut d, "main");
            assert!(!d.targets.contains_key("Delete branch…"));
            assert!(!d.targets.contains_key("Merge into main"));
            d.click("Merge into…");
            d.click("taller");
            assert!(d.targets.contains_key("Keep taller"));
            d.click("Cancel");
            assert!(d.view().base == before);
            history_tools(&mut d);
            d.click("Merge into…");
            assert!(d.targets.contains_key("Merge into"));
            // The same branch name appears again as the next row's heading.
            d.click_at(d.targets["Merge into"] + vec2(0., 37.));
            d.click("Use main");
            d.click("Preview merge");
            d.draw(vec![]);
            assert!(d.view().base == before);
            d.click("Merge into taller");
            assert_eq!(d.view().branch, "taller");
            assert_eq!(d.view().design.scene.parts[0].placement.scale, 0.75);
            Ok(())
        },
    )
}

#[test]
fn assisted_branch_confirmation_rechecks_changed_permissions() -> Result<()> {
    isolated(
        "branch_destinations::assisted_branch_confirmation_rechecks_changed_permissions",
        |_| {
            use crate::assistant::{BranchAction, Intent};
            let config = crate::platform::config_dir()?;
            std::fs::create_dir_all(&config)?;
            let path = config.join("assistant-permissions.json");
            let mut d = conflicting_branches();
            let before = d.view().base.clone();
            for (task, action, submit) in [
                (
                    "Conversation",
                    BranchAction::Merge("taller".into()),
                    "Merge into main",
                ),
                (
                    "Project history",
                    BranchAction::Delete("taller".into()),
                    "Delete taller",
                ),
            ] {
                std::fs::write(&path, br#"{"tasks":{}}"#)?;
                d.app.act("Open assistant review", move |b| {
                    workspace::BranchReview::open(
                        b,
                        action,
                        Some((diagnostics::Trace::default(), Intent::Auto)),
                    )
                });
                d.draw(vec![]);
                if submit == "Merge into main" {
                    d.click("Use taller");
                    d.click("Preview merge");
                    d.draw(vec![]);
                } else {
                    d.replace("Branch name", "taller");
                }
                let blocked = serde_json::json!({"tasks":{(task):{"access":"Read","route":null}}});
                std::fs::write(&path, serde_json::to_vec(&blocked)?)?;
                let target = d
                    .targets
                    .iter()
                    .find(|(k, _)| k.ends_with(submit))
                    .unwrap()
                    .1;
                let error = d.try_click_at(*target).unwrap_err();
                assert!(
                    error.to_string().contains(&format!("{task} is read only")),
                    "{error}"
                );
                assert!(d.view().base == before);
                assert_eq!(d.view().branches, ["main", "taller"]);
                d.app.error = false;
            }
            Ok(())
        },
    )
}

#[test]
fn branch_filter_matches_existing_destinations_and_clears_on_reopen() -> Result<()> {
    isolated(
        "branch_destinations::branch_filter_matches_existing_destinations_and_clears_on_reopen",
        |_| {
            let mut d = conflicting_branches();
            d.app.act("Prepare search choices", |b| {
                for i in 1..=9 {
                    b.project
                        .create_refs("main", Some(&format!("versions/fit-{i}")), None)?;
                }
                b.project.tag("versions/release", "main")?;
                Ok(note("Ready"))
            });
            d.draw(vec![]);
            let before = d.view().base.clone();
            actions(&mut d, "taller");
            d.click(crate::skin::glyph("chevron-down"));
            for (from, to) in [
                ("Filter branches", "release"),
                ("release", "taller"),
                ("taller", "nothing"),
            ] {
                d.replace(from, to);
                assert!(d.targets.contains_key("No matching branches"));
            }
            d.replace("nothing", "FIT-9");
            d.click("versions/fit-9");
            assert!(d.targets.contains_key("Keep versions/fit-9"));
            d.click("Cancel");
            assert!(d.view().base == before);
            actions(&mut d, "taller");
            d.click(crate::skin::glyph("chevron-down"));
            assert!(d.targets.contains_key("Filter branches"));
            assert!(d.targets.contains_key("versions/fit-1"));
            d.click(crate::skin::glyph("chevron-up"));
            assert!(!d.targets.contains_key("Filter branches"));
            d.click("Merge into main");
            assert!(d.targets.contains_key("Keep main"));
            d.click("Cancel");
            assert!(d.view().base == before);
            Ok(())
        },
    )
}
