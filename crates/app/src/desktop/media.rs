use super::*;
use layerwork_chatgpt::Image;
use layerwork_media::{self as media, Crop, Photo, Video};
use std::sync::atomic::AtomicBool;

mod phone;

pub(super) enum Change {
    Photos(Vec<(String, Photo)>),
    Crop(usize, Photo),
    Video(Video),
    Cameras(Vec<PathBuf>),
    Evidence(Photo),
}
pub(super) type Task = Box<dyn FnOnce(&AtomicBool) -> Result<Change> + Send>;
#[derive(Default)]
pub(super) struct Attachments {
    pub path: String,
    pub clip_path: String,
    photos: Vec<Still>,
    video: Option<Video>,
    start: u64,
    end: u64,
    times: String,
    devices: Vec<PathBuf>,
    phone: phone::Picker,
    pub evidence: Option<Still>,
}
pub(super) struct Still {
    label: String,
    photo: Photo,
    crop: Crop,
    include: bool,
    texture: Option<egui::TextureHandle>,
}
impl Still {
    fn new(label: String, photo: Photo) -> Self {
        let [width, height] = photo.dimensions();
        Self {
            label,
            photo,
            crop: Crop {
                x: 0,
                y: 0,
                width,
                height,
            },
            include: false,
            texture: None,
        }
    }
    fn complete(&self) -> bool {
        self.crop.x == 0
            && self.crop.y == 0
            && [self.crop.width, self.crop.height] == self.photo.dimensions()
    }
    pub(super) fn show(&mut self, ui: &mut egui::Ui) {
        let image = self.texture.get_or_insert_with(|| {
            let t = self.photo.thumbnail(576);
            let pixels = egui::ColorImage::from_rgba_unmultiplied(
                [t.width as usize, t.height as usize],
                &t.rgba,
            );
            ui.ctx()
                .load_texture("local preview", pixels, Default::default())
        });
        let [w, h] = self.photo.dimensions();
        ui.label(format!("{} · {w} × {h} pixels", self.label));
        let size = image.size_vec2();
        let factor = (ui.available_width() / size.x).min(320. / size.y).min(1.);
        let display = ui.image((image.id(), size * factor)).rect;
        if !self.complete() {
            let x = display.width() / w as f32;
            let y = display.height() / h as f32;
            let clip = egui::Rect::from_min_size(
                display.min + egui::vec2(x * self.crop.x as f32, y * self.crop.y as f32),
                egui::vec2(x * self.crop.width as f32, y * self.crop.height as f32),
            );
            ui.painter().rect_stroke(
                clip,
                1.,
                egui::Stroke::new(2., Color32::YELLOW),
                egui::StrokeKind::Inside,
            );
        }
    }
}

impl Attachments {
    fn remaining_pixels(&self) -> u64 {
        64_000_000 - self.photos.iter().map(|s| pixels(&s.photo)).sum::<u64>()
    }

    pub(super) fn received(&mut self, change: Change) -> Result<()> {
        match change {
            Change::Photos(data) => {
                anyhow::ensure!(
                    self.photos.len() + data.len() <= 8,
                    "Remove another attachment to keep at most eight stills"
                );
                anyhow::ensure!(
                    data.iter().map(|(_, p)| pixels(p)).sum::<u64>() <= self.remaining_pixels(),
                    "Reduce the total resolution of these images"
                );
                self.photos
                    .extend(data.into_iter().map(|(label, p)| Still::new(label, p)));
            }
            Change::Video(v) => {
                self.start = 0;
                self.end = v.duration_ms;
                self.times = "0".into();
                self.video = Some(v);
            }
            Change::Crop(i, photo) => {
                let s = self.photos.get_mut(i).context("Reopen the photo")?;
                *s = Still::new(s.label.clone(), photo);
            }
            Change::Cameras(devices) => {
                self.devices = devices;
                anyhow::ensure!(
                    !self.devices.is_empty(),
                    "No camera detected. Choose a local photo."
                );
            }
            Change::Evidence(p) => self.evidence = Some(Still::new("Local evidence".into(), p)),
        }
        Ok(())
    }
    pub(super) fn approved(&self) -> Vec<(String, Photo)> {
        self.photos
            .iter()
            .filter(|s| s.include && s.complete())
            .map(|s| (s.label.clone(), s.photo.clone()))
            .collect()
    }
    pub(super) fn clear_consent(&mut self) {
        self.stop_phone();
        for s in &mut self.photos {
            s.include = false;
        }
    }
    pub(super) fn ui(&mut self, ui: &mut egui::Ui, pick: &mut Option<Pick>) -> Option<Task> {
        let arrival = self.poll_phone();
        if self.phone_panel(ui) {
            return None;
        }
        let mut work: Option<Task> = None;
        ui.heading("Local attachments");
        ui.label(
            "Review crops and timestamps. Only checked stills are included in the next request.",
        );
        field(ui, "Photo path", &mut self.path);
        ui.horizontal_wrapped(|ui| {
            if ui.button("Browse photo").clicked() {
                *pick = Some(Pick::AiPhoto);
            }
            if ui.button("Load photo").clicked() {
                let path = PathBuf::from(&self.path);
                work = Some(Box::new(move |cancel| {
                    Ok(Change::Photos(vec![(
                        "Photo".into(),
                        media::load_photo(&path, cancel)?,
                    )]))
                }));
            }
            if ui.button("List cameras").clicked() {
                work = Some(Box::new(|_| Ok(Change::Cameras(media::camera_devices()?))));
            }
            if ui.button("Use phone camera").clicked() {
                self.open_phone(ui.ctx());
            }
        });
        self.phone.feedback(ui);
        for device in &self.devices {
            if ui
                .button(format!("Capture one still · {}", device.display()))
                .clicked()
            {
                let path = device.clone();
                work = Some(Box::new(move |cancel| {
                    Ok(Change::Photos(vec![(
                        "Camera".into(),
                        media::capture(&path, cancel)?,
                    )]))
                }));
            }
        }
        ui.collapsing("Trim a video and choose frames", |ui| {
            field(ui, "Video path", &mut self.clip_path);
            ui.horizontal_wrapped(|ui| {
                if ui.button("Browse video").clicked() {
                    *pick = Some(Pick::AiVideo);
                }
                if ui.button("Inspect locally").clicked() {
                    let path = PathBuf::from(&self.clip_path);
                    work = Some(Box::new(move |cancel| {
                        Ok(Change::Video(media::inspect_video(&path, cancel)?))
                    }));
                }
            });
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
                if ui.button("Preview selected frames").clicked() {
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
                                        format!(
                                            "Frame at {:.6} s",
                                            f.timestamp_us as f64 / 1_000_000.
                                        ),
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
        });
        let mut remove = None;
        for (i, s) in self.photos.iter_mut().enumerate() {
            ui.separator();
            if arrival == Some(i) {
                ui.scroll_to_cursor(Some(egui::Align::Min));
            }
            ui.push_id(i, |ui| {
                s.show(ui);
                let [width, height] = s.photo.dimensions();
                ui.horizontal_wrapped(|ui| {
                    ui.label("Left");
                    ui.add(egui::DragValue::new(&mut s.crop.x).range(0..=width - 1));
                    ui.label("Top");
                    ui.add(egui::DragValue::new(&mut s.crop.y).range(0..=height - 1));
                    ui.label("Width");
                    ui.add(egui::DragValue::new(&mut s.crop.width).range(1..=width - s.crop.x));
                    ui.label("Height");
                    ui.add(egui::DragValue::new(&mut s.crop.height).range(1..=height - s.crop.y));
                });
                if !s.complete() {
                    s.include = false;
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Preview crop").clicked() {
                            let (p, c) = (s.photo.clone(), s.crop);
                            work = Some(Box::new(move |_| Ok(Change::Crop(i, p.crop(c)?))));
                        }
                        if ui.button("Reset rectangle").clicked() {
                            s.crop = Crop {
                                x: 0,
                                y: 0,
                                width,
                                height,
                            };
                        }
                    });
                } else {
                    ui.checkbox(&mut s.include, "Include this still in my request");
                }
                if ui.button("Remove still").clicked() {
                    remove = Some(i);
                }
            });
        }
        if let Some(i) = remove {
            self.photos.remove(i);
        }
        work
    }
}
fn pixels(photo: &Photo) -> u64 {
    let [w, h] = photo.dimensions();
    u64::from(w) * u64::from(h)
}

pub(super) fn encode(photos: &[(String, Photo)]) -> Result<Vec<Image>> {
    let mut size = 0;
    let mut images = Vec::new();
    for (_, p) in photos {
        let bytes = p.jpeg()?;
        size += bytes.len();
        anyhow::ensure!(
            size <= 16 * 1024 * 1024,
            "Choose fewer stills or smaller crops to stay within 16 MiB"
        );
        images.push(Image {
            mime: "image/jpeg".into(),
            bytes,
        });
    }
    Ok(images)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changed_crops_and_unchecked_frames_do_not_leave_the_computer() -> Result<()> {
        let mut a = Attachments::default();
        let photo = media::decode_photo(
            include_bytes!("../../../../packaging/layerwork.png"),
            &Default::default(),
        )?;
        a.received(Change::Photos(vec![
            ("Frame at 1.5 s".into(), photo.clone()),
            ("Private".into(), photo.clone()),
        ]))?;
        assert!(a.approved().is_empty());
        a.photos[0].include = true;
        a.photos[0].crop.width = 30;
        assert!(a.approved().is_empty());
        a.received(Change::Crop(0, photo.crop(a.photos[0].crop)?))?;
        assert!(a.approved().is_empty());
        a.photos[0].include = true;
        let encoded = encode(&a.approved())?;
        assert_eq!(encoded.len(), 1);
        assert_eq!(
            media::decode_photo(&encoded[0].bytes, &Default::default())?.dimensions()[0],
            30
        );
        a.clear_consent();
        assert!(a.approved().is_empty());
        Ok(())
    }
}
