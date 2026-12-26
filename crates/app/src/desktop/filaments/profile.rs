//! A single spool editor. Keep the printed ranges as evidence even when
//! the user picks a different temperature or renames the profile.
use super::*;
use crate::materials::{Claims, STUDIO_FAMILIES};
use egui::Ui;

fn pair(ui: &mut Ui, left: impl FnOnce(&mut Ui), right: impl FnOnce(&mut Ui)) {
    if ui.available_width() >= 740. {
        ui.columns(2, |cols| {
            left(&mut cols[0]);
            right(&mut cols[1]);
        });
    } else {
        left(ui);
        right(ui);
    }
}

fn setpoint(ui: &mut Ui, value: &mut u16, range: &mut Option<Range>, limit: u16) {
    ui.horizontal_wrapped(|ui| {
        ui.add(egui::DragValue::new(value).suffix(" °C"))
            .on_hover_text(format!("Print temperature · 1–{limit} °C"));
        let mut known = range.is_some();
        if ui
            .checkbox(&mut known, "Range")
            .on_hover_text("Enter the minimum and maximum temperatures on the label.")
            .changed()
        {
            *range = known.then_some(Range {
                min: (*value).into(),
                max: (*value).into(),
            });
        }
        if let Some(r) = range {
            ui.add(egui::DragValue::new(&mut r.min).suffix(" °C"))
                .on_hover_text("Minimum");
            ui.label("to");
            ui.add(egui::DragValue::new(&mut r.max).suffix(" °C"))
                .on_hover_text("Maximum");
        }
    });
    if range.is_some_and(|r| !(r.min..=r.max).contains(&f64::from(*value))) {
        ui.colored_label(
            ui.visuals().warn_fg_color,
            "Choose a temperature within the range.",
        );
    }
}

fn temperature(
    ui: &mut Ui,
    label: &str,
    value: &mut u16,
    range: &mut Option<Range>,
    first: &mut u16,
    first_range: &mut Option<Range>,
    limit: u16,
) {
    ui.push_id(label, |ui| {
        ui.label(label);
        // Profiles and labels can specify a distinct first layer. Keep those
        // overrides intact, but edit an ordinary spool with a single control.
        let separate = *first != *value || (first_range.is_some() && first_range != range);
        let shared_range = first_range == range;
        setpoint(ui, value, range, limit);
        if separate {
            egui::CollapsingHeader::new(format!("First layer · {first} °C"))
                .id_salt("first-layer-override")
                .show(ui, |ui| setpoint(ui, first, first_range, limit));
        } else {
            *first = *value;
            if shared_range {
                *first_range = *range;
            }
        }
    });
}

fn speed(ui: &mut Ui, range: &mut Option<Range>) {
    ui.horizontal_wrapped(|ui| {
        let mut known = range.is_some();
        if ui.checkbox(&mut known, "Maximum printing speed").changed() {
            *range = known.then_some(Range { min: 0., max: 80. });
        }
        if let Some(r) = range {
            ui.add(egui::DragValue::new(&mut r.max).suffix(" mm/s"));
            ui.weak("Applies to both walls and the first layer.");
        } else {
            ui.weak("Unknown");
        }
    });
}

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

    pub(super) fn profile_fields(
        &mut self,
        ui: &mut Ui,
        v: &LibraryView<'_>,
        pick: &mut bool,
        show: &mut Option<String>,
    ) {
        let f = &mut self.profile;
        let p = &mut self.properties;
        let c = &mut p.claims;
        let t = &mut p.tuning;
        pair(
            ui,
            |ui| field(ui, "Profile name", &mut f.name),
            |ui| field(ui, "Manufacturer", &mut c.manufacturer),
        );
        pair(
            ui,
            |ui| {
                ui.label("Material");
                egui::ComboBox::from_id_salt("studio-family")
                    .selected_text(if f.family.is_empty() {
                        "Choose material"
                    } else {
                        &f.family
                    })
                    .width(ui.available_width().min(240.))
                    .show_ui(ui, |ui| {
                        for family in STUDIO_FAMILIES {
                            ui.selectable_value(&mut f.family, family.to_owned(), family);
                        }
                    });
                if !c.material.trim().is_empty()
                    && !f.family.eq_ignore_ascii_case(c.material.trim())
                {
                    ui.weak(format!("On the label · {}", c.material));
                }
            },
            |ui| {
                ui.label("Color");
                ui.horizontal_wrapped(|ui| {
                    let rgb = Color32::from_hex(&f.color)
                        .unwrap_or(Color32::GRAY)
                        .to_array();
                    let mut color = [rgb[0], rgb[1], rgb[2]];
                    if ui.color_edit_button_srgb(&mut color).changed() {
                        let [r, g, b] = color;
                        f.color = format!("#{r:02X}{g:02X}{b:02X}");
                    }
                    ui.add(line(&mut f.color, 125.).hint_text("#RRGGBB"));
                    if !c.color.starts_with('#') {
                        ui.add(line(&mut c.color, 175.).hint_text("Color name"));
                    }
                });
            },
        );
        ui.horizontal_wrapped(|ui| {
            ui.label("Printer");
            let original = p.printer;
            egui::ComboBox::from_id_salt("hardware-scope")
                .selected_text(p.printer.as_ref().map_or("A1 and A1 mini", printer_name))
                .show_ui(ui, |ui| {
                    for value in [None, Some(Printer::A1), Some(Printer::A1Mini)] {
                        ui.selectable_value(
                            &mut p.printer,
                            value,
                            value.as_ref().map_or("A1 and A1 mini", printer_name),
                        );
                    }
                });
            // Keep a saved revision's calibration until its printer is changed.
            if self.parent.is_none() || p.printer != original {
                let hardware = v.hardware.get(p.printer.unwrap_or(v.printer));
                p.nozzle_mm = hardware.nozzle.mm();
                p.surface = hardware.surface.into();
            }
            let surface =
                BuildSurface::try_from(p.surface.clone()).map_or(p.surface.as_str(), |s| s.label());
            ui.weak(format!(
                "{} mm nozzle · {} mm filament · {}",
                p.nozzle_mm, p.diameter_mm, surface
            ));
        });

        ui.separator();
        pair(
            ui,
            |ui| {
                temperature(
                    ui,
                    "Nozzle temperature",
                    &mut f.nozzle_c,
                    &mut c.nozzle,
                    &mut t.first_nozzle_c,
                    &mut c.first_nozzle,
                    300,
                )
            },
            |ui| {
                temperature(
                    ui,
                    "Bed temperature",
                    &mut f.bed_c,
                    &mut c.bed,
                    &mut t.first_bed_c,
                    &mut c.first_bed,
                    100,
                )
            },
        );
        pair(
            ui,
            |ui| speed(ui, &mut c.speed),
            |ui| {
                number(
                    ui,
                    "Max volumetric flow",
                    &mut t.max_volumetric_mm3_s,
                    " mm³/s",
                )
            },
        );
        pair(
            ui,
            |ui| number(ui, "Flow ratio", &mut t.flow_ratio, ""),
            |ui| number(ui, "Cooling", &mut t.cooling_percent, "%"),
        );
        pair(
            ui,
            |ui| optional(ui, "Outer wall limit", &mut p.wall_limit_mm_s, 40., " mm/s"),
            |ui| {
                optional(
                    ui,
                    "Measured K · evidence only",
                    &mut t.measured_k,
                    0.02,
                    "",
                )
            },
        );

        ui.separator();
        self.label_details(ui, pick, show);
    }

    fn label_details(&mut self, ui: &mut Ui, pick: &mut bool, show: &mut Option<String>) {
        let c = &mut self.properties.claims;
        ui.collapsing("Label details and photos", |ui| {
            pair(
                ui,
                |ui| field(ui, "Line", &mut c.line),
                |ui| field(ui, "Lot", &mut c.lot),
            );
            if !c.product.is_empty() || !c.material.is_empty() {
                pair(
                    ui,
                    |ui| field(ui, "Printed product name", &mut c.product),
                    |ui| field(ui, "Printed material", &mut c.material),
                );
            }
            if c.color.starts_with('#') {
                field(ui, "Printed color", &mut c.color);
            }
            optional(ui, "Printed diameter", &mut c.diameter_mm, 1.75, " mm");
            if let Some(speed) = &mut c.speed {
                number(ui, "Minimum outer wall speed", &mut speed.min, " mm/s");
            }
            if ui.button("Attach label photo").clicked() {
                *pick = true;
            }
            for hash in &self.properties.labels {
                if ui.button(format!("View label · {}", short(hash))).clicked() {
                    *show = Some(hash.clone());
                }
            }
        });
        if !self.scans.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!(
                    "Photos to save with this profile · {}",
                    self.scans.len()
                ));
                if ui.button("Remove photos").clicked() {
                    self.scans.clear();
                }
            });
        }
        self.labels.retain(|path| {
            ui.horizontal_wrapped(|ui| {
                ui.label(path.file_name().unwrap_or_default().to_string_lossy());
                !ui.button("Remove").clicked()
            })
            .inner
        });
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
