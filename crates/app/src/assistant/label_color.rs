//! A scanned shade is a suggestion for the editable spool, separate from
//! the text printed on its label. No pixel data enters the serialized claims.
use crate::materials::Claims;
use layerwork_domain::Range;
use layerwork_media::Preview;
use serde::{Deserialize, Deserializer, Serialize};

pub const FILAMENT_SWATCHES: [(&str, &str); 11] = [
    ("Red", "#E53E2D"),
    ("Orange", "#F47D00"),
    ("Yellow", "#F5CE00"),
    ("Lime", "#84BB07"),
    ("Green", "#00A321"),
    ("Teal", "#388B85"),
    ("Sky blue", "#0A9BDC"),
    ("Blue", "#1849B6"),
    ("Purple", "#804994"),
    ("White", "#FFFFFF"),
    ("Black", "#202020"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScannedColor {
    pub hex: String,
    pub evidence: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScannedLabel {
    #[serde(rename = "fields", deserialize_with = "printed_fields")]
    pub printed: Box<Claims>,
    #[serde(skip_serializing_if = "Option::is_none")]
    color_sample: Option<Sample>,
    // Only the local review can set the editable preview.
    #[serde(skip)]
    pub color: Option<ScannedColor>,
}

/// A model may explicitly mark unreadable text as null. Interpret that only
/// here, the same as an omitted printed field. Keep saved profiles strict.
fn printed_fields<'de, D: Deserializer<'de>>(input: D) -> Result<Box<Claims>, D::Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct PrintedRange {
        min: f64,
        max: f64,
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Fields {
        manufacturer: Option<String>,
        line: Option<String>,
        product: Option<String>,
        material: Option<String>,
        color: Option<String>,
        lot: Option<String>,
        diameter_mm: Option<f64>,
        first_nozzle: Option<PrintedRange>,
        nozzle: Option<PrintedRange>,
        first_bed: Option<PrintedRange>,
        bed: Option<PrintedRange>,
        speed: Option<PrintedRange>,
    }

    let fields = Fields::deserialize(input)?;
    let range = |PrintedRange { min, max }| Range { min, max };
    Ok(Box::new(Claims {
        manufacturer: fields.manufacturer.unwrap_or_default(),
        line: fields.line.unwrap_or_default(),
        product: fields.product.unwrap_or_default(),
        material: fields.material.unwrap_or_default(),
        color: fields.color.unwrap_or_default(),
        lot: fields.lot.unwrap_or_default(),
        diameter_mm: fields.diameter_mm,
        first_nozzle: fields.first_nozzle.map(range),
        nozzle: fields.nozzle.map(range),
        first_bed: fields.first_bed.map(range),
        bed: fields.bed.map(range),
        speed: fields.speed.map(range),
    }))
}

impl ScannedLabel {
    pub(super) fn resolve_color(&mut self, crops: &[Preview]) {
        self.color = printed_color(&self.printed.color)
            .or_else(|| self.color_sample.as_ref()?.estimate(crops));
    }

    pub(super) fn color_detail(&self) -> Option<String> {
        match &self.color {
            Some(color) => Some(format!("{} · {}", color.evidence, color.hex)),
            None if self.color_sample.is_some() => {
                Some("Couldn’t verify the color in the photo. Choose a shade in the editor.".into())
            }
            None => None,
        }
    }
}

fn parse_hex(value: &str) -> Option<[u8; 3]> {
    let digits = value.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let bytes = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some([bytes[1], bytes[2], bytes[3]])
}

fn printed_color(value: &str) -> Option<ScannedColor> {
    let name = value.trim();
    if parse_hex(name).is_some() {
        return Some(ScannedColor {
            hex: name.to_ascii_uppercase(),
            evidence: "Printed color code".into(),
        });
    }
    // Only exact names. "Black cherry" and "Blue green" are different
    // shades from the first word of their names.
    let hex = match name.to_ascii_lowercase().as_str() {
        "gray" | "grey" => "#808080",
        "silver" => "#C0C0C0",
        "gold" => "#D4AF37",
        "pink" => "#F594BD",
        "brown" => "#8B5136",
        "cyan" => "#00C6CB",
        "magenta" => "#C92C87",
        "navy" | "navy blue" => "#162B56",
        "turquoise" => "#30C5BC",
        "beige" => "#E3D2AC",
        _ => {
            FILAMENT_SWATCHES
                .iter()
                .find(|(label, _)| label.eq_ignore_ascii_case(name))?
                .1
        }
    };
    Some(ScannedColor {
        hex: hex.to_owned(),
        evidence: "Approximate printed color".into(),
    })
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Subject {
    Filament,
    Swatch,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sample {
    source: Subject,
    photo: usize,
    x: u16,
    y: u16,
    hex: String,
}

impl Sample {
    /// The model identifies the subject. Check its color against the local
    /// crop so a coordinate on paper or a reflection cannot silently replace
    /// the reported shade. Never infer a color from the whole photograph.
    fn estimate(&self, crops: &[Preview]) -> Option<ScannedColor> {
        let image = crops.get(self.photo.checked_sub(1)?)?;
        let target = parse_hex(&self.hex)?;
        if self.x > 1000 || self.y > 1000 || image.width == 0 || image.height == 0 {
            return None;
        }
        let x = (u32::from(self.x) * (image.width - 1) + 500) / 1000;
        let y = (u32::from(self.y) * (image.height - 1) + 500) / 1000;
        let mut channels_by_strength = [0, 1, 2];
        channels_by_strength.sort_by_key(|&index| target[index]);
        let [low, _, high] = channels_by_strength;
        let corroborates = |rgb: &[u8]| {
            // Allow brightness to vary with lighting, but a pale colored
            // strand must retain some of its tint. A plain white label or
            // black spool can otherwise pass a per-channel tolerance.
            if target[high] - target[low] > 16 && rgb[high].saturating_sub(rgb[low]) < 8 {
                return false;
            }
            rgb.iter().zip(target).all(|(c, t)| c.abs_diff(t) <= 48)
        };
        // A 5×5 neighborhood on a 128 px thumbnail smooths compression
        // artifacts and highlights while staying on a small printed swatch.
        let mut channels = [vec![], vec![], vec![]];
        let mut total = 0;
        for row in y.saturating_sub(2)..=(y + 2).min(image.height - 1) {
            for col in x.saturating_sub(2)..=(x + 2).min(image.width - 1) {
                total += 1;
                let start = ((row * image.width + col) * 4) as usize;
                let rgb = image.rgba.get(start..start + 3)?;
                if corroborates(rgb) {
                    for (values, &channel) in channels.iter_mut().zip(rgb) {
                        values.push(channel);
                    }
                }
            }
        }
        if channels[0].len() * 2 <= total {
            return None;
        }
        let [r, g, b] = channels.map(|mut values| {
            values.sort_unstable();
            values[values.len() / 2]
        });
        let subject = match self.source {
            Subject::Filament => "filament",
            Subject::Swatch => "swatch",
        };
        Some(ScannedColor {
            hex: format!("#{r:02X}{g:02X}{b:02X}"),
            evidence: format!("Estimated from {subject} · photo {}", self.photo),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn crop() -> Preview {
        // White paper surrounds a small teal patch. Glare and two darker
        // strands should not determine the swatch color.
        let mut rgba = vec![255; 9 * 9 * 4];
        for y in 2..7 {
            for x in 2..7 {
                let pixel = (y * 9 + x) * 4;
                let rgb = match (x, y) {
                    (4, 4) => [255, 255, 255],
                    (2, _) | (6, _) => [17, 119, 108],
                    _ => [26, 139, 130],
                };
                rgba[pixel..pixel + 3].copy_from_slice(&rgb);
            }
        }
        Preview {
            width: 9,
            height: 9,
            rgba,
        }
    }

    fn sample() -> Sample {
        Sample {
            source: Subject::Filament,
            photo: 1,
            x: 500,
            y: 500,
            hex: "#138D7F".into(),
        }
    }

    #[test]
    fn printed_names_and_exact_codes_take_precedence_without_losing_the_label() {
        for (name, expected) in [("  sKy Blue ", "#0A9BDC"), ("#aabbcc", "#AABBCC")] {
            let mut scan = ScannedLabel {
                printed: Box::new(Claims {
                    color: name.into(),
                    ..Default::default()
                }),
                color_sample: Some(sample()),
                color: None,
            };
            scan.resolve_color(&[crop()]);
            assert_eq!(scan.printed.color, name);
            assert_eq!(scan.color.unwrap().hex, expected);
        }
        assert!(printed_color("Black cherry").is_none());
        assert!(printed_color("#DEADBEEF").is_none());
        assert!(printed_color("unknown").is_none());
    }

    #[test]
    fn use_the_photo_patch_and_preserve_unknown_or_marketing_colors_as_printed() {
        let photos = [
            Preview {
                width: 4,
                height: 4,
                rgba: vec![255; 64],
            },
            crop(),
        ];
        for color in ["", "Lagoon"] {
            let mut scan = ScannedLabel {
                printed: Box::new(Claims {
                    color: color.into(),
                    ..Default::default()
                }),
                color_sample: Some(Sample {
                    photo: 2,
                    source: Subject::Swatch,
                    ..sample()
                }),
                color: None,
            };
            scan.resolve_color(&photos);
            let estimate = scan.color.unwrap();
            assert_eq!(estimate.hex, "#1A8B82");
            assert_eq!(estimate.evidence, "Estimated from swatch · photo 2");
            assert_eq!(scan.printed.color, color);
        }
    }

    #[test]
    fn neutral_paper_cannot_confirm_a_pale_tint_but_white_filament_is_supported() {
        let paper = Preview {
            width: 8,
            height: 8,
            rgba: vec![255; 8 * 8 * 4],
        };
        let mut candidate = Sample {
            hex: "#E4EDFF".into(),
            ..sample()
        };
        assert!(candidate.estimate(std::slice::from_ref(&paper)).is_none());
        candidate.hex = "#FBFAF9".into();
        assert_eq!(candidate.estimate(&[paper]).unwrap().hex, "#FFFFFF");
    }

    #[test]
    fn unverified_samples_never_supply_a_preview_color() {
        let photos = [crop()];
        for s in [
            Sample {
                photo: 0,
                ..sample()
            },
            Sample {
                photo: 2,
                ..sample()
            },
            Sample {
                x: 1001,
                ..sample()
            },
            Sample {
                y: 1001,
                ..sample()
            },
            Sample {
                x: 0,
                y: 0,
                ..sample()
            },
            Sample {
                hex: "#FAE601".into(),
                ..sample()
            },
            Sample {
                hex: "invalid".into(),
                ..sample()
            },
        ] {
            assert!(s.estimate(&photos).is_none());
        }
        let mut label: ScannedLabel =
            serde_json::from_value(json!({"fields": {"material": "PLA"}})).unwrap();
        label.resolve_color(&photos);
        assert!(label.color.is_none());
        for extra in [
            json!({"color_sample":{"source":"packaging","photo":1,"hex":"#009900","x":500,"y":500}}),
            json!({"color":{"hex":"#009900","evidence":"Printed color code"}}),
        ] {
            let mut payload = extra;
            payload["fields"] = json!({});
            assert!(serde_json::from_value::<ScannedLabel>(payload).is_err());
        }
    }
}
