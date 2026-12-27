//! Reference annotations live only in the current attachment request. Each
//! camera view needs its own scale. Estimates never imply user confirmation.
use super::*;
use egui::{vec2, Align2, Pos2, Rect, Sense, Stroke, Ui};

const LABELS: [&str; 3] = ["Outside diameter", "Height", "Shaft opening"];
#[derive(Default)]
pub(super) struct Reference {
    pub(super) shared: bool,
    view: usize,
    known_mm: String,
    scale: Segment,
    measure: Segment,
    measuring: bool,
    feature: usize,
}

#[derive(Default)]
struct Segment {
    start: Option<Pos2>,
    end: Option<Pos2>,
}
impl Segment {
    fn point(&mut self, point: Pos2) {
        if self.start.is_none() || self.end.is_some() {
            self.start = Some(point);
            self.end = None;
        } else {
            self.end = Some(point);
        }
    }
    fn length(&self) -> Option<f64> {
        let distance = self.start?.distance(self.end?) as f64;
        (distance >= 1.).then_some(distance)
    }

    fn paint(&self, ui: &Ui, image: Rect, zoom: f32, color: egui::Color32) {
        let screen = |p: Pos2| image.min + p.to_vec2() * zoom;
        let painter = ui.painter().with_clip_rect(image);
        if let (Some(a), Some(b)) = (self.start, self.end) {
            painter.line_segment(
                [screen(a), screen(b)],
                Stroke::new(4., egui::Color32::BLACK),
            );
            painter.line_segment([screen(a), screen(b)], Stroke::new(2., color));
        }
        for point in [self.start, self.end].into_iter().flatten() {
            painter.circle_filled(screen(point), 5., egui::Color32::BLACK);
            painter.circle_filled(screen(point), 3.5, color);
        }
    }
}

impl Reference {
    fn scale(&self) -> Option<f64> {
        let known = self.known_mm.trim().parse::<f64>().ok()?;
        if !(0.01..=10000.).contains(&known) {
            return None;
        }
        Some(known / self.scale.length()?)
    }
    fn estimate(&self) -> Option<f64> {
        Some(self.scale()? * self.measure.length()?)
    }
}

impl Still {
    pub(super) fn mark_reference(&mut self, ui: &mut Ui, size: egui::Vec2) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        self.paint_preview(ui, rect);
        let bounds = vec2(self.crop.width as f32, self.crop.height as f32);
        let zoom = (size / bounds).min_elem();
        let image = Rect::from_center_size(rect.center(), bounds * zoom);
        let r = &mut self.reference;
        if response.clicked() {
            if let Some(p) = response
                .interact_pointer_pos()
                .filter(|p| image.contains(*p))
            {
                let line = if r.measuring {
                    &mut r.measure
                } else {
                    &mut r.scale
                };
                line.point(((p - image.min) / zoom).to_pos2());
            }
        }
        r.scale.paint(ui, image, zoom, egui::Color32::LIGHT_GREEN);
        r.measure.paint(ui, image, zoom, egui::Color32::YELLOW);
        response.on_hover_cursor(egui::CursorIcon::Crosshair);
    }
}

#[derive(Default)]
pub(super) struct Sheet {
    values: [String; 3],
    confirmed: [bool; 3],
}
impl Sheet {
    pub(super) fn invalidate(&mut self) {
        self.confirmed = [false; 3];
    }

    fn validate(&self) -> Result<[f64; 3], &'static str> {
        let [d, h, b] = self
            .values
            .each_ref()
            .map(|v| v.trim().parse::<f64>().unwrap_or(f64::NAN));
        if !(0.1..=1500.).contains(&b) {
            return Err("What is the shaft opening diameter? Measure the bore directly in mm.");
        }
        if !(0.1..=1500.).contains(&d) {
            return Err("What is the outside diameter in mm?");
        }
        if !(0.1..=1500.).contains(&h) {
            return Err("How tall is the knob in mm? Check a side view.");
        }
        if b >= d - 0.1 {
            return Err("The opening must leave material around the shaft.");
        }
        if !self.confirmed.iter().all(|v| *v) {
            return Err("Check each uncertain value against the part, then confirm it.");
        }
        Ok([d, h, b])
    }

    fn drawing(&self, ui: &mut Ui) {
        let width = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(vec2(width, 133.), Sense::hover());
        let painter = ui.painter_at(rect);
        let ink = ui.visuals().text_color();
        let stroke = Stroke::new(1.75, ink);
        let [d, h, b] = self.values.each_ref().map(|v| {
            v.trim()
                .parse::<f32>()
                .ok()
                .filter(|v| (0.1..=1500.).contains(v))
        });
        let radius = (width / 6.).min(39.);
        let front = rect.min + vec2(width * 0.25, 45.);
        let side = rect.min + vec2(width * 0.75, 45.);
        let size = d.zip(h).map_or(vec2(radius * 2., radius), |(x, y)| {
            vec2(x, y) * (2. * radius / x.max(y))
        });
        painter.circle_stroke(front, radius, stroke);
        painter.rect_stroke(
            Rect::from_center_size(side, size),
            0.,
            stroke,
            egui::StrokeKind::Inside,
        );
        if let Some((d, b)) = d.zip(b).filter(|(d, b)| b < d) {
            let bore = Stroke::new(1.75, crate::skin::ORANGE);
            painter.circle_stroke(front, radius * b / d, bore);
            for sign in [-1., 1.] {
                painter.vline(
                    side.x + sign * size.x * 0.5 * b / d,
                    (side.y - size.y / 2.)..=(side.y + size.y / 2.),
                    bore,
                );
            }
        }
        for (i, anchor, tag) in [(0, front, "D"), (1, side, "H"), (2, front, "Bore")] {
            let value = if self.values[i].trim().is_empty() {
                "?"
            } else {
                self.values[i].trim()
            };
            let mark = if self.confirmed[i] {
                ""
            } else {
                " · uncertain"
            };
            painter.text(
                anchor + vec2(0., if i == 2 { 71. } else { 52. }),
                Align2::CENTER_CENTER,
                format!("{tag} {value} mm{mark}"),
                egui::FontId::proportional(13.),
                ink,
            );
        }
    }
}

impl Attachments {
    pub(in crate::desktop) fn start_measurements(&mut self) {
        self.sheet.get_or_insert_with(Default::default);
    }
    pub(in crate::desktop) fn measuring(&self) -> bool {
        self.sheet.is_some()
    }
    pub(in crate::desktop) fn shared_count(&self) -> usize {
        self.photos
            .iter()
            .filter(|s| !self.measuring() || s.reference.shared)
            .count()
    }
    pub(in crate::desktop) fn measurements_ui(
        &mut self,
        ui: &mut Ui,
        provider: &str,
        ready: bool,
    ) -> Option<[f64; 3]> {
        ui.separator();
        let Some(sheet) = &mut self.sheet else {
            if ui.button("Measure a replacement knob locally").clicked() {
                self.start_measurements();
            }
            return None;
        };
        ui.heading("Measure a replacement knob");
        let still = &mut self.photos[self.selected];
        if still.editing {
            ui.label("Finish cropping before marking reference points.");
            return None;
        }
        let r = &mut still.reference;
        let mut retake = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("Photo {} · view", self.selected + 1));
            for (i, label) in ["Front", "Side", "Detail"].iter().enumerate() {
                ui.selectable_value(&mut r.view, i, *label);
            }
            retake = ui.button("Retake this photo").clicked();
        });
        if retake {
            self.remove_photo(self.selected);
            self.add_more();
            return None;
        }
        ui.checkbox(
            &mut r.shared,
            format!("Include this cropped photo if I send this request to {provider}"),
        );
        ui.small("Approval stays local and clears these photos. Send shares only checked crops, chat and project details for a read-only answer. Marks and drawing fields stay local.");
        ui.separator();
        ui.label("Click two points on the photo for each line. Calibrate each view separately using a known distance in the same plane.");
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut r.measuring, false, "Green · known distance");
            ui.add(
                egui::TextEdit::singleline(&mut r.known_mm)
                    .hint_text("mm")
                    .desired_width(76.)
                    .char_limit(12),
            );
            if ui.button("Clear lines").clicked() {
                r.scale = Default::default();
                r.measure = Default::default();
                r.measuring = false;
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut r.measuring, true, "Yellow · measure");
            for (i, label) in LABELS.iter().enumerate() {
                ui.selectable_value(&mut r.feature, i, *label);
            }
        });
        if let Some(mm) = r.estimate() {
            if ui
                .button(format!(
                    "Use estimate · {:.2} mm for {}",
                    mm, LABELS[r.feature]
                ))
                .clicked()
            {
                sheet.values[r.feature] = format!("{mm:.2}");
                sheet.confirmed[r.feature] = false;
            }
        } else if let Some(scale) = r.scale() {
            ui.small(format!(
                "Scale {scale:.4} mm/pixel. Select Yellow and mark two points for an estimate."
            ));
        } else {
            ui.small("Mark two different points and enter the known distance in mm.");
        }
        ui.separator();
        ui.heading("Measured drawing · mm");
        ui.small("Front and side schematic. Perspective can distort estimates. Verify dimensions with calipers.");
        for (i, label) in LABELS.iter().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(*label);
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut sheet.values[i])
                            .desired_width(90.)
                            .hint_text("Unknown")
                            .char_limit(12),
                    );
                    if edit.changed() {
                        sheet.confirmed[i] = false;
                    }
                    let valid = sheet.values[i]
                        .trim()
                        .parse::<f64>()
                        .is_ok_and(|v| (0.1..=1500.).contains(&v));
                    ui.add_enabled(
                        valid,
                        egui::Checkbox::new(&mut sheet.confirmed[i], "Confirmed"),
                    );
                })
            });
        }
        sheet.drawing(ui);
        let calibrated = self.photos.iter().any(|s| s.reference.scale().is_some());
        let dimensions = sheet.validate();
        if let Err(message) = dimensions {
            ui.label(message);
        }
        if !calibrated {
            ui.label("Set a known distance on at least one view before approval.");
        }
        if ui
            .add_enabled(
                ready && calibrated && dimensions.is_ok(),
                egui::Button::new("Approve dimensions and open CAD"),
            )
            .clicked()
        {
            return dimensions.ok();
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reference_needs_known_distance_and_distinct_endpoints() {
        let mut r = Reference {
            known_mm: "20".into(),
            ..Default::default()
        };
        r.scale.point(egui::pos2(10., 10.));
        assert!(r.scale().is_none());
        r.scale.point(egui::pos2(10., 10.));
        assert!(r.scale().is_none());
        r.scale.point(egui::pos2(20., 40.));
        r.scale.point(egui::pos2(100., 40.));
        r.measure.point(egui::pos2(30., 15.));
        r.measure.point(egui::pos2(30., 95.));
        assert_eq!(r.estimate(), Some(20.));
        r.known_mm = "NaN".into();
        assert!(r.estimate().is_none());
    }

    #[test]
    fn missing_bore_requires_direct_measurement_and_confirmation() {
        let mut sheet = Sheet {
            values: ["38".into(), "19".into(), String::new()],
            confirmed: [true, true, false],
        };
        assert!(sheet.validate().unwrap_err().contains("shaft opening"));
        sheet.values[2] = "6.35".into();
        assert!(sheet.validate().is_err());
        sheet.confirmed[2] = true;
        assert_eq!(sheet.validate(), Ok([38., 19., 6.35]));
        sheet.values[2] = "38".into();
        assert!(sheet.validate().is_err());
    }

    #[test]
    fn front_and_side_views_share_only_opted_in_crops_and_clear_on_close() -> Result<()> {
        let photo = media::decode_photo(
            include_bytes!("../../../../../packaging/layerwork.png"),
            &Default::default(),
        )?;
        let mut a = Attachments::default();
        a.start_measurements();
        a.received(Change::Photos(vec![
            ("Front".into(), photo.clone()),
            ("Side".into(), photo),
        ]))?;
        assert!(a.included()?.is_empty());
        a.photos[1].reference.shared = true;
        a.photos[1].crop.width = 10;
        assert_eq!(a.shared_count(), 1);
        let images = a.included()?;
        assert_eq!(images[0].0, "Side");
        assert_eq!(images[0].1.dimensions()[0], 10);
        a.remove_photo(1);
        assert!(a.included()?.is_empty());
        a.clear();
        assert_eq!(a.count(), 0);
        assert!(!a.measuring());
        Ok(())
    }
}
