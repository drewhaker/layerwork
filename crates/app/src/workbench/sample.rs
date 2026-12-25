//! Extend the desktop example without changing the CLI's single-pin demo or
//! the control checkpoint used by people starting a new fit test.
use super::*;

impl Bench {
    pub(crate) fn finish_spice_sample(&mut self) -> Result<()> {
        let mut next = self.design.clone();
        next.pin_variants("pin-3")?;
        let clips = Design::read_supported(&self.project.scene("end-clips")?)?;
        next.add_plate()?;
        next.scene = clips.scene;
        next.select(1)?;
        self.draft(next)?;
        self.commit("Five pin sizes")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
