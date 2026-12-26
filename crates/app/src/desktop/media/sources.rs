//! The active source is local to this picker. Switching from a QR transfer
//! shuts down its listener before another source can change the photo budget.
use super::*;
use crate::desktop::widgets::{hit, rect, text};
use crate::skin::{bold, paint_icon, strong, HOVER, LINE, SELECTED};
use egui::{vec2, Align, Sense, Stroke, Ui};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Source {
    #[default]
    Files,
    Phone,
    Camera,
    Video,
}

impl Source {
    fn button(self, ui: &mut Ui, width: f32, selected: bool) -> bool {
        let (caption, symbol) = match self {
            Self::Files => ("Choose photos", "images"),
            Self::Phone => ("Phone camera", "smartphone"),
            Self::Camera => ("Take photo", "camera"),
            Self::Video => ("Video frames", "film"),
        };
        let compact = width < 220.;
        let height = if compact { 46. } else { 58. };
        let (row, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let response = hit(ui, caption, row, caption);
        if selected || response.hovered() || response.has_focus() {
            ui.painter()
                .rect_filled(row, 10, if selected { SELECTED } else { HOVER });
        }
        let margin = if compact { 22. } else { 33. };
        paint_icon(
            ui,
            row.left_center() + vec2(margin, 0.),
            symbol,
            if compact { 23. } else { 30. },
            INK,
        );
        text(
            ui,
            rect(row, margin * 2., 0., width - 2. * margin - 5., height),
            Align::Min,
            caption,
            bold(if compact { 16. } else { 20. }),
            INK,
        );
        response.clicked()
    }
}

impl Attachments {
    pub(super) fn sources(
        &mut self,
        ui: &mut Ui,
        pick: &mut Option<Pick>,
        log: &diagnostics::Log,
    ) -> Option<Task> {
        let width = ui.available_width();
        let mut job = None;
        if self.slots() == 0 || self.remaining_pixels() == 0 {
            ui.label(strong("Your selection is full", 24.));
            ui.label("Remove a photo before adding another.");
        } else if width >= 770. {
            ui.horizontal_top(|ui| {
                let rail = (width * 0.25).clamp(220., 257.);
                ui.vertical(|ui| {
                    ui.set_width(rail);
                    ui.add_space(12.);
                    job = self.source_menu(ui, rail, pick, log);
                });
                let (line, _) = ui.allocate_exact_size(vec2(3., 340.), Sense::hover());
                ui.painter()
                    .vline(line.center().x, line.y_range(), Stroke::new(1., LINE));
                ui.add_space(10.);
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    let task = self.source_details(ui, pick);
                    job = job.take().or(task);
                });
            });
        } else {
            let button = if width > 354. {
                (width - 12.) / 2.
            } else {
                width
            };
            ui.horizontal_wrapped(|ui| job = self.source_menu(ui, button, pick, log));
            ui.separator();
            job = job.or_else(|| self.source_details(ui, pick));
        }
        if matches!(self.phone, phone::Picker::Waiting { .. }) {
            self.transfer_footer(ui);
        } else if !self.photos.is_empty() && !self.phone_active() {
            ui.separator();
            if action(ui, "Back to photos", "arrow-left", 0., 44., false).clicked() {
                self.back_to_review();
            }
            ui.add_space(12.);
        }
        job
    }

    pub(in crate::desktop) fn back_to_review(&mut self) {
        self.stop_phone();
        self.devices.clear();
        self.adding = false;
        self.source = Source::Files;
    }

    fn source_menu(
        &mut self,
        ui: &mut Ui,
        width: f32,
        pick: &mut Option<Pick>,
        log: &diagnostics::Log,
    ) -> Option<Task> {
        let current = if self.phone_active() {
            Source::Phone
        } else {
            self.source
        };
        for source in [Source::Files, Source::Phone, Source::Camera, Source::Video] {
            if !cfg!(target_os = "linux") && matches!(source, Source::Camera | Source::Video) {
                continue;
            }
            if !source.button(ui, width, source == current) {
                continue;
            }
            if source == Source::Phone && self.phone_active() {
                continue;
            }
            self.stop_phone();
            self.devices.clear();
            self.source = source;
            match source {
                Source::Files => *pick = Some(Pick::AiPhoto),
                Source::Phone => {
                    self.phone_trace = log.start("Receive phone photos");
                    self.open_phone(ui.ctx());
                }
                Source::Camera => {
                    return Some(Box::new(|cancel| {
                        let devices = media::camera_devices()?;
                        match devices.as_slice() {
                            [only] => capture(only, cancel),
                            _ => Ok(Change::Cameras(devices)),
                        }
                    }));
                }
                Source::Video if self.video.is_none() => *pick = Some(Pick::AiVideo),
                Source::Video => {}
            }
        }
        None
    }

    fn source_details(&mut self, ui: &mut Ui, pick: &mut Option<Pick>) -> Option<Task> {
        if self.phone_panel(ui) {
            return None;
        }
        self.phone.feedback(ui);
        if self.source == Source::Video {
            ui.label(strong("Choose video frames", 26.));
            return self.video_controls(ui, pick);
        }
        if !self.devices.is_empty() {
            return self.choose_camera(ui);
        }
        let (symbol, title, tip) = if self.purpose == Purpose::Label {
            (
                "scan-barcode",
                "Keep the label in focus",
                "Show the label and the filament or a swatch for a color estimate.",
            )
        } else {
            (
                "image-plus",
                "Show the part in detail",
                "Include the whole part and a close-up of the area you want to discuss.",
            )
        };
        ui.vertical_centered(|ui| {
            let screen = ui.ctx().screen_rect();
            if screen.width() >= 860. || screen.height() > 800. {
                ui.add_space(22.);
                let (tile, _) = ui.allocate_exact_size(vec2(94., 94.), Sense::hover());
                ui.painter().rect_filled(tile, 18, SELECTED);
                paint_icon(ui, tile.center(), symbol, 56., INK);
            }
            ui.label(strong(
                title,
                if ui.available_width() < 390. {
                    22.
                } else {
                    28.
                },
            ));
            ui.label(tip);
            ui.add_space(10.);
            ui.weak(if self.slots() == 1 {
                "Add one photo. You can crop it before sending.".into()
            } else {
                format!(
                    "Add up to {} photos. You can crop them before sending.",
                    self.slots()
                )
            });
        });
        None
    }

    fn choose_camera(&mut self, ui: &mut egui::Ui) -> Option<Task> {
        let mut work: Option<Task> = None;
        if !self.devices.is_empty() {
            ui.label("Choose a camera to take one photo.");
            let mut close = false;
            ui.horizontal_wrapped(|ui| {
                for (index, path) in self.devices.iter().enumerate() {
                    if ui
                        .button(format!("Camera {}", index + 1))
                        .on_hover_text(path.display().to_string())
                        .clicked()
                    {
                        let device = path.clone();
                        work = Some(Box::new(move |cancel| capture(&device, cancel)));
                        close = true;
                    }
                }
                close |= ui.button("Cancel").clicked();
            });
            if close {
                self.devices.clear();
            }
        }

        work
    }

    fn video_controls(&mut self, ui: &mut egui::Ui, pick: &mut Option<Pick>) -> Option<Task> {
        let mut work: Option<Task> = None;
        let available = self.slots() > 0 && self.remaining_pixels() > 0;
        if ui.button("Choose video").clicked() {
            *pick = Some(Pick::AiVideo);
        }
        ui.weak("Only the selected frames are attached. Video and audio stay local.");
        if let Some(clip) = &self.video {
            ui.label(format!(
                "{} × {} · {} ms",
                clip.width, clip.height, clip.duration_ms
            ));
            ui.horizontal_wrapped(|ui| {
                ui.label("Start");
                ui.add(egui::DragValue::new(&mut self.start).suffix(" ms"));
                ui.label("End");
                ui.add(egui::DragValue::new(&mut self.end).suffix(" ms"));
            });
            field(
                ui,
                "Frame times in ms · up to six, comma-separated",
                &mut self.times,
            );
            if ui
                .add_enabled(available, egui::Button::new("Attach selected frames"))
                .clicked()
            {
                let (start, end, times, video) =
                    (self.start, self.end, self.times.clone(), clip.clone());
                work = Some(Box::new(move |cancel| {
                    let times = times
                        .split(',')
                        .map(|s| s.trim().parse().context("Enter whole milliseconds"))
                        .collect::<Result<Vec<u64>>>()?;
                    Ok(Change::Photos(
                        video
                            .frames(start, end, &times, cancel)?
                            .into_iter()
                            .map(|f| {
                                (
                                    format!("Frame at {:.6} s", f.timestamp_us as f64 / 1_000_000.),
                                    f.photo,
                                )
                            })
                            .collect(),
                    ))
                }));
            }
            if ui.button("Release local clip").clicked() {
                self.video = None;
            }
        }

        work
    }
}
