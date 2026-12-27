use super::*;
use crate::materials::{example_filaments, Link};
use layerwork_domain::{Axis, Edit};
use std::path::Path;

fn imported_file(root: &Path) -> Result<std::path::PathBuf> {
    let file = root.join("panel.stl");
    std::fs::write(
        &file,
        include_bytes!("../../../../../fixtures/spice-rack.stl"),
    )?;
    Ok(file)
}

fn project(root: &Path) -> Result<Bench> {
    let mut b = Bench::create(&root.join("Layout"), false, root)?;
    let mut design = Design::new(Scene::pins());
    design.add_plate()?;
    design.select(1)?;
    b.draft(design)?;
    b.commit("Base with two plates")?;
    Ok(b)
}

fn start(b: &mut Bench) -> Result<()> {
    b.project.fork("test", "main")?;
    b.reload()
}
fn main(b: &mut Bench) -> Result<()> {
    b.project.switch("main")?;
    b.reload()
}

#[test]
fn merge_preserves_each_printers_nozzle_and_surface_across_reopen() -> Result<()> {
    use layerwork_domain::{BuildSurface, Nozzle};
    let tmp = tempfile::tempdir()?;
    let mut b = project(tmp.path())?;
    start(&mut b)?;
    let mut incoming = b.design.clone();
    incoming.hardware.a1.nozzle = Nozzle::Mm06;
    incoming.hardware.a1_mini.nozzle = Nozzle::Mm02;
    incoming.hardware.a1_mini.surface = BuildSurface::Smooth;
    b.draft(incoming)?;
    b.commit("Nozzles and smooth mini")?;

    main(&mut b)?;
    let mut primary = b.design.clone();
    primary.hardware.a1.surface = BuildSurface::Engineering;
    primary.hardware.a1_mini.nozzle = Nozzle::Mm08;
    primary.hardware.a1_mini.surface = BuildSurface::SuperTack;
    let mut expected = primary.hardware;
    expected.a1.nozzle = Nozzle::Mm06;
    expected.a1_mini.nozzle = Nozzle::Mm02;
    b.draft(primary)?;
    let old = b.commit("Engineering and SuperTack")?;
    let mut review = b.preview_merge("test", "main")?;
    assert_eq!(review.conflicts.len(), 2);
    assert!(!review.ready());
    for conflict in &mut review.conflicts {
        conflict.choice = Some(match conflict.title.as_str() {
            "A1 mini nozzle" => Side::Branch,
            "A1 mini build plate" => Side::Destination,
            other => panic!("Unexpected conflict {other}"),
        });
    }
    let review = b.resolve_merge(review)?;
    let proposal = review.preview.as_ref().context("Missing preview")?;
    assert_eq!(proposal.design.hardware, expected);
    for label in [
        "0.6 mm nozzle",
        "Engineering Plate",
        "0.2 mm nozzle",
        "Cool Plate SuperTack",
    ] {
        assert!(proposal.changes.iter().any(|change| change.contains(label)));
    }
    assert_eq!(b.project.head()?, old);
    b.merge_into(review)?;
    drop(b);
    let b = Bench::open(&tmp.path().join("Layout"), tmp.path())?;
    assert_eq!(b.design.hardware, expected);
    Ok(())
}

#[test]
fn independent_plates_profiles_and_assets_merge_as_complete_parts() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut b = project(tmp.path())?;
    let [a, c] = example_filaments();
    let ids = [b.save_profile(a)?, b.save_profile(c)?];
    let link = b.save_link(Link {
        members: ids.clone(),
        rationale: "Verify inlay".into(),
        confirmed: true,
        ..Link::default()
    })?;
    start(&mut b)?;
    b.accept(b.link_preview(&link.id, 0, false, false)?)?;
    let plan = ColorPlan {
        axis: Axis::Z,
        offsets_mm: vec![8.],
        profiles: ids.to_vec(),
    };
    b.accept(b.color_preview("pin-3", &plan)?)?;
    let mut d = b.design.clone();
    d.add_plate()?;
    d.wall_speed = 43.;
    b.draft(d)?;
    let path = imported_file(tmp.path())?;
    let source = Source {
        author: "Workshop".into(),
        license: "CC BY".into(),
        ..Default::default()
    };
    b.accept(b.import_preview(&path, 0.4, source, &Default::default())?)?;
    let imported = b.design.scene.parts[0].clone();
    let source_hash = b.design.sources[&imported.id].clone();
    let incoming = b.commit("Incoming colors, inlay and separate plate")?;
    main(&mut b)?;
    let mut next = b.design.clone();
    next.add_plate()?;
    next.select(1)?;
    next.move_part("pin-2", 3)?;
    next.clearance.brim_mm = 0.5;
    b.draft(next)?;
    let previous = b.commit("Independent main plate")?;
    let review = b.preview_merge("test", "main")?;
    assert!(review.conflicts.is_empty());
    assert!(review.ready());
    assert!(!review.preview.as_ref().unwrap().changes.is_empty());
    assert_eq!(b.project.head()?, previous);
    let merged = b.merge_into(review)?;
    assert_eq!(b.project.resolve("main^1")?, previous);
    assert_eq!(b.project.resolve("main^2")?, incoming);
    assert_eq!(b.project.resolve("test")?, incoming);
    assert_eq!(
        b.project.asset(&merged, &source_hash)?,
        std::fs::read(path)?
    );
    drop(b);
    let mut b = Bench::open(&tmp.path().join("Layout"), tmp.path())?;
    assert_eq!(b.design.count(), 4);
    let plates = b.design.plates().collect::<Vec<_>>();
    assert_eq!(plates[2].parts[0].id, "pin-2");
    assert_eq!(plates[3].parts, std::slice::from_ref(&imported));
    assert_eq!(b.design.source(&imported.id).unwrap().author, "Workshop");
    assert_eq!(b.design.wall_speed, 43.);
    assert_eq!(b.design.clearance.brim_mm, 0.5);
    assert_eq!(b.design.colors["pin-3"], plan);
    assert_eq!(b.design.links["pin-1"].profile, link);
    for id in ids {
        assert!(b.design.profiles.contains_key(&id));
    }
    assert!(!b.edits.can_undo());
    assert!(b.preview_merge("test", "main").is_err());
    // The incoming branch knows the imported part as plate 3, but the
    // first merge appended that plate to main as plate 4.
    b.project.switch("test")?;
    b.reload()?;
    let mut d = b.design.clone();
    d.select(3)?;
    d.scale_part(&imported.id, 0.5)?;
    b.draft(d)?;
    b.commit("Scale imported part on original branch")?;
    let second = b.preview_merge("test", "main")?;
    assert!(second.ready());
    assert_eq!(second.heads.base, incoming);
    b.merge_into(second)?;
    let plates = b.design.plates().collect::<Vec<_>>();
    assert_eq!(plates.len(), 4);
    assert_eq!(plates[2].parts.len(), 1);
    assert_eq!(plates[2].parts[0].id, "pin-2");
    assert_eq!(plates[3].parts[0].id, imported.id);
    assert_eq!(plates[3].parts[0].placement.scale, 0.5);
    // Adding to that plate is ambiguous, unlike editing an existing ID.
    b.project.switch("test")?;
    b.reload()?;
    let mut d = b.design.clone();
    d.select(3)?;
    let mut copy = d.scene.parts[0].clone();
    copy.id = "second-import".to_string();
    d.copy_source(&imported.id, &copy.id);
    d.scene.parts.push(copy);
    b.draft(d)?;
    b.commit("Add another copy alongside the imported part")?;
    let mut review = b.preview_merge("test", "main")?;
    assert_eq!(review.conflicts.len(), 1);
    assert_eq!(review.conflicts[0].key, "align-2");
    assert!(!review.ready());
    review.conflicts[0].choice = Some(Side::Destination);
    let mut review = b.resolve_merge(review)?;
    assert_eq!(
        review
            .preview
            .as_ref()
            .unwrap()
            .design
            .plates()
            .nth(2)
            .unwrap()
            .parts
            .len(),
        2
    );
    review.conflicts[0].choice = Some(Side::Branch);
    let review = b.resolve_merge(review)?;
    b.merge_into(review)?;
    let plates = b.design.plates().collect::<Vec<_>>();
    assert_eq!(plates[2].parts.len(), 1);
    assert_eq!(plates[3].parts.len(), 2);
    assert_eq!(plates[3].parts[1].id, "second-import");
    assert_eq!(b.design.sources["second-import"], source_hash);
    Ok(())
}

#[test]
fn conflicts_require_explicit_review_and_cannot_publish_after_a_new_draft() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut b = project(tmp.path())?;
    start(&mut b)?;
    let mut d = b.design.clone();
    d.scene.parts[0].name = "Alternative".into();
    d.apply_edit(Edit::Remove { id: "pin-2".into() })?;
    d.scene.parts.last_mut().unwrap().name = "Keep incoming".into();
    d.wall_speed = 50.;
    b.draft(d)?;
    b.commit("Revise one and delete another")?;
    main(&mut b)?;
    let mut d = b.design.clone();
    d.scene.parts[0].name = "Original".into();
    d.scene.parts[1].name = "Moved".into();
    d.wall_speed = 32.;
    b.draft(d)?;
    let main_tip = b.commit("Change both on main")?;
    let mut review = b.preview_merge("test", "main")?;
    assert!(!review.ready());
    assert_eq!(review.conflicts.len(), 3);
    for conflict in &mut review.conflicts {
        assert!(!conflict.title.is_empty());
        assert_ne!(conflict.destination, conflict.branch);
        conflict.choice = Some(if conflict.key == "part-pin-2" {
            Side::Destination
        } else {
            Side::Branch
        });
    }
    assert!(!review.ready());
    let mut review = b.resolve_merge(review)?;
    assert!(review.ready());
    review.conflicts[0].choice = Some(Side::Destination);
    assert!(!review.ready());
    let review = b.resolve_merge(review)?;
    let design = &review.preview.as_ref().unwrap().design;
    assert_eq!(design.scene.parts[0].name, "Alternative");
    assert_eq!(design.scene.parts[1].name, "Moved");
    assert_eq!(design.scene.parts.last().unwrap().name, "Keep incoming");
    assert_eq!(design.wall_speed, 32.);
    let mut changed = b.design.clone();
    changed.wall_speed = 49.;
    b.draft(changed)?;
    assert!(b.merge_into(review).is_err());
    assert_eq!(b.project.head()?, main_tip);
    assert_eq!(b.design.wall_speed, 49.);
    b.undo()?;
    let mut review = b.preview_merge("test", "main")?;
    for c in &mut review.conflicts {
        c.choice = Some(Side::Branch);
    }
    let review = b.resolve_merge(review)?;
    b.merge_into(review)?;
    assert!(!b.design.scene.parts.iter().any(|p| p.id == "pin-2"));
    assert_eq!(b.design.wall_speed, 50.);
    Ok(())
}

#[test]
fn conflicting_attribution_for_identical_bytes_is_visible_and_preserved() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut b = project(tmp.path())?;
    let path = imported_file(tmp.path())?;
    let source = Source {
        author: "Workshop".into(),
        license: "CC BY".into(),
        ..Default::default()
    };
    let mut d = b.design.clone();
    d.select(2)?;
    b.draft(d)?;
    b.accept(b.import_preview(&path, 0.4, source, &Default::default())?)?;
    let id = b.design.scene.parts[0].id.clone();
    let hash = b.design.sources[&id].clone();
    b.commit("Import attributed model")?;
    let revise = |b: &mut Bench, author: &str| -> Result<()> {
        let mut d = b.design.clone();
        let mut source = d.source(&id).unwrap().clone();
        source.author = author.into();
        let origin = d.register_source(source);
        d.set_source(&id, Some(hash.clone()), Some(origin));
        b.draft(d)?;
        b.commit("Correct the original creator")?;
        Ok(())
    };
    start(&mut b)?;
    revise(&mut b, "Branch creator")?;
    main(&mut b)?;
    revise(&mut b, "Main creator")?;
    let mut review = b.preview_merge("test", "main")?;
    assert_eq!(review.conflicts.len(), 1);
    let conflict = &mut review.conflicts[0];
    assert!(conflict.destination.contains("Main creator"));
    assert!(conflict.branch.contains("Branch creator"));
    conflict.choice = Some(Side::Branch);
    let review = b.resolve_merge(review)?;
    let changes = &review.preview.as_ref().unwrap().changes;
    assert!(changes.iter().any(|s| s.contains("source information")));
    let merged = b.merge_into(review)?;
    assert_eq!(b.design.source(&id).unwrap().author, "Branch creator");
    assert_eq!(b.project.asset(&merged, &hash)?, std::fs::read(path)?);
    Ok(())
}

#[test]
fn concurrent_plate_moves_need_a_destination_and_preserve_other_edits() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut b = project(tmp.path())?;
    let mut d = b.design.clone();
    d.add_plate()?;
    d.select(1)?;
    b.draft(d)?;
    b.commit("Three plates")?;
    start(&mut b)?;
    let mut d = b.design.clone();
    d.move_part("pin-1", 2)?;
    b.draft(d)?;
    b.commit("Move to second plate")?;
    main(&mut b)?;
    let mut d = b.design.clone();
    d.scene.parts[0].name = "Named on main".into();
    d.move_part("pin-1", 3)?;
    b.draft(d)?;
    b.commit("Rename and move to third plate")?;
    let mut review = b.preview_merge("test", "main")?;
    assert_eq!(review.conflicts.len(), 1);
    assert_eq!(review.conflicts[0].destination, "Plate 3");
    assert_eq!(review.conflicts[0].branch, "Plate 2");
    review.conflicts[0].choice = Some(Side::Branch);
    let review = b.resolve_merge(review)?;
    b.merge_into(review)?;
    let plates = b.design.plates().collect::<Vec<_>>();
    assert_eq!(plates[1].parts[0].id, "pin-1");
    assert_eq!(plates[1].parts[0].name, "Named on main");
    assert!(plates[2].parts.is_empty());
    Ok(())
}

#[test]
fn removed_plate_and_concurrent_work_require_a_complete_layout_choice() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut b = project(tmp.path())?;
    start(&mut b)?;
    let mut d = b.design.clone();
    d.select(2)?;
    d.remove_empty()?;
    b.draft(d)?;
    let incoming = b.commit("Remove second plate")?;
    main(&mut b)?;
    let mut d = b.design.clone();
    d.move_part("pin-1", 2)?;
    b.draft(d)?;
    let old = b.commit("Use second plate")?;
    let mut review = b.preview_merge("test", "main")?;
    assert_eq!(review.conflicts[0].key, "whole");
    review.conflicts[0].choice = Some(Side::Branch);
    let review = b.resolve_merge(review)?;
    b.merge_into(review)?;
    assert_eq!(b.design.count(), 1);
    assert_eq!(b.project.resolve("main^1")?, old);
    assert_eq!(b.project.resolve("main^2")?, incoming);
    Ok(())
}
