//! Original, millimetre-scale examples bundled with Layerwork.
use super::{mesh_part, Bench, Design, Filament};
use crate::{document::Source, review::Review, viewport::Object};
use anyhow::{ensure, Context, Result};
use layerwork_domain::{import_stl, Mesh, Part, Scene};
use layerwork_storage::digest;

#[derive(Clone, Copy)]
pub struct Model {
    pub name: &'static str,
    pub color: &'static str,
    shade: &'static str,
    file: &'static str,
    bytes: &'static [u8],
}

macro_rules! model {
    ($name:literal, $shade:literal, $color:literal, $file:literal) => {
        Model {
            name: $name,
            color: $color,
            shade: $shade,
            file: $file,
            bytes: include_bytes!(concat!("../../../../fixtures/gallery/", $file)),
        }
    };
}

pub const MODELS: &[Model] = &[
    model!(
        "Spice jar clip",
        "Tangerine",
        "#FF880F",
        "spice-jar-clip.stl"
    ),
    model!("Snap-in holder", "Ivory", "#EEECE2", "snap-in-holder.stl"),
    model!(
        "Modular spice rail",
        "Lagoon",
        "#388B85",
        "modular-spice-rail.stl"
    ),
    model!("Jar bracket", "Graphite", "#4A5058", "jar-bracket.stl"),
    model!(
        "Slim bottle clip",
        "Honey",
        "#F2B950",
        "slim-bottle-clip.stl"
    ),
    model!(
        "Magnetic holder",
        "Cobalt",
        "#315AC5",
        "magnetic-holder.stl"
    ),
];

impl Model {
    fn mesh(&self) -> Result<Mesh> {
        import_stl(self.bytes, 1.).map_err(anyhow::Error::msg)
    }

    pub fn object(&self) -> Result<Object> {
        let mut mesh = self.mesh()?;
        // Stand the first clip on its mounting flange for the gallery.
        // The printable STL lies on its flat side in the project.
        if self.file == "spice-jar-clip.stl" {
            let base = mesh
                .vertices
                .iter()
                .map(|v| v[1])
                .fold(f64::NEG_INFINITY, f64::max);
            for [x, y, z] in &mut mesh.vertices {
                (*x, *y, *z) = (-*x, -*z, base - *y);
            }
        }
        let mut object = Object::new(self.name.into(), self.file.into(), mesh);
        object.paint(self.color, None);
        Ok(object)
    }

    // A project snapshot, independent of the user's actual spool inventory.
    // Repeated copies of this model should share one material in Studio.
    fn filament(&self) -> Filament {
        Filament {
            id: format!("gallery-pla-{}-v1", self.shade.to_ascii_lowercase()),
            name: format!("Example PLA · {}", self.shade),
            color: self.color.into(),
            ..Filament::default()
        }
    }
}

impl Bench {
    /// Preview a zero-based gallery index on a one-based plate. The appended
    /// part on the active plate of the review is the new selection.
    pub fn gallery_preview(&self, index: usize, plate: usize) -> Result<Review> {
        self.writable()?;
        let model = MODELS.get(index).context("Choose a gallery model")?;
        let mut next = self.design.clone();
        next.select(plate)?;
        let profile = model.filament();
        let material = profile.id.clone();
        if let Some(existing) = next.profiles.get(&material) {
            ensure!(
                existing == &profile,
                "The project has conflicting settings for {}",
                profile.name
            );
        } else {
            next.profiles.insert(material.clone(), profile);
        }
        let part = mesh_part(model.mesh()?, model.name.into(), material);
        let record = next.register_source(Source {
            file_name: model.file.into(),
            author: "Layerwork".into(),
            scale_mm: Some(1.),
            ..Source::default()
        });
        next.set_source(&part.id, Some(digest(model.bytes)), Some(record));
        place(&mut next, part)?;
        let mut review = Review::new(self, format!("Add {} to plate {plate}", model.name), next)?;
        review.assets.push(model.bytes.to_vec());
        Ok(review)
    }
}

fn place(next: &mut Design, mut part: Part) -> Result<()> {
    let bounds = part.bounds().map_err(anyhow::Error::msg)?;
    for (i, limit) in next.scene.printer.bed_mm().into_iter().enumerate() {
        part.placement.xyz[i] = (limit - bounds.min[i] - bounds.max[i]) / 2.;
    }
    part.placement.xyz[2] = -bounds.min[2];
    next.scene.parts.push(part);
    if next.fit().errors.is_empty() {
        return Ok(());
    }

    // Pack just the new part. Reserve the other footprints in their current
    // positions with their own brim and spacing. The packer adds the new brim.
    let part = next.scene.parts.pop().unwrap();
    let mut areas = next.effective_clearance(&next.clearance);
    let gap = areas.brim_mm + next.scene.spacing_mm;
    for fixed in &next.scene.parts {
        let b = fixed.bounds().map_err(anyhow::Error::msg)?;
        areas.reserved.push((
            [b.min[0] - gap, b.min[1] - gap],
            [b.max[0] + gap, b.max[1] + gap],
        ));
    }
    let scene = Scene {
        parts: vec![part],
        printer: next.scene.printer,
        spacing_mm: next.scene.spacing_mm,
    };
    let mut packed = scene
        .pack_plates(&areas)
        .map_err(anyhow::Error::msg)
        .with_context(|| {
            format!(
                "No room on plate {}. Choose another plate or free up space.",
                next.plate()
            )
        })?;
    next.scene.parts.append(&mut packed[0].parts);
    let fit = next.fit();
    ensure!(
        fit.errors.is_empty(),
        "Plate {} · {}",
        next.plate(),
        fit.errors.join(" · ")
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use layerwork_domain::Printer;
    use std::collections::BTreeMap;

    #[test]
    fn thumbnails_match_the_models_centered_on_a_mini() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let b = Bench::create_on(
            &temp.path().join("mini"),
            false,
            Printer::A1Mini,
            temp.path(),
        )?;
        assert_eq!(MODELS.len(), 6);
        for (index, model) in MODELS.iter().enumerate() {
            let object = model.object()?;
            let d = b.gallery_preview(index, 1)?.next;
            let p = &d.scene.parts[0];
            let bounds = p.bounds().unwrap();
            assert_eq!(object.name, p.name);
            let shown: [f64; 3] =
                std::array::from_fn(|i| object.bounds[1][i] - object.bounds[0][i]);
            let [x, y, z] = bounds.size();
            assert_eq!(shown, if index == 0 { [x, z, y] } else { [x, y, z] });
            assert_eq!(bounds.min[2], 0.);
            assert_eq!(d.profiles[&p.material].color, model.color);
            assert!(d.fit().errors.is_empty());
        }
        assert!(b.project.draft()?.is_none());
        Ok(())
    }

    #[test]
    fn approval_switches_plates_and_preserves_source_and_color_through_export() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut b = Bench::create(&temp.path().join("rack"), false, temp.path())?;
        let mut d = b.design.clone();
        d.add_plate()?;
        d.select(1)?;
        b.draft(d)?;
        let before = b.design.bytes()?;
        let review = b.gallery_preview(0, 2)?;
        assert_eq!(b.design.bytes()?, before);
        assert_eq!(review.next.plate(), 2);
        assert!(review.next.plates().next().unwrap().parts.is_empty());
        let p = review.next.scene.parts.last().unwrap();
        let id = p.id.clone();
        let material = p.material.clone();
        let bounds = p.bounds().unwrap();
        assert_eq!(bounds.min, [104., 105., 0.]);
        assert_eq!(bounds.size(), [48., 46., 16.]);
        let profile = &review.next.profiles[&material];
        assert!(profile.name.contains("Tangerine"));
        assert_eq!(profile.color, "#FF880F");
        let diff = crate::compare::revisions(&b.design, &review.next).join(" ");
        assert!(diff.contains("Plate 2") && diff.contains("Added Spice jar clip"));
        b.accept(review)?;
        assert_eq!(b.design.plate(), 2);
        b.undo()?;
        assert_eq!(b.design.bytes()?, before);
        b.redo()?;
        let rev = b.commit("Add clip")?;
        b.reload()?;
        let source = b.design.source(&id).unwrap();
        assert_eq!(source.file_name, "spice-jar-clip.stl");
        assert_eq!(source.scale_mm, Some(1.));
        assert_eq!(source.author, "Layerwork");
        assert!(source.url.is_empty());
        let hash = &b.design.sources[&id];
        assert_eq!(b.project.asset(&rev, hash)?, MODELS[0].bytes);
        assert!(b.lib.profile(&material).is_err());
        let slots = BTreeMap::from([(material.clone(), None)]);
        let saved = b.export(&rev, 2, None, &slots, temp.path())?;
        assert!(saved.path.is_file());
        let record = b
            .lib
            .profile_records()?
            .into_iter()
            .find(|r| r.id == material)
            .unwrap();
        assert!(!b.lib.stock(&record.filament_id)?.available);
        assert_eq!(b.reproduce(&saved.id, temp.path())?.digest, saved.digest);
        Ok(())
    }

    #[test]
    fn occupied_bed_keeps_fixed_parts_and_respects_clearances() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut b = Bench::create(&temp.path().join("copies"), false, temp.path())?;
        let mut d = b.design.clone();
        d.scene.spacing_mm = 6.;
        d.clearance.brim_mm = 2.;
        d.clearance.reserved.push(([0., 0.], [256., 90.]));
        d.clearance.reserved.push(([0., 0.], [99., 256.]));
        b.draft(d)?;
        b.accept(b.gallery_preview(0, 1)?)?;
        let fixed = b.design.scene.parts[0].clone();
        let review = b.gallery_preview(0, 1)?;
        assert_eq!(review.next.scene.parts[0], fixed);
        let new = &review.next.scene.parts[1];
        assert_ne!(new.id, fixed.id);
        assert_eq!(new.material, fixed.material);
        let min = new.bounds().unwrap().min;
        assert!(min[0] >= 101. && min[1] >= 92.);
        // Spacing plus a brim on both parts leaves at least 10 mm.
        assert!(min[0] >= 162. || min[1] >= 161.);
        assert!(review.next.fit().errors.is_empty());
        b.accept(review)?;
        b.undo()?;
        assert_eq!(b.design.scene.parts, [fixed]);
        Ok(())
    }

    #[test]
    fn invalid_choices_or_full_bed_leave_the_project_untouched() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let mut b = Bench::create(&temp.path().join("full"), false, temp.path())?;
        assert!(b.gallery_preview(MODELS.len(), 1).is_err());
        assert!(b.gallery_preview(0, 0).is_err());
        assert!(b.gallery_preview(0, 2).is_err());
        b.design.clearance.reserved.push(([0., 0.], [256., 220.]));
        assert!(b.gallery_preview(0, 1).is_err());
        assert!(b.design.scene.parts.is_empty());
        assert!(b.project.draft()?.is_none());
        assert!(!b.edits.can_undo());
        Ok(())
    }
}
