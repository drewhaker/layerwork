use super::*;
use crate::skin::action;
use layerwork_chatgpt::Image;
use layerwork_media::{self as media, Crop, Photo, Video};
use layerwork_phone::{Purpose, MAX_PHOTOS};
use std::sync::atomic::AtomicBool;

mod crop;
mod phone;
mod review;

pub(super) enum Change {
    Photos(Vec<(String, Photo)>),
    Video(Video),
    Cameras(Vec<PathBuf>),
    Evidence(Photo),
}
pub(super) type Task = Box<dyn FnOnce(&AtomicBool) -> Result<Change> + Send>;

fn capture(device: &Path, cancel: &AtomicBool) -> Result<Change> {
    Ok(Change::Photos(vec![(
        "Camera".into(),
        media::capture(device, cancel)?,
    )]))
}

#[derive(Default)]
pub(super) struct Attachments {
    purpose: Purpose,
    photos: Vec<Still>,
    selected: usize,
    scroll_to_selected: bool,
    adding: bool,
    video: Option<Video>,
    start: u64,
    end: u64,
    times: String,
    devices: Vec<PathBuf>,
    phone: phone::Picker,
    phone_trace: diagnostics::Trace,
    pub evidence: Option<Still>,
}
pub(super) struct Still {
    label: String,
    photo: Photo,
    crop: Crop,
    editing: bool,
    drag: Option<crop::Drag>,
    texture: Option<egui::TextureHandle>,
}
impl Still {
    pub(super) fn new(label: String, photo: Photo) -> Self {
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
            editing: false,
            drag: None,
            texture: None,
        }
    }
    fn complete(&self) -> bool {
        self.crop.x == 0
            && self.crop.y == 0
            && [self.crop.width, self.crop.height] == self.photo.dimensions()
    }
    fn texture(&mut self, ui: &egui::Ui) -> &egui::TextureHandle {
        self.texture.get_or_insert_with(|| {
            let t = self.photo.thumbnail(1024);
            let pixels = egui::ColorImage::from_rgba_unmultiplied(
                [t.width as usize, t.height as usize],
                &t.rgba,
            );
            ui.ctx()
                .load_texture("local preview", pixels, Default::default())
        })
    }

    /// Show exactly the selected pixels, with letterboxing for a different aspect ratio.
    pub(super) fn draw_preview(&mut self, ui: &mut egui::Ui, size: egui::Vec2) {
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        self.paint_preview(ui, rect);
    }

    fn paint_preview(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        if !ui.is_rect_visible(rect) {
            return;
        }
        let [width, height] = self.photo.dimensions();
        let c = self.crop;
        let uv = egui::Rect::from_min_max(
            egui::pos2(c.x as f32 / width as f32, c.y as f32 / height as f32),
            egui::pos2(
                (c.x + c.width) as f32 / width as f32,
                (c.y + c.height) as f32 / height as f32,
            ),
        );
        let size = egui::vec2(c.width as f32, c.height as f32);
        let scale = (rect.size() / size).min_elem();
        let image_rect = egui::Rect::from_center_size(rect.center(), size * scale);
        ui.painter()
            .rect_filled(rect, 7., ui.visuals().faint_bg_color);
        egui::Image::new((self.texture(ui).id(), image_rect.size()))
            .uv(uv)
            .corner_radius(7)
            .paint_at(ui, image_rect);
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui) {
        let [w, h] = self.photo.dimensions();
        ui.label(format!("{} · {w} × {h} pixels", self.label));
        let size = egui::vec2(w as f32, h as f32);
        let factor = (ui.available_width() / size.x).min(320. / size.y).min(1.);
        self.draw_preview(ui, size * factor);
    }
}

fn drag_crop(display: egui::Rect, [w, h]: [u32; 2], a: egui::Pos2, b: egui::Pos2) -> Crop {
    let selection = egui::Rect::from_two_pos(display.clamp(a), display.clamp(b));
    let scale = egui::vec2(w as f32, h as f32) / display.size();
    let min = (selection.min - display.min) * scale;
    let max = (selection.max - display.min) * scale;
    let x = (min.x.floor() as u32).min(w - 1);
    let y = (min.y.floor() as u32).min(h - 1);
    Crop {
        x,
        y,
        width: (max.x.ceil() as u32).clamp(x + 1, w) - x,
        height: (max.y.ceil() as u32).clamp(y + 1, h) - y,
    }
}

impl Attachments {
    pub(super) fn label_scan() -> Self {
        Self {
            purpose: Purpose::Label,
            ..Default::default()
        }
    }

    fn slots(&self) -> usize {
        MAX_PHOTOS.saturating_sub(self.photos.len())
    }

    fn remaining_pixels(&self) -> u64 {
        64_000_000 - self.photos.iter().map(|s| pixels(&s.photo)).sum::<u64>()
    }

    pub(super) fn load_photos(&self, paths: Vec<String>) -> Task {
        let slots = self.slots();
        let mut remaining = self.remaining_pixels();
        Box::new(move |cancel| {
            anyhow::ensure!(
                paths.len() <= slots,
                "Remove another attachment to keep at most eight stills"
            );
            let mut data = Vec::with_capacity(paths.len());
            for path in paths {
                let photo = media::load_photo(Path::new(&path), cancel)?;
                remaining = remaining
                    .checked_sub(pixels(&photo))
                    .context("Reduce the total resolution of these images")?;
                data.push(("Photo".into(), photo));
            }
            Ok(Change::Photos(data))
        })
    }

    pub(super) fn received(&mut self, change: Change) -> Result<()> {
        match change {
            Change::Photos(data) => {
                anyhow::ensure!(
                    data.len() <= self.slots(),
                    "Remove another attachment to keep at most eight stills"
                );
                anyhow::ensure!(
                    data.iter().map(|(_, p)| pixels(p)).sum::<u64>() <= self.remaining_pixels(),
                    "Reduce the total resolution of these images"
                );
                if !data.is_empty() {
                    self.selected = self.count();
                    self.scroll_to_selected = self.selected != 0;
                    self.adding = false;
                }
                self.photos
                    .extend(data.into_iter().map(|(label, p)| Still::new(label, p)));
            }
            Change::Video(v) => {
                self.start = 0;
                self.end = v.duration_ms;
                self.times = "0".into();
                self.video = Some(v);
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
    pub(super) fn count(&self) -> usize {
        self.photos.len()
    }

    pub(super) fn reviewing(&self) -> bool {
        self.count() > 0 && !self.adding && !self.phone_active()
    }

    /// Take precisely the visible selection. The immutable Photo views share
    /// storage, and jpeg() renders only the chosen area on the worker.
    pub(super) fn included(&self) -> Result<Vec<(String, Photo)>> {
        anyhow::ensure!(
            !self.phone_active(),
            "Finish or cancel the phone transfer before sending."
        );
        self.photos
            .iter()
            .map(|s| Ok((s.label.clone(), s.photo.crop(s.crop)?)))
            .collect()
    }

    /// A label saved as local evidence is independent of chat attachments.
    pub(super) fn clear(&mut self) {
        self.stop_phone();
        *self = Self {
            purpose: self.purpose,
            evidence: self.evidence.take(),
            ..Default::default()
        };
    }

    fn sources(
        &mut self,
        ui: &mut egui::Ui,
        pick: &mut Option<Pick>,
        log: &diagnostics::Log,
    ) -> Option<Task> {
        let mut work: Option<Task> = None;
        let count = if cfg!(target_os = "linux") { 3. } else { 2. };
        let width = (ui.available_width() - ui.spacing().item_spacing.x * (count - 1.)) / count;
        let mut buttons = |ui: &mut egui::Ui, width: f32| {
            if action(ui, "Choose photos", "images", width, 43., true).clicked() {
                self.devices.clear();
                *pick = Some(Pick::AiPhoto);
            }
            if action(ui, "Phone camera", "smartphone", width, 43., false).clicked() {
                self.devices.clear();
                self.phone_trace = log.start("Receive phone photos");
                self.open_phone(ui.ctx());
            }
            if cfg!(target_os = "linux")
                && action(ui, "Take photo", "camera", width, 43., false)
                    .on_hover_text("Take a photo with a connected camera")
                    .clicked()
            {
                self.devices.clear();
                work = Some(Box::new(|cancel| {
                    let devices = media::camera_devices()?;
                    match devices.as_slice() {
                        [only] => capture(only, cancel),
                        _ => Ok(Change::Cameras(devices)),
                    }
                }));
            }
        };
        if width >= 190. {
            ui.horizontal(|ui| buttons(ui, width));
        } else {
            buttons(ui, ui.available_width());
        }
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

    pub(super) fn ui(
        &mut self,
        ui: &mut egui::Ui,
        pick: &mut Option<Pick>,
        log: &diagnostics::Log,
    ) -> Option<Task> {
        self.poll_phone();
        if self.reviewing() {
            self.review_photos(ui);
            return None;
        }
        if self.phone_panel(ui) {
            return None;
        }
        let available = self.slots() > 0 && self.remaining_pixels() > 0;
        let mut work = ui
            .add_enabled_ui(available, |ui| self.sources(ui, pick, log))
            .inner;
        if self.phone_active() {
            ui.ctx().request_repaint();
            return None;
        }
        self.phone.feedback(ui);
        if cfg!(target_os = "linux") {
            ui.collapsing("Choose frames from a video", |ui| {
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
        }
        if self.photos.is_empty() {
            ui.weak(format!(
                "Add up to {MAX_PHOTOS} photos. You can crop or remove each one before sending."
            ));
        } else if action(ui, "Back to photos", "arrow-left", 0., 44., false).clicked() {
            self.adding = false;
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
    fn dragging_a_crop_in_either_direction_stays_in_the_visible_image() {
        let display = egui::Rect::from_min_size(egui::pos2(10., 20.), egui::vec2(100., 50.));
        let a = egui::pos2(60., 45.);
        let b = egui::pos2(112., 92.);
        let expected = Crop {
            x: 100,
            y: 50,
            width: 100,
            height: 50,
        };
        assert_eq!(drag_crop(display, [200, 100], a, b), expected);
        assert_eq!(drag_crop(display, [200, 100], b, a), expected);
        assert_eq!(
            drag_crop(display, [200, 100], b, b),
            Crop {
                x: 199,
                y: 99,
                width: 1,
                height: 1
            }
        );
    }

    fn photo() -> Result<Photo> {
        media::decode_photo(
            include_bytes!("../../../../packaging/layerwork.png"),
            &Default::default(),
        )
    }

    #[test]
    fn selected_stills_and_visible_crops_are_included_until_removed_or_sent() -> Result<()> {
        let mut a = Attachments::default();
        let photo = photo()?;
        a.received(Change::Photos(vec![
            ("Frame at 1.5 s".into(), photo.clone()),
            ("Photo".into(), photo.clone()),
            ("Camera".into(), photo.clone()),
        ]))?;
        assert_eq!(a.count(), 3);
        assert_eq!(a.included()?.len(), 3);
        a.photos.remove(1);
        a.photos[0].crop = Crop {
            x: 4,
            y: 7,
            width: 30,
            height: 22,
        };
        let stills = a.included()?;
        assert_eq!(stills.len(), 2);
        assert_eq!(stills[0].0, "Frame at 1.5 s");
        assert_eq!(stills[1].0, "Camera");
        let encoded = encode(&stills)?;
        assert_eq!(encoded[0].mime, "image/jpeg");
        assert_eq!(
            media::decode_photo(&encoded[0].bytes, &Default::default())?.dimensions(),
            [30, 22]
        );
        // Closing and reopening the editor retains the visible selection.
        a.photos[0].editing = false;
        assert_eq!(a.included()?[0].1.dimensions(), [30, 22]);
        a.photos[0].editing = true;
        a.photos[0].crop.width = 10;
        assert_eq!(a.included()?[0].1.dimensions(), [10, 22]);
        a.photos[0].crop.width = photo.dimensions()[0];
        assert!(a.included().is_err());
        a.clear();
        assert!(a.included()?.is_empty());
        Ok(())
    }

    #[test]
    fn chosen_photos_attach_together_without_filenames() -> Result<()> {
        let mut a = Attachments::default();
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/layerwork.png");
        let path = path.to_string_lossy().into_owned();
        let cancel = AtomicBool::new(false);
        let task = a.load_photos(vec![path.clone(), path.clone()]);
        a.received(task(&cancel)?)?;
        let photos = a.included()?;
        assert_eq!(photos.len(), 2);
        assert!(photos.iter().all(|(label, _)| label == "Photo"));
        assert_eq!(encode(&photos)?[0].mime, "image/jpeg");
        let gone = tempfile::tempdir()?
            .path()
            .join("missing.jpg")
            .to_string_lossy()
            .into_owned();
        assert!(a.load_photos(vec![path.clone(), gone.clone()])(&cancel).is_err());
        assert!(a.load_photos(vec![path])(&AtomicBool::new(true)).is_err());
        let Err(err) = a.load_photos(vec![gone; MAX_PHOTOS - 1])(&cancel) else {
            panic!("Over-capacity selection was accepted");
        };
        assert!(err.to_string().contains("at most eight"));
        assert_eq!(a.count(), 2);
        Ok(())
    }

    #[test]
    fn saved_local_evidence_stays_separate_from_attachments() -> Result<()> {
        let mut a = Attachments::default();
        a.received(Change::Evidence(photo()?))?;
        assert!(a.included()?.is_empty());
        a.clear();
        assert!(a.evidence.is_some());
        assert!(a.included()?.is_empty());
        Ok(())
    }
}
