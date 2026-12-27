//! One editable form for both the spool and photo review. Preserve the
//! printed ranges and any first-layer overrides across both steps.
use super::*;
use crate::assistant::ScannedColor;
use crate::materials::{Claims, STUDIO_FAMILIES};
use crate::skin;
use egui::{vec2, Align, Layout, Ui};

fn row(ui: &mut Ui, label: &str, controls: impl FnOnce(&mut Ui)) {
    ui.push_id(label, |ui| {
        let width = ui.available_width();
        ui.horizontal(|ui| {
            let text_width = (width * 0.31).clamp(94., 136.);
            let size = if width < 415. { 16. } else { 20. };
            ui.allocate_ui_with_layout(
                vec2(text_width, 38.),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_width(text_width);
                    ui.add(egui::Label::new(skin::strong(label, size)).wrap());
                },
            );
            let space = ui.available_width();
            ui.allocate_ui_with_layout(
                vec2(space, 38.),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_width(space);
                    controls(ui);
                },
            );
        });
    });
}

fn input(ui: &mut Ui, text: &mut String, hint: impl Into<egui::WidgetText>) {
    ui.add_sized(
        [ui.available_width(), 39.],
        egui::TextEdit::singleline(text)
            .hint_text(hint)
            .char_limit(256)
            .vertical_align(Align::Center)
            .margin(egui::Margin::symmetric(10, 4)),
    );
}

fn target(ui: &mut Ui, value: &mut u16, range: &mut Option<Range>, limit: u16) {
    if range.is_none() {
        let width = (ui.available_width() - 85.).max(65.);
        ui.add_sized([width, 38.], egui::DragValue::new(value).suffix(" °C"))
            .on_hover_text(format!("Print temperature · 1–{limit} °C"));
    }
    let mut known = range.is_some();
    if ui.checkbox(&mut known, "Range").changed() {
        *range = known.then_some(Range {
            min: f64::from(*value),
            max: f64::from(*value),
        });
    }
}

fn range_fields(ui: &mut Ui, range: &mut Option<Range>, limit: u16) {
    if let Some(r) = range {
        row(ui, "Min / max", |ui| {
            let w = ((ui.available_width() - 25.) / 2.).max(55.);
            ui.add_sized([w, 38.], egui::DragValue::new(&mut r.min).suffix(" °C"))
                .on_hover_text("Minimum");
            ui.label("–");
            ui.add_sized([w, 38.], egui::DragValue::new(&mut r.max).suffix(" °C"))
                .on_hover_text("Maximum");
        });
        if !legal_range(*r, limit) {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("Enter an ordered range containing a whole degree from 1 to {limit} °C."),
            );
        }
    }
}

fn legal_range(range: Range, limit: u16) -> bool {
    range.min.is_finite()
        && range.max.is_finite()
        && range.min <= range.max
        && range.min.ceil().max(1.) <= range.max.floor().min(f64::from(limit))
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
        // Profiles and labels can specify a distinct first layer. Keep those
        // overrides intact, but edit an ordinary spool with a single control.
        let separate = *first != *value || (first_range.is_some() && first_range != range);
        let shared_range = first_range == range;
        row(ui, label, |ui| target(ui, value, range, limit));
        range_fields(ui, range, limit);
        if separate {
            egui::CollapsingHeader::new(if first_range.is_some() {
                "First layer · range".to_owned()
            } else {
                format!("First layer · {first} °C")
            })
            .id_salt("first-layer-override")
            .show(ui, |ui| {
                row(ui, "First layer", |ui| {
                    target(ui, first, first_range, limit)
                });
                range_fields(ui, first_range, limit);
            });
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
            ui.add(egui::DragValue::new(&mut r.max).suffix(" mm/s"))
                .on_hover_text("Applies to both walls and the first layer.");
        } else {
            ui.weak("Unknown");
        }
    });
}

// Only propose an in-range whole-degree value for a new scan. Unsupported
// ranges stay visible for correction and still fail profile validation.
fn suggested(default: u16, range: Option<Range>, limit: u16) -> u16 {
    let Some(range) = range else { return default };
    if !legal_range(range, limit) {
        return default;
    }
    let low = range.min.ceil().max(1.) as u16;
    let high = range.max.floor().min(f64::from(limit)) as u16;
    if low > high || (low..=high).contains(&default) {
        default
    } else {
        u16::midpoint(low, high)
    }
}

impl Editor {
    #[cfg(test)]
    pub(in crate::desktop) fn load_scan(&mut self, claims: Claims, images: Vec<Vec<u8>>) {
        self.load_scan_with_color(claims, images, None);
    }

    pub(in crate::desktop) fn load_scan_with_color(
        &mut self,
        claims: Claims,
        images: Vec<Vec<u8>>,
        suggestion: Option<ScannedColor>,
    ) {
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
        if let Some(color) = &suggestion {
            f.color.clone_from(&color.hex);
        } else {
            let color = claims.color.trim();
            if color.len() == 7 && color.starts_with('#') && Color32::from_hex(color).is_ok() {
                f.color = color.to_owned();
            }
        }
        self.edit(f, None);
        let t = &mut self.properties.tuning;
        t.first_nozzle_c = suggested(self.profile.nozzle_c, claims.first_nozzle, 300);
        t.first_bed_c = suggested(self.profile.bed_c, claims.first_bed, 100);
        self.properties.claims = claims;
        self.scans = images;
        self.wizard = wizard::Wizard::scanned(suggestion);
    }

    /// With no custom profile name, derive one from the actual spool. A
    /// blank form still requires a name, brand or shade before it can save.
    fn suggested_name(&self) -> String {
        let claims = &self.properties.claims;
        let brand = claims.manufacturer.trim();
        let color = claims.color.trim();
        if brand.is_empty() && color.is_empty() {
            return String::new();
        }
        let material = format!("{brand} {}", self.profile.family);
        [material.trim(), color]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    }

    pub(super) fn temperature_range_error(&self) -> Option<String> {
        let c = &self.properties.claims;
        [("Nozzle", c.nozzle, 300), ("Bed", c.bed, 100),
         ("First nozzle", c.first_nozzle, 300), ("First bed", c.first_bed, 100)]
            .into_iter()
            .find_map(|(name, range, limit)| range.filter(|r| !legal_range(*r, limit))
                .map(|_| format!("{name}: enter an ordered range containing a whole degree from 1 to {limit} °C.")))
    }

    pub(super) fn reviewed_filament(&self) -> Filament {
        let mut filament = self.profile.clone();
        if filament.name.trim().is_empty() {
            filament.name = self.suggested_name();
        }
        let mut properties = self.properties.clone();
        let shared_nozzle = properties.tuning.first_nozzle_c == filament.nozzle_c
            && (properties.claims.first_nozzle.is_none()
                || properties.claims.first_nozzle == properties.claims.nozzle);
        let shared_bed = properties.tuning.first_bed_c == filament.bed_c
            && (properties.claims.first_bed.is_none()
                || properties.claims.first_bed == properties.claims.bed);
        filament.nozzle_c = suggested(filament.nozzle_c, properties.claims.nozzle, 300);
        filament.bed_c = suggested(filament.bed_c, properties.claims.bed, 100);
        properties.tuning.first_nozzle_c = if shared_nozzle {
            filament.nozzle_c
        } else {
            suggested(
                properties.tuning.first_nozzle_c,
                properties.claims.first_nozzle,
                300,
            )
        };
        properties.tuning.first_bed_c = if shared_bed {
            filament.bed_c
        } else {
            suggested(
                properties.tuning.first_bed_c,
                properties.claims.first_bed,
                100,
            )
        };
        filament.settings = Some(properties);
        filament
    }

    pub(super) fn profile_fields(&mut self, ui: &mut Ui, v: &LibraryView<'_>, review: bool) {
        ui.spacing_mut().interact_size.y = 38.;
        let short = ui.ctx().screen_rect().height() < 800.;
        ui.spacing_mut().item_spacing = vec2(7., if short { 3. } else { 6. });
        ui.spacing_mut().button_padding = vec2(8., 5.);
        let hint = self.suggested_name();
        let f = &mut self.profile;
        let p = &mut self.properties;
        let c = &mut p.claims;
        let t = &mut p.tuning;
        row(ui, "Name", |ui| {
            input(
                ui,
                &mut f.name,
                if hint.is_empty() {
                    "Profile name"
                } else {
                    &hint
                },
            );
        });
        row(ui, "Brand", |ui| {
            input(ui, &mut c.manufacturer, "Manufacturer")
        });
        row(ui, "Material", |ui| {
            egui::ComboBox::from_id_salt("studio-family")
                .selected_text(if f.family.is_empty() {
                    "Choose material"
                } else {
                    &f.family
                })
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    for family in STUDIO_FAMILIES {
                        ui.selectable_value(&mut f.family, family.to_owned(), family);
                    }
                });
        });
        if !c.material.trim().is_empty() && !f.family.eq_ignore_ascii_case(c.material.trim()) {
            ui.weak(format!("On the label · {}", c.material));
        }
        row(ui, "Color name", |ui| {
            let rgb = Color32::from_hex(&f.color)
                .unwrap_or(Color32::GRAY)
                .to_array();
            let mut color = [rgb[0], rgb[1], rgb[2]];
            if ui.color_edit_button_srgb(&mut color).changed() {
                let [r, g, b] = color;
                f.color = format!("#{r:02X}{g:02X}{b:02X}");
            }
            input(ui, &mut c.color, "Shade");
        });
        if let Some(source) = self.wizard.color_evidence(&f.color) {
            ui.small(format!("{source} · {}", f.color));
        }
        row(ui, "Diameter", |ui| {
            let mut diameter = c.diameter_mm.unwrap_or(p.diameter_mm);
            if ui
                .add_sized(
                    [ui.available_width(), 38.],
                    egui::DragValue::new(&mut diameter)
                        .speed(0.01)
                        .fixed_decimals(2)
                        .suffix(" mm"),
                )
                .on_hover_text("The supported printers use 1.75 mm filament.")
                .changed()
            {
                c.diameter_mm = Some(diameter);
            }
        });
        temperature(
            ui,
            "Nozzle",
            &mut f.nozzle_c,
            &mut c.nozzle,
            &mut t.first_nozzle_c,
            &mut c.first_nozzle,
            300,
        );
        temperature(
            ui,
            "Bed",
            &mut f.bed_c,
            &mut c.bed,
            &mut t.first_bed_c,
            &mut c.first_bed,
            100,
        );
        if !review {
            row(ui, "Outer wall", |ui| {
                let mut known = p.wall_limit_mm_s.is_some();
                if ui.checkbox(&mut known, "Limit").changed() {
                    p.wall_limit_mm_s = known.then_some(40.);
                }
                if let Some(limit) = &mut p.wall_limit_mm_s {
                    ui.add_sized(
                        [ui.available_width(), 38.],
                        egui::DragValue::new(limit).speed(0.5).suffix(" mm/s"),
                    );
                } else {
                    ui.weak("Unknown");
                }
            });
        }
        if review
            && self.parent.as_ref().is_some_and(|id| {
                v.stock
                    .revisions
                    .iter()
                    .find(|row| &row.id == id)
                    .and_then(|row| v.stock.shelf.spools.get(&row.filament_id))
                    .is_some_and(|s| !s.is_available())
            })
        {
            ui.weak("This spool stays off the shelf until you restore it in Colors & trays.");
        }
        let original = p.printer;
        ui.collapsing("Print settings", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label("Printer");
                egui::ComboBox::from_id_salt("hardware-scope")
                    .selected_text(p.printer.as_ref().map_or("All printers", printer_name))
                    .close_behavior(egui::popup::PopupCloseBehavior::CloseOnClickOutside)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_value(&mut p.printer, None, "All printers")
                            .clicked()
                        {
                            ui.memory_mut(|m| m.close_popup());
                        }
                        if let Some(selected) =
                            crate::desktop::printer_choices(ui, p.printer.unwrap_or(v.printer))
                        {
                            p.printer = Some(selected);
                        }
                    });
                let surface = BuildSurface::try_from(p.surface.clone())
                    .map_or(p.surface.as_str(), |s| s.label());
                ui.weak(format!("{} mm nozzle · {}", p.nozzle_mm, surface));
            });
            if review {
                optional(ui, "Outer wall limit", &mut p.wall_limit_mm_s, 40., " mm/s");
            }
            speed(ui, &mut c.speed);
            number(
                ui,
                "Max volumetric flow",
                &mut t.max_volumetric_mm3_s,
                " mm³/s",
            );
            number(ui, "Flow ratio", &mut t.flow_ratio, "");
            number(ui, "Cooling", &mut t.cooling_percent, "%");
            optional(
                ui,
                "Measured K · evidence only",
                &mut t.measured_k,
                0.02,
                "",
            );
        });
        // Never replace a saved calibration just because the section is closed.
        if self.parent.is_none() || p.printer != original {
            let hardware = v.hardware.get(p.printer.unwrap_or(v.printer));
            p.nozzle_mm = hardware.nozzle.mm();
            p.surface = hardware.surface.into();
        }
    }

    pub(super) fn label_details(&mut self, ui: &mut Ui) -> bool {
        let count = self.label_count();
        let mut pick = false;
        ui.collapsing("Label details and photos", |ui| {
            let c = &mut self.properties.claims;
            row(ui, "Line", |ui| input(ui, &mut c.line, "Product line"));
            row(ui, "Lot", |ui| input(ui, &mut c.lot, "Lot number"));
            row(ui, "Product", |ui| {
                input(ui, &mut c.product, "Printed product name")
            });
            row(ui, "Material", |ui| {
                input(ui, &mut c.material, "Printed material")
            });
            optional(ui, "Printed diameter", &mut c.diameter_mm, 1.75, " mm");
            if let Some(speed) = &mut c.speed {
                number(ui, "Minimum outer wall speed", &mut speed.min, " mm/s");
            }
            pick = ui
                .add_enabled(count < 8, egui::Button::new("Attach label photo"))
                .on_disabled_hover_text("Use up to eight label photos.")
                .clicked();
            if count > 0 {
                let suffix = if count == 1 { "" } else { "s" };
                ui.label(format!("Review {count} label photo{suffix} before saving."));
            }
        });
        pick
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_mode_renders_only_minimum_and_maximum() {
        for width in [320., 600.] {
            for ranged in [false, true] {
                let ctx = egui::Context::default();
                skin::install(&ctx);
                let raw = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        vec2(width, 400.),
                    )),
                    ..Default::default()
                };
                let mut value = 210;
                let mut range = ranged.then_some(Range {
                    min: 220.,
                    max: 240.,
                });
                let output = ctx.run(raw, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        row(ui, "Nozzle", |ui| target(ui, &mut value, &mut range, 300));
                        range_fields(ui, &mut range, 300);
                    });
                });
                let text: Vec<_> = output
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                        _ => None,
                    })
                    .collect();
                assert_eq!(
                    text.iter().filter(|s| s.contains("210 °C")).count(),
                    usize::from(!ranged),
                    "{text:?}"
                );
                assert_eq!(
                    text.iter()
                        .filter(|s| s.contains("220 °C") || s.contains("240 °C"))
                        .count(),
                    if ranged { 2 } else { 0 },
                    "{text:?}"
                );
            }
        }
    }

    #[test]
    fn reviewed_ranges_preserve_calibration_and_separate_first_layer() {
        let mut editor = Editor::default();
        editor.profile.nozzle_c = 210;
        editor.profile.bed_c = 60;
        editor.properties.tuning.first_nozzle_c = 225;
        editor.properties.tuning.first_bed_c = 65;
        editor.properties.claims.nozzle = Some(Range {
            min: 220.,
            max: 240.,
        });
        editor.properties.claims.bed = Some(Range { min: 55., max: 65. });
        editor.properties.claims.first_nozzle = Some(Range {
            min: 220.,
            max: 230.,
        });
        editor.properties.claims.first_bed = Some(Range { min: 70., max: 80. });
        let saved = editor.reviewed_filament();
        assert_eq!(saved.nozzle_c, 230);
        assert_eq!(saved.bed_c, 60);
        assert_eq!(saved.properties().tuning.first_nozzle_c, 225);
        assert_eq!(saved.properties().tuning.first_bed_c, 75);
        assert_eq!(editor.profile.nozzle_c, 210);
        let encoded = serde_json::to_vec(&saved).unwrap();
        let reopened: Filament = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(reopened.nozzle_c, 230);
        assert_eq!(reopened.properties().tuning.first_nozzle_c, 225);
        assert_eq!(reopened.properties().tuning.first_bed_c, 75);
        assert!(editor.temperature_range_error().is_none());
        editor.properties.claims.nozzle = Some(Range {
            min: 320.,
            max: 330.,
        });
        assert!(editor.temperature_range_error().unwrap().contains("Nozzle"));
        assert!(!legal_range(
            Range {
                min: 300.1,
                max: 301.
            },
            300
        ));
        assert!(!legal_range(
            Range {
                min: 40.2,
                max: 40.8
            },
            100
        ));
        assert!(!legal_range(Range { min: 80., max: 70. }, 100));
    }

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
    fn scanned_swatch_is_editable_without_overwriting_the_printed_shade() {
        let mut editor = Editor::default();
        let printed = Claims {
            product: "Lagoon PLA".into(),
            material: "PLA".into(),
            color: "Lagoon".into(),
            ..Default::default()
        };
        let estimate = ScannedColor {
            hex: "#1A8B82".into(),
            evidence: "Estimated from filament · photo 2".into(),
        };
        editor.load_scan_with_color(printed.clone(), vec![], Some(estimate.clone()));
        assert_eq!(editor.profile.color, estimate.hex);
        assert_eq!(
            editor.wizard.color_evidence(&editor.profile.color),
            Some(estimate.evidence.as_str())
        );
        editor.profile.color = "#112233".into();
        assert!(editor
            .wizard
            .color_evidence(&editor.profile.color)
            .is_none());
        let saved = editor.reviewed_filament();
        assert_eq!(saved.color, "#112233");
        assert_eq!(saved.properties().claims, printed);
        assert!(editor.wizard.color_evidence(&estimate.hex).is_none());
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
