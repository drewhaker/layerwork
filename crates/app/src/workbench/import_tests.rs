use super::*;
use layerwork_domain::MAX_PROJECT_TRIANGLES;
use layerwork_import::{Imported, ImportedPart};

#[test]
fn new_and_legacy_imports_keep_their_project_material_without_seeding_spools() -> Result<()> {
    for legacy in [false, true] {
        let dir = tempfile::tempdir()?;
        let project = dir.path().join("Bench");
        let mut bench = Bench::create(&project, false, dir.path())?;
        assert!(bench.lib.profile_records()?.is_empty());
        assert!(!bench.design.bytes()?.windows(8).any(|s| s == b"example-"));
        let starter = if legacy {
            let f = Filament::legacy_placeholder();
            let mut d = bench.design.clone();
            d.schema = 7;
            d.profiles = BTreeMap::from([(f.id.clone(), f.clone())]);
            bench.project.commit(&d.bytes()?, "Legacy project")?;
            bench.reload()?;
            f
        } else {
            Filament::default()
        };
        let file = dir.path().join("Holder.stl");
        fs::write(
            &file,
            include_bytes!("../../../../fixtures/gallery/snap-in-holder.stl"),
        )?;
        bench.accept(bench.import_preview(
            &file,
            1.,
            Default::default(),
            &Default::default(),
        )?)?;
        bench.commit("Imported model")?;
        drop(bench);
        let reopened = Bench::open(&project, dir.path())?;
        assert!(reopened.lib.profile_records()?.is_empty());
        assert_eq!(
            reopened.design.used(),
            std::collections::BTreeSet::from([starter.id.clone()])
        );
        assert_eq!(reopened.design.profiles[&starter.id], starter);
    }
    Ok(())
}

#[test]
fn plates_share_a_triangle_budget_before_any_import_assets_are_queued() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let project = dir.path().join("assembly");
    let mut bench = Bench::create(&project, false, dir.path())?;
    let mesh = |count| Mesh {
        vertices: vec![[1., 1., 0.], [2., 1., 0.], [1., 2., 1.]],
        triangles: vec![[0, 1, 2]; count],
    };
    let half = MAX_PROJECT_TRIANGLES / 2;
    bench.design.scene.parts.push(mesh_part(
        mesh(half),
        "First".into(),
        Filament::default().id,
    ));
    bench.design.add_plate()?;
    let first_head = bench.project.head()?;
    let input = Imported {
        parts: vec![ImportedPart {
            name: "Second".into(),
            mesh: mesh(half + 1),
        }],
        bytes: vec![1, 2, 3],
        warnings: vec![],
        metadata: Default::default(),
    };
    let err = bench
        .review_import(2, Path::new("second.stl"), 1., Default::default(), input)
        .err()
        .context("Cross-plate overrun accepted")?;
    assert!(err
        .to_string()
        .contains("1,000,000 triangles across all plates"));
    assert!(bench.design.scene.parts.is_empty());
    assert_eq!(bench.design.plates().next().unwrap().parts.len(), 1);
    assert_eq!(bench.project.head()?, first_head);
    assert!(bench.project.draft()?.is_none());
    assert!(!project.join(".git/layerwork/imports").exists());
    Ok(())
}

// Binary STL of a closed fluted sleeve. Its source, project JSON and 3MF
// geometry exceed the old file, XML byte and DOM element budgets.
const SEGMENTS: usize = 768;
const ROWS: usize = 289;
const FACES: usize = SEGMENTS * (ROWS + 1) * 4;

fn sleeve() -> Vec<u8> {
    let ring = |j: usize, outer: bool| {
        let z = j as f64 * 56. / ROWS as f64;
        (0..SEGMENTS)
            .map(|i| {
                let a = i as f64 * std::f64::consts::TAU / SEGMENTS as f64;
                let r = if outer {
                    22. + 2. * (6. * a + z * 0.035).cos() + 0.48 * (36. * a + z * 0.18).sin()
                } else {
                    15. + 0.2 * (8. * a + z * 0.03).sin()
                };
                [100. + r * a.cos(), 100. + r * a.sin(), z].map(|x| x as f32)
            })
            .collect::<Vec<_>>()
    };
    let mut bytes = Vec::with_capacity(84 + FACES * 50);
    bytes.extend([0; 80]);
    bytes.extend((FACES as u32).to_le_bytes());
    let mut quad = |a: [f32; 3], b, c, d| {
        for points in [[a, b, c], [a, c, d]] {
            bytes.extend([0; 12]);
            for value in points.into_iter().flatten() {
                bytes.extend(value.to_le_bytes());
            }
            bytes.extend([0; 2]);
        }
    };
    let mut outside = ring(0, true);
    let mut inside = ring(0, false);
    for j in 0..=ROWS {
        let top = ring(j, true);
        let bore = ring(j, false);
        for i in 0..SEGMENTS {
            let n = (i + 1) % SEGMENTS;
            if j == 0 {
                quad(outside[n], outside[i], inside[i], inside[n]);
            } else {
                quad(outside[i], outside[n], top[n], top[i]);
                quad(inside[n], inside[i], bore[i], bore[n]);
            }
            if j == ROWS {
                quad(top[i], top[n], bore[n], bore[i]);
            }
        }
        outside = top;
        inside = bore;
    }
    bytes
}

#[test]
#[ignore = "large full-resolution fixture, run in release mode"]
fn dense_sleeve_survives_draft_reopen_commit_export_and_reimport() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("sleeve.stl");
    let project = dir.path().join("design");
    let data = dir.path().join("data");
    fs::write(&path, sleeve())?;
    let mut bench = Bench::create(&project, false, &data)?;
    let preview = bench.import_preview(&path, 1., Default::default(), &Default::default())?;
    let expected = preview.next.scene.parts[0].mesh().unwrap();
    assert_eq!(expected.triangles.len(), FACES);
    assert!(bench.project.draft()?.is_none());
    bench.accept(preview)?;
    drop(bench);

    let mut bench = Bench::open(&project, &data)?;
    assert!(bench.design.scene.parts[0].mesh().unwrap() == expected);
    let rev = bench.commit("Keep all sleeve faces")?;
    let original = fs::read(&path)?;
    assert!(
        bench
            .project
            .asset(&rev, &layerwork_storage::digest(&original))?
            == original
    );
    drop(bench);
    let bench = Bench::open(&project, &data)?;
    assert!(bench.design.scene.parts[0].mesh().unwrap() == expected);
    let slots = bench
        .design
        .used()
        .into_iter()
        .map(|id| (id, None))
        .collect();
    let export = bench.export(&rev, 1, None, &slots, &dir.path().join("output"))?;
    let restored = layerwork_import::read(&export.path, 1.)?;
    assert_eq!(restored.parts.len(), 1);
    assert!(restored.parts[0].mesh == expected);
    Ok(())
}
