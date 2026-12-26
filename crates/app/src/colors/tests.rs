use super::*;
use crate::{materials::example_filaments, review::Review};
use layerwork_domain::Edit;

fn sample(root: &std::path::Path) -> Result<(Bench, [String; 2])> {
    let b = Bench::create(&root.join("sample"), true, root)?;
    let [a, c] = example_filaments();
    let ids = [b.save_profile(a)?, b.save_profile(c)?];
    Ok((b, ids))
}

fn proposal(b: &Bench, ids: &[String]) -> Result<Review> {
    b.color_preview(
        "pin-3",
        &ColorPlan {
            axis: Axis::Z,
            offsets_mm: vec![8.],
            profiles: ids.to_vec(),
        },
    )
}

#[test]
fn recovery_uses_live_stock_and_links_but_keeps_the_pinned_color() -> Result<()> {
    use crate::materials::{Link, Process};

    let dir = tempfile::tempdir()?;
    let data = dir.path().join("data");
    let backup = dir.path().join("backup");
    let restored = dir.path().join("recovered");
    let (mut original, [body, older]) = sample(&data)?;
    original.assign(0, &older)?;
    original.commit("Pin the original spool settings")?;
    let pinned = original.design.bytes()?;
    original.lib.backup(&original.project, &backup)?;
    let mut silk = original.design.profiles[&older].clone();
    silk.color = "#FF4466".into();
    let inlay = original.save_revision(silk, Some(&older), &[])?;
    layerwork_storage::restore(&backup, &restored)?;
    let mut copy = Bench::open(&restored.join("project"), &data)?;
    copy.use_shared_materials(&data)?;
    assert!(copy.lib.profile(&inlay).is_err());
    assert!(copy.assign(0, &older).is_err());
    assert_eq!(copy.design.bytes()?, pinned);
    let link = copy.save_link(Link {
        members: [body, inlay.clone()],
        process: copy.save_process(Process::default())?,
        rationale: "Keep the assigned pin shape".into(),
        confirmed: true,
        ..Link::default()
    })?;
    assert_eq!(original.lib.links()?[0].id, link.id);
    assert!(copy.lib.links()?.is_empty());
    let preview = copy.link_preview(&link.id, 0, false, false)?;
    original.lib.set_profile_archived(&inlay, true)?;
    assert!(copy.accept(preview).is_err());
    assert_eq!(copy.design.bytes()?, pinned);
    original.lib.set_profile_archived(&inlay, false)?;
    copy.accept(copy.link_preview(&link.id, 0, false, false)?)?;
    assert_eq!(copy.design.profiles[&inlay].color, "#FF4466");
    assert_eq!(copy.project.scene("HEAD")?, original.project.scene("HEAD")?);
    assert_eq!(original.design.bytes()?, pinned);
    Ok(())
}

#[test]
fn availability_matters_for_new_edits_but_never_changes_history() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut b, ids) = sample(dir.path())?;
    let before = b.design.bytes()?;
    let pending = proposal(&b, &ids)?;
    let diff = crate::compare::revisions(&b.design, &pending.next).join(" ");
    assert!(diff.contains("8 mm") && diff.contains("Honey") && diff.contains("#F2B950"));
    let spool = b
        .lib
        .profile_records()?
        .into_iter()
        .find(|p| p.id == ids[1])
        .unwrap();
    let mut stock = b.lib.stock(&spool.filament_id)?;
    stock.available = false;
    b.lib.save_stock(&stock)?;
    assert!(b.accept(pending).is_err());
    assert!(proposal(&b, &ids).is_err());
    assert_eq!(b.design.bytes()?, before);
    stock.available = true;
    b.lib.save_stock(&stock)?;
    b.accept(proposal(&b, &ids)?)?;
    let colors = b.design.colors.clone();
    b.undo()?;
    assert_eq!(b.design.bytes()?, before);
    b.redo()?;
    assert_eq!(b.design.colors, colors);
    let rev = b.commit("Colored pin")?;
    let slots = BTreeMap::from([(ids[0].clone(), Some(1)), (ids[1].clone(), Some(3))]);
    let first = b.export(&rev, 1, None, &slots, dir.path())?;
    let receipt: serde_json::Value =
        serde_json::from_slice(&b.lib.exports(b.project.id())?[0].manifest)?;
    assert_eq!(
        receipt["plate_reviews"][0]["color_bands"],
        serde_json::json!(colors)
    );
    b.assign(0, &ids[1])?;
    assert!(b.design.colors.is_empty());
    stock.archived = true;
    b.lib.save_stock(&stock)?;
    assert_eq!(b.reproduce(&first.id, dir.path())?.digest, first.digest);
    b.accept(b.transfer_preview(&rev, "pin-3", true)?)?;
    assert_eq!(b.design.colors, colors);
    Ok(())
}

#[test]
fn variants_and_copies_keep_their_regions_and_part_identity() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut b, ids) = sample(dir.path())?;
    b.accept(proposal(&b, &ids)?)?;
    let mut d = b.design.clone();
    d.apply_edit(Edit::Duplicate {
        id: "pin-3".into(),
        new_id: "new".into(),
        offset_mm: [30., 0., 0.],
    })?;
    assert_eq!(d.colors["pin-3"], d.colors["new"]);
    d.add_plate()?;
    d.select(1)?;
    d.move_part("new", 2)?;
    assert_eq!(d.used(), ids.iter().cloned().collect());
    d.select(1)?;
    d.pin_variants("pin-3")?;
    d.validate()?;
    assert_eq!(d.colors.len(), 6);
    d.apply_edit(Edit::Remove { id: "pin-3".into() })?;
    assert_eq!(d.colors.len(), 5);
    let prior = d.bytes()?;
    assert!(d
        .apply_edit(Edit::Split {
            id: "pin-4".into(),
            new_id: "cut".into(),
            axis: Axis::Z,
            offset_mm: 4.
        })
        .is_err());
    assert_eq!(d.bytes()?, prior);
    d.validate()?;
    Ok(())
}

#[test]
fn malformed_regions_cannot_be_silently_reduced_to_one_material() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (b, ids) = sample(dir.path())?;
    let original = proposal(&b, &ids)?.next;
    let mut d = original.clone();
    d.colors.get_mut("pin-3").unwrap().offsets_mm[0] = 20_000.;
    assert!(Design::read_supported(&d.bytes()?).is_err());
    d = original.clone();
    d.colors.get_mut("pin-3").unwrap().profiles.reverse();
    assert!(d.validate().is_err());
    d = original.clone();
    d.profiles.remove(&ids[1]);
    assert!(d.validate().is_err());
    d = original.clone();
    d.scene.parts.clear();
    assert!(d.validate().is_err());
    let bad = [ids[0].clone(), ids[0].clone()];
    assert!(proposal(&b, &bad).is_err());
    Ok(())
}

#[test]
fn scaled_bands_survive_undo_reopen_export_and_replay() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut b, ids) = sample(dir.path())?;
    b.accept(proposal(&b, &ids)?)?;
    let unscaled = b.design.bytes()?;
    let mut scaled = b.design.clone();
    scaled.scale_part("pin-3", 0.75)?;
    let after = scaled.bytes()?;
    b.accept(Review::new(&b, "Scale pin", scaled)?)?;
    assert_eq!(b.design.colors["pin-3"].offsets_mm, vec![6.]);
    b.undo()?;
    assert_eq!(b.design.bytes()?, unscaled);
    b.redo()?;
    assert_eq!(b.design.bytes()?, after);
    let rev = b.commit("Scale two-color part")?;
    drop(b);
    let b = Bench::open(&dir.path().join("sample"), dir.path())?;
    assert_eq!(b.design.bytes()?, after);
    let slots = BTreeMap::from([(ids[0].clone(), Some(1)), (ids[1].clone(), Some(3))]);
    let export = b.export(&rev, 1, None, &slots, dir.path())?;
    let printed = layerwork_import::read(&export.path, 1.)?;
    let height = printed
        .parts
        .iter()
        .flat_map(|part| &part.mesh.vertices)
        .map(|v| v[2])
        .fold(f64::NEG_INFINITY, f64::max);
    let part = &b.design.scene.parts[0];
    let actual = part.bounds().map_err(anyhow::Error::msg)?.size();
    assert!((height - actual[2]).abs() < 1e-5);
    assert_eq!(b.reproduce(&export.id, dir.path())?.digest, export.digest);
    Ok(())
}
