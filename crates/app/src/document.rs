//! A revision owns every plate. Only the selected plate is sent to Studio.
use crate::workbench::Filament;
use anyhow::{ensure, Context, Result};
use layerwork_domain::Scene;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const SCHEMA: u32 = 3;
pub const MAX_PLATES: usize = 64;

#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Source {
    pub file_name: String,
    pub scale_mm: Option<f64>,
    pub warnings: Vec<String>,
    pub author: String,
    pub license: String,
    pub url: String,
    pub retrieved: String,
    pub restrictions: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Design {
    pub schema: u32,
    // Keep the 0.1 scene as the active plate. Others are stored in plate order.
    pub scene: Scene,
    #[serde(default)]
    other_plates: Vec<Scene>,
    #[serde(default)]
    active: usize,
    pub profiles: BTreeMap<String, Filament>,
    pub sources: BTreeMap<String, String>,
    #[serde(default)]
    pub origins: BTreeMap<String, Source>,
    #[serde(default)]
    pub process: Option<crate::materials::Process>,
    #[serde(default)]
    pub links: BTreeMap<String, crate::materials::Link>,
    pub wall_speed: f64,
    #[serde(default)]
    pub clearance: layerwork_domain::FitOptions,
}

impl Design {
    pub fn new(mut scene: Scene) -> Self {
        let filament = Filament::default();
        for part in &mut scene.parts {
            part.material = filament.id.clone();
        }
        Self {
            schema: SCHEMA,
            scene,
            other_plates: vec![],
            active: 0,
            profiles: BTreeMap::from([(filament.id.clone(), filament)]),
            sources: BTreeMap::new(),
            origins: BTreeMap::new(),
            process: None,
            links: BTreeMap::new(),
            wall_speed: 40.0,
            clearance: Default::default(),
        }
    }

    pub fn read(bytes: &[u8]) -> Result<Self> {
        let mut design: Self = serde_json::from_slice(bytes)?;
        ensure!(design.schema > 0, "Invalid design schema");
        // Upgrading the in-memory representation never rewrites the checkpoint.
        if design.schema < SCHEMA {
            design.schema = SCHEMA;
        }
        design.validate()?;
        Ok(design)
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.active < self.count() && self.count() <= MAX_PLATES,
            "Invalid plate index"
        );
        if let Some(process) = &self.process {
            process.validate()?;
        }
        let mut ids = BTreeSet::new();
        let mut triangles = 0usize;
        for scene in self.plates() {
            ensure!(scene.parts.len() <= 512, "Too many parts on one plate");
            for part in &scene.parts {
                ensure!(
                    !part.id.is_empty() && ids.insert(&part.id),
                    "Duplicate or missing part ID for {}",
                    part.name
                );
                ensure!(
                    self.profiles.contains_key(&part.material),
                    "Missing material for {}",
                    part.name
                );
                if let Some(link) = self.links.get(&part.id) {
                    ensure!(
                        matches!(part.shape, layerwork_domain::Shape::Pin(_))
                            && part.material == link.members[0],
                        "Assign a single material before changing the pin into another shape"
                    );
                    link.validate(&self.profiles)?;
                }
                triangles += part.mesh().map_err(anyhow::Error::msg)?.triangles.len();
                ensure!(
                    triangles <= 1_000_000,
                    "The project exceeds one million triangles"
                );
            }
        }
        ensure!(
            self.links.keys().all(|id| ids.contains(id)),
            "Missing linked pin"
        );
        Ok(())
    }

    pub fn bytes(&self) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(self)?)
    }

    pub fn fit(&self) -> layerwork_domain::Fit {
        self.scene
            .fit_with(&self.effective_clearance(&self.clearance))
    }
    pub fn effective_clearance(
        &self,
        base: &layerwork_domain::FitOptions,
    ) -> layerwork_domain::FitOptions {
        let mut areas = base.clone();
        if self
            .process
            .as_ref()
            .is_some_and(|p| p.settings.prime_tower)
        {
            let edge = self.scene.printer.limit_mm();
            areas.reserved.push(([0., edge - 64.], [64., edge]));
        }
        areas
    }
    pub fn pin_variants(&mut self, id: &str) -> Result<()> {
        let original = self
            .scene
            .parts
            .iter()
            .find(|p| p.id == id && matches!(p.shape, layerwork_domain::Shape::Pin(_)))
            .context("Choose an editable pin")?;
        let mut source = self.scene.clone();
        source.parts = vec![original.clone()];
        let template =
            layerwork_domain::Proposal::pin_plate(&source).map_err(anyhow::Error::msg)?;
        let link = self.links.get(id).cloned();
        let asset = self.sources.get(id).cloned();
        for part in &self.scene.parts {
            self.links.remove(&part.id);
        }
        let mut after = template.preview().clone();
        for part in &mut after.parts {
            if self
                .other_plates
                .iter()
                .flat_map(|s| &s.parts)
                .any(|p| p.id == part.id)
            {
                part.id = uuid::Uuid::new_v4().to_string();
            }
            if let Some(l) = &link {
                self.links.insert(part.id.clone(), l.clone());
            }
            if let Some(hash) = &asset {
                self.sources.insert(part.id.clone(), hash.clone());
            }
        }
        self.scene = after;
        Ok(())
    }

    pub fn used(&self) -> BTreeSet<String> {
        self.scene
            .parts
            .iter()
            .map(|p| p.material.clone())
            .chain(self.active_links().map(|l| l.members[1].clone()))
            .collect()
    }

    pub fn count(&self) -> usize {
        self.other_plates.len() + 1
    }
    pub fn plate(&self) -> usize {
        self.active + 1
    }

    pub fn plates(&self) -> impl Iterator<Item = &Scene> {
        self.other_plates[..self.active]
            .iter()
            .chain(std::iter::once(&self.scene))
            .chain(&self.other_plates[self.active..])
    }

    pub fn select(&mut self, number: usize) -> Result<()> {
        ensure!(
            (1..=self.count()).contains(&number),
            "Select a plate from 1 to {}",
            self.count()
        );
        let new_index = number - 1;
        if new_index != self.active {
            let index = if new_index > self.active {
                new_index - 1
            } else {
                new_index
            };
            let next = self.other_plates.remove(index);
            let old = std::mem::replace(&mut self.scene, next);
            let old_position = self.active - usize::from(new_index < self.active);
            self.other_plates.insert(old_position, old);
            self.active = new_index;
        }
        Ok(())
    }

    pub fn arrange(
        &mut self,
        spacing_mm: f64,
        clearance: layerwork_domain::FitOptions,
    ) -> Result<()> {
        let mut input = self.scene.clone();
        input.spacing_mm = spacing_mm;
        let mut plates = input
            .pack_plates(&self.effective_clearance(&clearance))
            .map_err(anyhow::Error::msg)?
            .into_iter();
        ensure!(
            self.other_plates.len() + plates.len() <= MAX_PLATES,
            "More than {MAX_PLATES} plates needed"
        );
        self.scene = plates.next().context("Arrange at least one part")?;
        self.other_plates.extend(plates);
        self.clearance = clearance;
        Ok(())
    }

    pub fn apply_edit(&mut self, edit: layerwork_domain::Edit) -> Result<()> {
        use layerwork_domain::{Edit, Proposal};
        let inherit = match &edit {
            Edit::Duplicate { id, new_id, .. } | Edit::Split { id, new_id, .. } => self
                .sources
                .get(id)
                .cloned()
                .map(|hash| (new_id.clone(), hash)),
            _ => None,
        };
        let cloned_link = match &edit {
            Edit::Duplicate { id, new_id, .. } => {
                self.links.get(id).cloned().map(|l| (new_id.clone(), l))
            }
            _ => None,
        };
        let removed = match &edit {
            Edit::Assign { id, .. } | Edit::Remove { id } => Some(id.clone()),
            _ => None,
        };
        Proposal::edit_with(
            &self.scene,
            edit,
            &self.effective_clearance(&self.clearance),
        )
        .map_err(anyhow::Error::msg)?
        .apply(&mut self.scene)
        .map_err(anyhow::Error::msg)?;
        if let Some(id) = removed {
            self.links.remove(&id);
        }
        if let Some((id, link)) = cloned_link {
            self.links.insert(id, link);
        }
        if let Some((id, hash)) = inherit {
            self.sources.insert(id, hash);
        }
        Ok(())
    }

    pub fn add_plate(&mut self) -> Result<()> {
        ensure!(
            self.count() < MAX_PLATES,
            "Use up to {MAX_PLATES} plates per project"
        );
        self.other_plates.push(Scene {
            printer: self.scene.printer,
            spacing_mm: self.scene.spacing_mm,
            parts: vec![],
        });
        self.select(self.count())
    }

    pub fn move_part(&mut self, id: &str, target: usize) -> Result<()> {
        ensure!(
            self.plate() != target && (1..=self.count()).contains(&target),
            "Choose another plate"
        );
        let pos = self
            .scene
            .parts
            .iter()
            .position(|p| p.id == id)
            .context("Select a part")?;
        let part = self.scene.parts.remove(pos);
        self.select(target)?;
        self.scene.parts.push(part);
        Ok(())
    }

    pub fn remove_empty(&mut self) -> Result<()> {
        ensure!(
            self.count() > 1 && self.scene.parts.is_empty(),
            "Only an empty extra plate can be removed"
        );
        self.active = self.active.min(self.other_plates.len() - 1);
        self.scene = self.other_plates.remove(self.active);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selecting_a_plate_preserves_order_and_stable_ids() -> Result<()> {
        let mut d = Design::new(Scene::pins());
        let original = d.scene.clone();
        d.add_plate()?;
        d.add_plate()?;
        d.select(1)?;
        d.move_part("pin-1", 2)?;
        assert_eq!(d.plate(), 2);
        let mut d = Design::read(&d.bytes()?)?;
        assert_eq!(
            d.plates().map(|s| s.parts.len()).collect::<Vec<_>>(),
            [4, 1, 0]
        );
        assert_eq!(d.scene.parts[0], original.parts[0]);
        d.select(3)?;
        d.remove_empty()?;
        assert_eq!(d.plate(), 2);
        assert!(d.select(0).is_err());
        Ok(())
    }
}
