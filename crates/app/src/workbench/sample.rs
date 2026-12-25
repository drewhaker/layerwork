//! Extend the desktop example without changing the CLI's single-pin demo or
//! the control checkpoint used by people starting a new fit test.
use super::*;
use crate::materials::{example_filaments, Inlay, Link, Process};
mod end_clip;

const BODY: &str = "spice-example-lagoon-v1";
const INSERT: &str = "spice-example-honey-v1";

/// Only these project-local samples have demonstration tray numbers.
pub(crate) fn slot(id: &str) -> Option<u8> {
    match id {
        BODY => Some(1),
        INSERT => Some(3),
        _ => None,
    }
}

impl Bench {
    pub(crate) fn finish_spice_sample(&mut self) -> Result<()> {
        let mut next = self.design.clone();
        next.pin_variants("pin-3")?;
        let clips = Design::read_supported(&self.project.scene("end-clips")?)?;
        next.add_plate()?;
        next.scene = clips.scene;
        end_clip::arrange(&mut next.scene);
        next.select(1)?;
        self.draft(next)?;
        self.commit("Five pin sizes")?;

        let mut next = self.design.clone();
        let mut process = Process {
            id: "spice-example-016-v1".into(),
            name: "Spice rack example · 0.16 mm".into(),
            ..Default::default()
        };
        process.settings.layer_height_mm = 0.16;
        next.use_process(process.clone())?;
        for (mut profile, id) in example_filaments().into_iter().zip([BODY, INSERT]) {
            profile.id = id.into();
            next.profiles.insert(profile.id.clone(), profile);
        }
        let link = Link {
            id: "spice-example-inlay-v1".into(),
            members: [BODY.into(), INSERT.into()],
            process,
            confirmed: true,
            rationale: "Example only · 55 °C common bed and 40 mm/s outer wall. Test your own spools before printing.".into(),
            printer: next.scene.printer,
            ..Link::default()
        };
        let positions = [(40., 30.), (66., 30.), (92., 30.), (53., 62.), (79., 62.)];
        for (i, (pin, (x, y))) in next.scene.parts.iter_mut().zip(positions).enumerate() {
            pin.placement.xyz = [x, y, 0.];
            pin.placement.rotation_deg = 70.;
            pin.material = BODY.into();
            next.links.insert(
                pin.id.clone(),
                Inlay {
                    profile: link.clone(),
                    number: Some(i as u8 + 1),
                },
            );
        }
        next.select(2)?;
        for clip in &mut next.scene.parts {
            clip.material = BODY.into();
        }
        next.select(1)?;
        self.draft(next)?;
        self.commit("Add number inlays")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::materials::InlayEdit;

    #[test]
    fn sample_marks_can_be_rearranged_or_removed_without_library_materials() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut b = Bench::create(&root.path().join("Example"), true, root.path())?;
        b.finish_spice_sample()?;
        let initial = b.design.bytes()?;
        b.accept(b.inlay_preview("pin-3", InlayEdit::Shape(None))?)?;
        assert_eq!(b.design.links["pin-3"].number, None);
        b.accept(b.inlay_preview("pin-1", InlayEdit::Shape(Some(5)))?)?;
        assert_eq!(b.design.links["pin-1"].number, Some(5));
        b.accept(b.inlay_preview("pin-2", InlayEdit::NumberPlate)?)?;
        assert_eq!(b.design.bytes()?, initial);
        b.accept(b.inlay_preview("pin-3", InlayEdit::Remove)?)?;
        assert!(!b.design.links.contains_key("pin-3"));
        assert_eq!(b.design.scene.parts[2].material, BODY);
        b.undo()?;
        assert_eq!(b.design.bytes()?, initial);
        Ok(())
    }

    #[test]
    fn spice_sample_keeps_a_single_control_and_all_six_end_clips() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut b = Bench::create(&root.path().join("Spice rack"), true, root.path())?;
        let control = b.project.scene("HEAD")?;
        assert_eq!(b.design.scene.parts.len(), 1);
        let clips = b.project.scene("end-clips")?;
        b.finish_spice_sample()?;
        assert_eq!(b.project.scene("v2-baseline")?, control);
        assert_eq!(b.project.scene("end-clips")?, clips);
        assert!(b.project.draft()?.is_none());
        assert_eq!(b.design.nonempty_plates(), [1, 2]);
        assert_eq!(b.design.plate(), 1);
        assert_eq!(b.design.scene.parts.len(), 5);
        assert!(b.design.fit().errors.is_empty());
        let mut plate = b.design.clone();
        plate.select(2)?;
        assert_eq!(plate.scene.parts.len(), 6);
        assert!(plate.fit().errors.is_empty());
        Ok(())
    }

    #[test]
    fn exporting_the_example_does_not_create_stock_or_replace_a_tray_plan() -> Result<()> {
        let root = tempfile::tempdir()?;
        let mut b = Bench::create(&root.path().join("Example"), true, root.path())?;
        let single = BTreeMap::from([(Filament::default().id, Some(4))]);
        b.export("HEAD", 1, None, &single, root.path())?;
        let previous = b.lib.slot_plan("A1")?;
        let profiles = b.lib.profiles()?;
        b.finish_spice_sample()?;
        let plan = BTreeMap::from([(BODY.into(), slot(BODY)), (INSERT.into(), slot(INSERT))]);
        let a = b.export_plates("HEAD", &[1, 2], None, &plan, root.path())?;
        let receipt = b
            .lib
            .exports(b.project.id())?
            .into_iter()
            .find(|r| r.id == a.id)
            .unwrap();
        let receipt: serde_json::Value = serde_json::from_slice(&receipt.manifest)?;
        let plates = &receipt["studio"]["plates"];
        assert_eq!(plates[0]["groups"].as_array().unwrap().len(), 5);
        assert_eq!(plates[1]["material_indices"], serde_json::json!([1]));
        for n in 1..=5 {
            assert_eq!(
                receipt["plate_reviews"][0]["number_inlays"][format!("pin-{n}")],
                n
            );
        }
        assert_eq!(b.reproduce(&a.id, root.path())?.digest, a.digest);
        assert_eq!(b.lib.profiles()?, profiles);
        assert!(b.lib.links()?.is_empty());
        assert_eq!(b.lib.slot_plan("A1")?, previous);
        Ok(())
    }
}
