use super::*;
use crate::{
    document::Source,
    materials::{example_filaments, Link, Process},
};
use layerwork_domain::{Edit, PinRecipe};
use layerwork_storage::{digest, restore};

const RACK: &[u8] = include_bytes!("../../../../fixtures/spice-rack.stl");
const PARENT: &str = "pivot-pin";
const FORK: &str = "assembly-trial";
const TAG: &str = "three-plate-baseline";

fn select(b: &mut Bench, plate: usize) -> Result<()> {
    let mut next = b.design.clone();
    next.select(plate)?;
    b.draft(next)
}

fn switch(b: &mut Bench, branch: &str) -> Result<()> {
    b.project.switch(branch)?;
    b.reload()
}

fn three_plates(dir: &Path) -> Result<Bench> {
    let mut b = Bench::create(&dir.join("Whole assembly"), true, &dir.join("library"))?;
    let [a, c] = example_filaments();
    let link = b.save_link(Link {
        members: [b.save_profile(a)?, b.save_profile(c)?],
        process: b.save_process(Process::default())?,
        rationale: "Body and shoulder inlay".into(),
        confirmed: true,
        ..Link::default()
    })?;
    b.pins()?;
    b.accept(b.link_preview(&link.id, 2, false, true)?)?;
    let mut next = b.design.clone();
    next.add_plate()?;
    b.draft(next)?;
    let source = Source {
        author: "Fixture Studio".into(),
        license: "CC BY 4.0".into(),
        restrictions: "Credit the maker".into(),
        url: "https://www.thingiverse.com/thing:1234".into(),
        retrieved: "2026-12-24".into(),
        ..Source::default()
    };
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/spice-rack.stl");
    b.accept(b.import_preview(&path, 0.5, source, &Default::default())?)?;
    b.assign(0, &link.members[1])?;
    let mut next = b.design.clone();
    next.add_plate()?;
    b.draft(next)?;
    for id in ["clip-1", "clip-2"] {
        b.accept(b.transfer_preview("end-clips", id, false)?)?;
    }
    // Save from the middle plate to exercise both preceding and following plates.
    select(&mut b, 2)?;
    let base = b.commit("Five linked pins, a rack and two clips")?;
    b.project.tag(TAG, &base)?;
    Ok(b)
}

#[test]
fn live_fork_commits_the_draft_only_with_consent_and_a_valid_name() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut b = three_plates(dir.path())?;
    let original = b.project.head()?;
    let mut d = b.design.clone();
    d.add_plate()?;
    b.draft(d)?;
    let draft = b.design.bytes()?;
    assert!(b.fork_current("existing", None).is_err());
    assert!(b.fork_current("main", Some("Do not commit")).is_err());
    assert_eq!(b.project.head()?, original);
    assert!(b.project.draft()?.is_some());
    b.fork_current(FORK, Some("Include the fourth plate"))?;
    assert_eq!(b.project.branch()?, FORK);
    assert_eq!(b.design.bytes()?, draft);
    assert_eq!(b.project.head()?, b.project.resolve(PARENT)?);
    assert_ne!(b.project.head()?, original);
    assert!(b.project.draft()?.is_none());
    switch(&mut b, PARENT)?;
    assert_eq!(b.design.bytes()?, draft);
    b.design.select(1)?;
    b.fork_current("clean-fork", None)?;
    assert_eq!(b.design.plate(), 1);
    assert_eq!(b.project.head()?, b.project.resolve(PARENT)?);
    Ok(())
}

#[test]
fn fork_copies_every_plate_and_isolates_changes_to_geometry_and_materials() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut b = three_plates(dir.path())?;
    let baseline = b.design.clone();
    let original = b.project.scene(PARENT)?;
    let parent_head = b.project.head()?;
    let main_head = b.project.resolve("main")?;
    let imported = baseline.scene.parts[0].id.clone();
    let stale = b.edit_preview(Edit::Remove {
        id: imported.clone(),
    })?;

    b.project.fork(FORK, TAG)?;
    b.reload()?;
    assert_eq!(b.project.head()?, parent_head);
    assert!(b.accept(stale).is_err());
    assert!(b.project.draft()?.is_none());
    assert_eq!(b.design.plate(), 2);
    assert_eq!(
        b.design.plates().map(|p| p.parts.len()).collect::<Vec<_>>(),
        [5, 1, 2]
    );
    assert!(b.design.plates().eq(baseline.plates()));
    assert_eq!(b.design.links.len(), 5);
    assert_eq!(b.design.links, baseline.links);
    assert_eq!(b.design.profiles, baseline.profiles);
    assert_eq!(b.design.process, baseline.process);
    assert_eq!(b.design.sources[&imported], digest(RACK));
    assert_eq!(b.project.asset(FORK, &digest(RACK))?, RACK);
    let origin = b.design.source(&imported).unwrap();
    assert_eq!(origin.author, "Fixture Studio");
    assert_eq!(origin.scale_mm, Some(0.5));
    assert!(baseline.source(&imported) == Some(origin));

    b.assign(0, &baseline.links["pin-3"].profile.members[0])?;
    select(&mut b, 1)?;
    b.accept(b.edit_preview(Edit::Reshape {
        id: "pin-3".into(),
        shape: Shape::Pin(PinRecipe {
            shank_mm: 9.25,
            ..Default::default()
        }),
    })?)?;
    select(&mut b, 3)?;
    b.accept(b.edit_preview(Edit::Remove {
        id: "clip-2".into(),
    })?)?;
    let trial = b.commit("Revise one item on each plate")?;
    assert_ne!(trial, parent_head);
    let changed = Design::read(&b.project.scene(FORK)?)?;
    let plates: Vec<_> = changed.plates().collect();
    assert!(matches!(plates[0].parts[2].shape, Shape::Pin(p) if p.shank_mm == 9.25));
    assert_eq!(
        plates[1].parts[0].material,
        baseline.links["pin-3"].profile.members[0]
    );
    assert_eq!(plates[2].parts.len(), 1);
    assert!(changed.source(&imported) == baseline.source(&imported));
    switch(&mut b, PARENT)?;
    assert_eq!(b.project.head()?, parent_head);
    assert_eq!(b.project.resolve("main")?, main_head);
    assert_eq!(b.project.scene(PARENT)?, original);
    assert_eq!(b.project.scene(TAG)?, original);
    assert_eq!(b.design.bytes()?, baseline.bytes()?);
    Ok(())
}

#[test]
fn dirty_branches_recover_independent_drafts_and_pending_imports_after_relocation() -> Result<()> {
    let output = tempfile::tempdir()?;
    let backup = output.path().join("backup");
    let restored = output.path().join("restored");
    let original = tempfile::tempdir()?;
    let mut b = three_plates(original.path())?;
    let baseline = b.project.head()?;
    let mut next = b.design.clone();
    next.add_plate()?;
    b.draft(next)?;
    let path = original.path().join("new-source.stl");
    let staged = [RACK, b"\n"].concat();
    fs::write(&path, &staged)?;
    b.accept(b.import_preview(&path, 0.25, Source::default(), &Default::default())?)?;
    let parent_draft = b.design.bytes()?;
    b.project.fork(FORK, TAG)?;
    b.reload()?;
    assert_eq!(b.design.count(), 3);
    assert!(b.project.draft()?.is_none());
    select(&mut b, 1)?;
    let silk = b.design.links["pin-3"].profile.members[1].clone();
    b.assign(2, &silk)?;
    assert!(!b.design.links.contains_key("pin-3"));
    let fork_draft = b.design.bytes()?;
    switch(&mut b, PARENT)?;
    assert_eq!(b.design.bytes()?, parent_draft);
    switch(&mut b, FORK)?;
    assert_eq!(b.design.bytes()?, fork_draft);
    b.lib.backup(&b.project, &backup)?;
    drop(b);
    // The staged asset, history and library must now come from the backup.
    original.close()?;
    restore(&backup, &restored)?;
    let unused = output.path().join("unrelated-library");
    let mut b = Bench::open(&restored.join("project"), &unused)?;
    assert_eq!(b.project.branch()?, FORK);
    assert_eq!(b.design.bytes()?, fork_draft);
    assert_eq!(b.lib.links()?[0].id, b.design.links["pin-1"].profile.id);
    assert!(!unused.exists());
    switch(&mut b, PARENT)?;
    assert_eq!(b.design.bytes()?, parent_draft);
    assert_eq!(b.design.plate(), 4);
    let saved = b.commit("Include staged fourth plate")?;
    assert_eq!(b.project.asset(&saved, &digest(&staged))?, staged);
    assert_eq!(b.project.resolve(TAG)?, baseline);
    assert_eq!(b.project.resolve(FORK)?, baseline);
    switch(&mut b, FORK)?;
    assert_eq!(b.design.bytes()?, fork_draft);
    assert!(b.project.asset(FORK, &digest(&staged)).is_err());
    assert_eq!(b.project.asset(FORK, &digest(RACK))?, RACK);
    Ok(())
}
