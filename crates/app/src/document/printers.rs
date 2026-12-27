//! Physical machines have independent identities. A design copies the selected
//! machine's settings, so retiring or changing a library entry cannot change it.
use super::*;
use layerwork_domain::Brand;
use layerwork_studio::Slicer;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Feed {
    Single,
    AmsLite,
    Ams,
    Mmu3,
    Tools2,
    Tools5,
}

impl Feed {
    pub fn inputs(self) -> u8 {
        match self {
            Self::Single => 1,
            Self::Ams | Self::AmsLite => 4,
            Self::Tools2 => 2,
            Self::Tools5 | Self::Mmu3 => 5,
        }
    }

    pub fn options(model: Printer) -> &'static [Self] {
        use Feed::*;
        match model {
            Printer::A1 | Printer::A1Mini => &[Single, AmsLite],
            Printer::PrusaMk4SMmu3 => &[Mmu3],
            Printer::PrusaXl2 => &[Tools2],
            Printer::PrusaXl5 => &[Tools5],
            p if p.brand() == Brand::BambuLab => &[Single, Ams],
            _ => &[Single],
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Single => "Single spool",
            Self::AmsLite => "AMS Lite · 4 inputs",
            Self::Ams => "AMS · 4 inputs",
            Self::Mmu3 => "MMU3 · 5 inputs",
            Self::Tools2 => "2 tools",
            Self::Tools5 => "5 tools",
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Instance {
    pub id: String,
    pub name: String,
    pub model: Printer,
    pub hardware: Hardware,
    pub feed: Feed,
    pub rectangular_volume_mm: [f64; 3],
    pub excluded_corner_mm: Option<[f64; 2]>,
    pub slicers: Vec<String>,
}

impl Instance {
    pub fn new(model: Printer, hardware: Hardware) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: format!("{} {}", model.brand().label(), model.studio_name()),
            model,
            hardware,
            feed: Feed::options(model)[0],
            rectangular_volume_mm: model.volume_mm(),
            excluded_corner_mm: model.excluded_corner_mm(),
            slicers: vec![Slicer::for_printer(model).name().to_owned()],
        }
    }

    pub fn duplicate(&self) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: format!("{} copy", self.name),
            ..self.clone()
        }
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            uuid::Uuid::parse_str(&self.id).is_ok(),
            "Invalid printer ID"
        );
        ensure!(
            !self.name.trim().is_empty()
                && self.name.chars().count() <= 80
                && !self.name.chars().any(char::is_control),
            "Use 1–80 printable characters for the printer name"
        );
        ensure!(
            self.model.supports_nozzle(self.hardware.nozzle)
                && self.hardware.surface.supports(self.model)
                && Feed::options(self.model).contains(&self.feed),
            "Check nozzle, surface and material system for this printer"
        );
        ensure!(
            self.rectangular_volume_mm == self.model.volume_mm()
                && self.excluded_corner_mm == self.model.excluded_corner_mm(),
            "The printer envelope differs from its supported profile"
        );
        ensure!(
            self.slicers
                .iter()
                .any(|s| s == Slicer::for_printer(self.model).name()),
            "The printer needs its native slicer profile"
        );
        Ok(())
    }
}

#[derive(Default, Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Library {
    pub entries: BTreeMap<String, Instance>,
    pub preferred: Option<String>,
    pub retired: BTreeSet<String>,
}

impl Library {
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.retired.is_empty() && self.preferred.is_none()
    }

    pub fn active(&self, id: &str) -> Option<&Instance> {
        self.entries.get(id).filter(|_| !self.retired.contains(id))
    }
    pub fn default_for(&self, model: Printer) -> Option<&Instance> {
        self.active(self.preferred.as_ref()?)
            .filter(|m| m.model == model)
    }
    pub fn retire(&mut self, id: &str) {
        if self.preferred.as_deref() == Some(id) {
            self.preferred = None;
        }
        self.retired.insert(id.into());
    }
    pub fn put(&mut self, instance: Instance) -> Result<()> {
        instance.validate()?;
        ensure!(
            !self.retired.contains(&instance.id),
            "This printer is retired"
        );
        ensure!(
            !self.entries.values().any(|m| m.id != instance.id
                && !self.retired.contains(&m.id)
                && m.name.trim().to_lowercase() == instance.name.trim().to_lowercase()),
            "Give this printer a distinct name"
        );
        self.entries.insert(instance.id.clone(), instance);
        Ok(())
    }
    pub fn validate(&self) -> Result<()> {
        for (id, instance) in &self.entries {
            ensure!(*id == instance.id, "Inconsistent printer ID");
            instance.validate()?;
        }
        if let Some(id) = &self.preferred {
            ensure!(
                self.active(id).is_some(),
                "The default printer is unavailable"
            );
        }
        Ok(())
    }
}

impl Design {
    pub fn select_instance(&mut self, instance: Instance) -> Result<()> {
        instance.validate()?;
        let model = instance.model;
        *self.hardware.get_mut(model) = instance.hardware;
        self.scene.printer = model;
        for plate in &mut self.other_plates {
            plate.printer = model;
        }
        self.instances.insert(model, instance);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use layerwork_domain::Nozzle;
    #[test]
    fn switch_instances_without_changing_geometry_or_history() -> Result<()> {
        let a = Instance::new(Printer::A1, Hardware::default());
        let mut b = a.duplicate();
        b.hardware.nozzle = Nozzle::Mm06;
        b.feed = Feed::AmsLite;
        let c = Instance::new(Printer::PrusaMk4S, Hardware::default());
        let mut library = Library::default();
        for m in [&a, &b, &c] {
            library.put(m.clone())?;
        }
        library.preferred = Some(b.id.clone());
        library.validate()?;
        let mut d = Design::new(Scene::pins());
        let original = d.scene.parts.clone();
        d.select_instance(a.clone())?;
        let checkpoint = d.bytes()?;
        d.select_instance(library.default_for(Printer::A1).unwrap().clone())?;
        assert_eq!(d.hardware.a1.nozzle, Nozzle::Mm06);
        assert_eq!(d.scene.parts, original);
        d.select_instance(c)?;
        assert_eq!(d.scene.printer.volume_mm(), [250., 210., 220.]);
        assert_eq!(d.scene.parts, original);
        library.retire(&a.id);
        library.retire(&b.id);
        assert!(library.preferred.is_none());
        assert!(library.active(&a.id).is_none());
        let previous = Design::read_supported(&checkpoint)?;
        assert_eq!(previous.instances[&Printer::A1], a);
        assert_eq!(previous.hardware.a1.nozzle, Nozzle::Mm04);
        assert_eq!(previous.bytes()?, checkpoint);
        Ok(())
    }
}
