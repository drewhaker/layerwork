use super::*;
use std::collections::BTreeSet;

impl Bench {
    pub fn write_native(
        &self,
        rev: &str,
        numbers: &[usize],
        target: Option<studio::Slicer>,
        dir: &Path,
        mode: ExportMode<'_>,
    ) -> Result<Exported> {
        self.writable()?;
        mode.check()?;
        let revision = self.project.resolve(rev)?;
        let source = self.project.scene(&revision)?;
        let mut d = Design::read_supported(&source)?;
        let mut plates = vec![];
        let mut seen = BTreeSet::new();
        for &number in numbers {
            mode.check()?;
            d.select(number)?;
            ensure!(
                seen.insert(number) && !d.scene.parts.is_empty(),
                "Select distinct, populated plates"
            );
            if let Some(adapter) = target {
                let cap = adapter
                    .capabilities(d.scene.printer)
                    .context("Incompatible slicer")?;
                ensure!(
                    adapter.portable()
                        && numbers.len() <= cap.max_plates
                        && d.used().len() <= cap.max_materials,
                    "Choose one nonempty plate with at most {} colors",
                    cap.max_materials
                );
            }
            let mut materials = vec![];
            let mut filaments = vec![];
            for id in d.material_order(&d.scene) {
                let profile = d.profiles.get(&id).context("Missing material revision")?;
                profile.check()?;
                materials.push(studio::Material {
                    revision: id,
                    name: profile.name.clone(),
                    family: profile.family.clone(),
                    color: profile.color.clone(),
                    nozzle_c: profile.nozzle_c,
                    bed_c: profile.bed_c,
                    slot: None,
                });
                filaments.push(profile.properties().tuning);
            }
            let mut resolved = crate::handoff::Handoff {
                materials,
                settings: Some(studio::ExportSettings {
                    hardware: d.hardware.get(d.scene.printer),
                    filaments,
                    process: d.effective_process().settings,
                    groups: vec![],
                }),
                warnings: vec![],
            };
            let plate = d.studio_plate(self.project.id(), &revision, &mut resolved)?;
            let mut attribution = vec![];
            for part in &d.scene.parts {
                if let Some(origin) = d.source(&part.id) {
                    attribution.push(serde_json::json!({"part":part.id,"author":origin.author,"license":origin.license,"url":origin.url,"restrictions":origin.restrictions,"retrieved":origin.retrieved}));
                }
            }
            plates.push(studio::NativePlate {
                number,
                plate,
                attribution: serde_json::Value::Array(attribution),
            });
        }
        mode.check()?;
        let mut receipt = None;
        let artifact = studio::write_native(dir, &plates, |a| {
            if let ExportMode::Replay { digest, .. } = mode {
                ensure!(a.sha256 == digest, "3MF differs from its receipt");
            }
            let manifest = serde_json::to_vec(
                &serde_json::json!({"studio":a.manifest,"native":true,"portable_target":target,"plates":numbers,"design_sha256":layerwork_storage::digest(&source)}),
            )?;
            let id = a.manifest["export_id"]
                .as_str()
                .context("Missing export identifier")?
                .to_owned();
            if let ExportMode::Interactive(gate) = mode {
                gate.begin_publication()?;
            }
            self.lib
                .begin_export(&self.project, &id, &revision, &a.path, &a.sha256, &manifest)?;
            receipt = Some((id, manifest));
            Ok(())
        })?;
        let (id, manifest) = receipt.context("Missing native 3MF receipt")?;
        self.lib.record_export(
            &id,
            self.project.id(),
            &revision,
            &artifact.path,
            &artifact.sha256,
            &manifest,
        )?;
        Ok(Exported {
            id,
            path: artifact.path,
            digest: artifact.sha256,
            warnings: vec![],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_exports_ignore_printer_bounds_and_replay_selected_plates() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut b = Bench::create(&dir.path().join("test"), true, dir.path())?;
        b.pins()?;
        let mut d = b.design.clone();
        d.add_plate()?;
        d.select(1)?;
        d.move_part("pin-1", 2)?;
        d.scene.parts[0].placement.xyz[0] = 270.;
        assert!(!d.fit().errors.is_empty());
        b.draft(d)?;
        b.commit("Two plates")?;
        let native = b.write_native("HEAD", &[2, 1], None, dir.path(), ExportMode::Fresh)?;
        let replay = b.reproduce(&native.id, dir.path())?;
        assert_eq!(native.digest, replay.digest);
        assert!(b
            .write_native("HEAD", &[1, 1], None, dir.path(), ExportMode::Fresh)
            .is_err());
        Ok(())
    }
}
