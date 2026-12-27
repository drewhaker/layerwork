use super::*;
use crate::{
    document::Source,
    review::{ImportMapping, NewBranch, Review},
};
use std::collections::BTreeSet;

fn same_source(before: &Source, after: &Source) -> bool {
    if before.url.is_empty() && after.url.is_empty() {
        return before.file_name == after.file_name;
    }
    fn github_parts(url: &str) -> Option<(&str, &str)> {
        let (repo, rest) = url
            .strip_prefix("https://github.com/")?
            .split_once("/blob/")?;
        let (version, path) = rest.split_once('/')?;
        (version.len() == 40 && version.bytes().all(|b| b.is_ascii_hexdigit()))
            .then_some((repo, path))
    }
    before.url == after.url
        || github_parts(&before.url)
            .zip(github_parts(&after.url))
            .is_some_and(|(a, b)| a == b)
}

fn color_material(design: &mut Design, rgb: &str) -> String {
    if let Some(profile) = design
        .profiles
        .values()
        .find(|p| p.color.eq_ignore_ascii_case(rgb) && p.family == "PLA")
    {
        return profile.id.clone();
    }
    let profile = Filament {
        id: Uuid::new_v4().to_string(),
        name: format!("Generic PLA · {rgb}"),
        color: rgb.to_string(),
        ..Filament::default()
    };
    let id = profile.id.clone();
    design.profiles.insert(id.clone(), profile);
    id
}

impl Bench {
    pub fn review_import(
        &self,
        plate: usize,
        path: &Path,
        scale: f64,
        mut source: Source,
        mut input: layerwork_import::Imported,
    ) -> Result<Review> {
        let mut design = self.design.clone();
        design.select(plate)?;
        let assignments = std::mem::take(&mut input.metadata.assignments);
        crate::discovery::add_metadata(&mut source, input.metadata);
        let hash = layerwork_storage::digest(&input.bytes);
        let mut warnings = input.warnings;
        source.file_name = path
            .file_name()
            .context("Missing file name")?
            .to_string_lossy()
            .into_owned();
        let is_3mf = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("3mf"));
        if is_3mf && source.version.is_empty() {
            source.version = hash.clone();
        }
        if source.file_name.to_ascii_lowercase().ends_with(".stl") {
            source.scale_mm = Some(scale);
            if scale != 1. {
                warnings.push(format!("STL scale · {scale} mm per file unit"));
            }
        }
        let mut branch = None;
        let mut destination = plate;
        if is_3mf {
            let mut previous = BTreeSet::new();
            for (id, digest) in &self.design.sources {
                if self
                    .design
                    .source(id)
                    .is_some_and(|s| same_source(s, &source))
                {
                    previous.insert(digest);
                }
            }
            if !previous.is_empty() && !previous.contains(&hash) {
                let name = format!(
                    "upstream-{}-{}",
                    &hash[..8],
                    &Uuid::new_v4().to_string()[..6]
                );
                branch = Some(NewBranch::capture(self, &name)?);
                let earlier = previous
                    .iter()
                    .map(|v| v.chars().take(8).collect::<String>())
                    .collect::<Vec<_>>()
                    .join(", ");
                design.add_plate()?;
                destination = design.plate();
                warnings.push(format!("Source changed · {earlier} → {}. Compare the incoming revision on Plate {destination} with your existing plates. Confirm to keep both versions on a new branch, or cancel.",&hash[..8]));
            }
        }
        let mut plates = vec![destination];
        let extra = assignments.iter().map(|a| a.plate).max().unwrap_or(0);
        if extra > 0 {
            ensure!(
                extra < crate::document::MAX_PLATES,
                "Too many plates in this model"
            );
            for _ in 0..extra {
                design.add_plate()?;
                plates.push(design.plate());
            }
            warnings.push(format!(
                "Source plates in order → {plates:?}. Verify each plate's origin and fit."
            ));
        }
        if assignments.iter().any(|a| a.color.is_some()) {
            warnings.push(
                "Object colors use local PLA profiles. Verify material type before printing."
                    .into(),
            );
        }
        source.warnings = warnings.clone();
        if !source.url.is_empty() || !source.author.is_empty() || !source.license.is_empty() {
            let mut details = [
                &source.url,
                &source.author,
                &source.license,
                &source.restrictions,
            ]
            .into_iter()
            .filter(|s| !s.is_empty())
            .cloned()
            .collect::<Vec<_>>();
            if !source.retrieved.is_empty() {
                details.push(format!("Retrieved {}", source.retrieved));
            }
            warnings.push(details.join(" · "));
        }
        let record = design.register_source(source.clone());
        let material = design.starter_material();
        let mut ids = BTreeSet::new();
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for (index, item) in input.parts.into_iter().enumerate() {
            let assignment = assignments.get(index);
            design.select(plates[assignment.map_or(0, |a| a.plate)])?;
            let mapped = assignment
                .and_then(|a| a.color.as_deref())
                .map_or_else(|| material.clone(), |rgb| color_material(&mut design, rgb));
            let part = mesh_part(item.mesh, item.name, mapped);
            let bounds = part.bounds().map_err(anyhow::Error::msg)?;
            for i in 0..3 {
                min[i] = min[i].min(bounds.min[i]);
                max[i] = max[i].max(bounds.max[i]);
            }
            ids.insert(part.id.clone());
            design.set_source(&part.id, Some(hash.clone()), Some(record.clone()));
            design.scene.parts.push(part);
        }
        design.select(destination)?;
        let [w, d, h] = std::array::from_fn(|i| max[i] - min[i]);
        let count = ids.len();
        ensure!(count > 0, "This file contains no printable objects");
        let parts = if count == 1 { "part" } else { "parts" };
        let title = format!(
            "Import {} · {count} {parts} · {w:.2} × {d:.2} × {h:.2} mm",
            source.file_name
        );
        let mut review = Review::new(self, title, design)?;
        review.assets.push(input.bytes);
        review.warnings = warnings;
        review.branch = branch;
        review.import = is_3mf.then_some(ImportMapping { parts: ids, source });
        Ok(review)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use layerwork_import::{Assignment, Imported, ImportedPart, Metadata};

    fn fixture(rev: u8) -> Imported {
        let mesh = import_stl(
            include_bytes!("../../../../fixtures/gallery/jar-bracket.stl"),
            1.,
        )
        .unwrap();
        Imported {
            bytes: vec![rev; 10],
            metadata: Metadata {
                printer: "Original XL".into(),
                process: "Detail".into(),
                filament: "PLA".into(),
                designer: "Designer".into(),
                license: "CC BY".into(),
                origin: "https://www.thingiverse.com/thing:321".into(),
                version: rev.to_string(),
                assignments: vec![
                    Assignment {
                        plate: 0,
                        color: Some("#123456".into()),
                    },
                    Assignment {
                        plate: 1,
                        color: None,
                    },
                ],
            },
            parts: vec![
                ImportedPart {
                    name: "Left".into(),
                    mesh: mesh.clone(),
                },
                ImportedPart {
                    name: "Right".into(),
                    mesh,
                },
            ],
            warnings: vec![],
        }
    }

    #[test]
    fn review_override_cancel_repeat_and_changed_source_forks_with_local_edit() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut bench = Bench::create(&dir.path().join("Fixture"), false, dir.path())?;
        let original = bench.project.branch()?;
        let proposal = |bench: &Bench, rev| {
            bench.review_import(
                1,
                Path::new("assembly.3mf"),
                1.,
                Source::default(),
                fixture(rev),
            )
        };
        let mut canceled = proposal(&bench, 1)?;
        assert_eq!(canceled.next.count(), 2);
        let left = &canceled.next.scene.parts[0];
        assert_eq!(canceled.next.profiles[&left.material].color, "#123456");
        assert_eq!(
            canceled.next.source(&left.id).unwrap().printer,
            "Original XL"
        );
        assert_eq!(
            canceled.next.plates().nth(1).unwrap().parts[0].name,
            "Right"
        );
        canceled.next.scene.printer = Printer::A1Mini;
        drop(canceled);
        assert!(bench.project.draft()?.is_none());
        assert_eq!(bench.design.count(), 1);
        let mut accepted = proposal(&bench, 1)?;
        accepted.next.scene.printer = Printer::A1Mini;
        bench.accept(accepted)?;
        let checkpoint = bench.commit("Initial")?;
        assert_eq!(
            bench
                .project
                .asset(&checkpoint, &layerwork_storage::digest(&[1; 10]))?,
            vec![1; 10]
        );
        let mut edited = bench.design.clone();
        edited.scene.parts[0].name = "Local edit".into();
        bench.draft(edited)?;
        let moved = proposal(&bench, 2)?;
        assert!(moved.branch.is_some());
        drop(moved);
        assert_eq!(bench.project.branch()?, original);
        assert_eq!(bench.project.head()?, checkpoint);
        bench.accept(proposal(&bench, 2)?)?;
        assert_ne!(bench.project.branch()?, original);
        assert_eq!(bench.design.count(), 4);
        let updated = bench.commit("New version")?;
        for version in [1, 2] {
            let bytes = vec![version; 10];
            assert_eq!(
                bench
                    .project
                    .asset(&updated, &layerwork_storage::digest(&bytes))?,
                bytes
            );
        }
        bench.switch_branch(&original)?;
        assert_eq!(bench.design.count(), 2);
        assert_eq!(bench.design.scene.printer, Printer::A1Mini);
        assert_eq!(bench.design.scene.parts[0].name, "Local edit");
        Ok(())
    }
}
