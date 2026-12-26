//! A single spool editor. Keep the printed ranges as evidence even when
//! the user picks a different temperature or renames the profile.
use super::*;
use crate::materials::{Claims, STUDIO_FAMILIES};

// Only propose an in-range whole-degree value for a new scan. Unsupported
// ranges stay visible for correction and still fail profile validation.
fn suggested(default: u16, range: Option<Range>, limit: u16) -> u16 {
    let Some(range) = range else { return default };
    let low = range.min.ceil().max(1.) as u16;
    let high = range.max.floor().min(f64::from(limit)) as u16;
    if low > high || (low..=high).contains(&default) {
        default
    } else {
        u16::midpoint(low, high)
    }
}

impl Editor {
    pub(in crate::desktop) fn load_scan(&mut self, claims: Claims, images: Vec<Vec<u8>>) {
        let defaults = Filament::default();
        let mut f = Filament {
            name: claims.product.clone(),
            family: STUDIO_FAMILIES
                .iter()
                .find(|family| family.eq_ignore_ascii_case(claims.material.trim()))
                .copied()
                .unwrap_or_default()
                .to_owned(),
            nozzle_c: suggested(defaults.nozzle_c, claims.nozzle, 300),
            bed_c: suggested(defaults.bed_c, claims.bed, 100),
            ..defaults
        };
        let color = claims.color.trim();
        if color.len() == 7 && color.starts_with('#') && Color32::from_hex(color).is_ok() {
            f.color = color.to_owned();
        }
        self.edit(f, None);
        let t = &mut self.properties.tuning;
        t.first_nozzle_c = suggested(self.profile.nozzle_c, claims.first_nozzle, 300);
        t.first_bed_c = suggested(self.profile.bed_c, claims.first_bed, 100);
        self.properties.claims = claims;
        self.scans = images;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_prefills_supported_fields_without_rewriting_the_evidence() -> Result<()> {
        let mut editor = Editor::default();
        let claims = Claims {
            product: "Deep sea".into(),
            material: "Petg".into(),
            color: "#123456".into(),
            nozzle: Some(Range {
                min: 230.,
                max: 250.,
            }),
            first_nozzle: Some(Range {
                min: 245.,
                max: 255.,
            }),
            bed: Some(Range { min: 60., max: 65. }),
            ..Default::default()
        };
        editor.load_scan(claims.clone(), vec![]);
        assert_eq!(editor.profile.name, claims.product);
        assert_eq!(editor.profile.family, "PETG");
        assert_eq!(editor.profile.color, claims.color);
        assert_eq!(editor.profile.nozzle_c, 240);
        assert_eq!(editor.properties.tuning.first_nozzle_c, 250);
        assert_eq!(editor.profile.bed_c, editor.properties.tuning.first_bed_c);
        assert_eq!(editor.properties.claims, claims);
        editor.profile.settings = Some(editor.properties);
        editor.profile.check()
    }

    #[test]
    fn scan_keeps_unknowns_and_rejects_unsupported_print_temperatures() {
        let mut editor = Editor::default();
        let claims = Claims {
            product: "Review me".into(),
            material: "Unknown blend".into(),
            nozzle: Some(Range {
                min: 315.,
                max: 320.,
            }),
            ..Default::default()
        };
        editor.load_scan(claims.clone(), vec![]);
        assert_eq!(editor.properties.claims, claims);
        assert!(editor.profile.family.is_empty());
        editor.profile.family = "PLA".into();
        editor.profile.settings = Some(editor.properties);
        assert!(editor.profile.check().is_err());
    }
}
