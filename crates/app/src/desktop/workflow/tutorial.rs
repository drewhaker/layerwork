//! Exercise Help through the real rail, menu, keyboard and workspace.
use super::*;

fn expect_above(d: &Desktop, first: &str, second: &str) {
    let a = d.targets[first];
    let b = d.targets[second];
    assert!(
        (a.x - b.x).abs() < 25. && (35. ..=110.).contains(&(b.y - a.y)),
        "{first} at {a:?}, {second} at {b:?}"
    );
}

fn press(d: &mut Desktop, button: Key) {
    d.draw(key(button, Modifiers::NONE).to_vec());
}

#[test]
fn first_run() -> Result<()> {
    isolated("tutorial::first_run", |_| {
        let mut d = Desktop::new();
        assert!(!d.app.tutorial.open);
        expect_above(&d, "Help", "Settings");
        expect_above(
            &d,
            crate::skin::glyph("circle-help"),
            crate::skin::glyph("settings"),
        );
        d.replace("Drawer organizer", "Fit test");
        d.click("Help");
        assert!(d.targets.contains_key("Your first 3MF"));
        d.click("Next");
        assert!(d.targets.contains_key("Start with a blank plate"));
        d.click("Back");
        d.click("Close");
        assert!(!d.app.tutorial.open);
        assert!(d.targets.contains_key("Fit test"));
        assert!(d.app.view.is_none());
        assert!(d.app.projects.recent.is_empty());
        Ok(())
    })
}

#[test]
fn compact_screen() -> Result<()> {
    isolated("tutorial::compact_screen", |_| {
        let mut d = Desktop::new();
        d.size = vec2(320., 400.);
        d.draw(vec![]);
        d.click(crate::skin::glyph("menu"));
        expect_above(&d, "Help", "Settings");
        d.click("Help");
        d.click("1 of 9");
        assert!(d.targets.contains_key("Studio & export"));
        d.click("Parts");
        assert!(d.targets.contains_key("Make a block"));
        press(&mut d, Key::ArrowLeft);
        d.click("Back");
        for _ in 1..9 {
            d.click("Next");
        }
        assert!(d.targets.contains_key("Export your 3MF"));
        d.click("Finish");
        assert!(!d.app.tutorial.open);
        press(&mut d, Key::F1);
        assert!(d.targets.contains_key("Your first 3MF"));
        for height in [625., 649., 650., 720.] {
            d.size = vec2(1000., height);
            d.draw(vec![]);
            if height < 650. {
                d.click("1 of 9");
            }
            d.click("Studio & export");
            assert!(
                d.targets.contains_key("Export your 3MF"),
                "at height {height}"
            );
            if height < 650. {
                d.click("9 of 9");
            }
            d.click("Printer setup");
            assert!(d.targets.contains_key("Your first 3MF"));
        }
        press(&mut d, Key::Escape);
        assert!(!d.app.tutorial.open);
        Ok(())
    })
}

#[test]
fn preserves_drafts_and_studio_review() -> Result<()> {
    isolated("tutorial::preserves_drafts_and_studio_review", |_| {
        let mut d = Desktop::new();
        d.replace("Drawer organizer", "Fit test");
        d.click("Create project");
        let head = d.view().head.clone();
        d.click("Preview new part");
        assert!(d.app.preview.is_some());
        d.click("Help");
        d.click("Parts");
        press(&mut d, Key::Escape);
        assert!(d.app.preview.is_some());
        assert!(!d.view().dirty);
        d.click("Apply preview");
        let scene = d.view().design.scene.clone();
        assert!(d.view().dirty);
        d.alt(Key::Num3);
        d.replace("Ask about this plate…", "Make this block wider");
        let mut open = key(Key::F1, Modifiers::NONE).to_vec();
        open.extend(key(Key::Enter, Modifiers::NONE));
        d.draw(open);
        assert!(d.targets.contains_key("Make a block"));
        press(&mut d, Key::ArrowRight);
        assert!(d.targets.contains_key("Center the block"));
        press(&mut d, Key::Enter);
        d.alt(Key::Num2);
        press(&mut d, Key::Escape);
        assert!(d.app.panel == Panel::Assistant);
        assert!(!d.app.assistant.sending());
        assert!(d.targets.contains_key("Make this block wider"));
        assert_eq!(d.view().design.scene, scene);
        assert_eq!(d.view().head, head);
        d.alt(Key::Num1);
        d.click("Save checkpoint");
        press(&mut d, Key::Enter);
        d.alt(Key::S);
        expect_above(&d, "Help", "Settings");
        assert!(d.app.handoff.is_some());
        d.size = vec2(700., 400.);
        d.draw(vec![]);
        expect_above(
            &d,
            crate::skin::glyph("circle-help"),
            crate::skin::glyph("settings"),
        );
        d.click(crate::skin::glyph("circle-help"));
        assert!(d.targets.contains_key("Center the block"));
        press(&mut d, Key::Escape);
        assert!(d.app.panel == Panel::Studio && d.app.handoff.is_some());
        assert!(d.view().exports.is_empty());
        d.size = vec2(1586., 992.);
        d.draw(vec![]);
        d.click("Save 3MF only");
        assert_eq!(d.view().exports.len(), 1);
        Ok(())
    })
}

#[test]
fn temperature_guidance_is_local_and_preserves_work() -> Result<()> {
    isolated(
        "tutorial::temperature_guidance_is_local_and_preserves_work",
        |_| {
            let mut d = Desktop::new();
            d.replace("Drawer organizer", "Temperature trial");
            d.click("Create project");
            d.click("Preview new part");
            d.click("Apply preview");
            assert!(d.view().dirty);
            let scene = d.view().design.scene.clone();
            d.alt(Key::Num2);
            d.add_spool("Teal", "#188080");
            d.alt(Key::Num3);
            d.replace(
                "Ask about this plate…",
                "How do I adjust a filament temperature?",
            );
            press(&mut d, Key::Enter);
            d.click("Show temperature controls");
            d.click("Next");
            assert!(d
                .targets
                .contains_key("Temperature guide · 1 of 4 · Nozzle"));
            d.click("Next");
            assert!(d.targets.contains_key("Temperature guide · 2 of 4 · Bed"));
            d.click("Back");
            d.click("Exit");
            d.click("Cancel");
            assert!(d.view().dirty);
            assert_eq!(scene, d.view().design.scene);
            d.alt(Key::Num3);
            d.click("Show temperature controls");
            d.click("Next");
            d.click("Draft request in chat");
            assert!(d.app.panel == Panel::Assistant);
            assert!(d
                .targets
                .keys()
                .any(|k| k.contains("Change only the Nozzle temperature for Teal")));
            assert_eq!(scene, d.view().design.scene);
            assert!(help::topic("Set Teal to 220 °C").is_none());
            Ok(())
        },
    )
}
