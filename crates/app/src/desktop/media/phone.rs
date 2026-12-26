//! Phone controls live in the shared picker so label scans and design
//! references go through the same attachment limits, crop and direct send.
use super::*;
use crate::skin::{bold, icon, strong, AMBER, LINE};
use egui::{vec2, Align2, Sense, Stroke, Ui};
use layerwork_phone::{networks, Network, Session};
use qrcode::{Color, QrCode};
use std::time::Duration;

#[derive(Default)]
pub(super) enum Picker {
    #[default]
    Off,
    Choose(Vec<Network>),
    Waiting {
        network: String,
        session: Session<Vec<Photo>>,
        code: egui::TextureHandle,
    },
    Error(String),
}

fn qr_image(url: &str) -> Result<egui::ColorImage> {
    let code = QrCode::new(url)?;
    // Include a four-module white border even with a dark desktop theme.
    let side = code.width() + 8;
    let mut image = egui::ColorImage::new([side; 2], Color32::WHITE);
    for y in 0..code.width() {
        for x in 0..code.width() {
            if code[(x, y)] == Color::Dark {
                image[(x + 4, y + 4)] = Color32::BLACK;
            }
        }
    }
    Ok(image)
}

fn decode(images: &[&[u8]], cancel: &AtomicBool, mut remaining: u64) -> Result<Vec<Photo>> {
    let mut photos = Vec::with_capacity(images.len());
    for bytes in images {
        let photo = media::decode_photo(bytes, cancel)?;
        anyhow::ensure!(
            photo.dimensions().into_iter().all(|n| n <= 2048) && pixels(&photo) <= remaining,
            "Choose a smaller photo"
        );
        remaining -= pixels(&photo);
        photos.push(photo);
    }
    Ok(photos)
}

impl Picker {
    fn listen(ctx: &egui::Context, network: &Network, attachments: &Attachments) -> Result<Self> {
        let remaining = attachments.remaining_pixels();
        let session = Session::start_batch_for(
            network,
            attachments.slots(),
            attachments.purpose,
            move |images, cancel| decode(images, cancel, remaining),
        )?;
        let code = ctx.load_texture(
            "Phone pairing",
            qr_image(session.pairing_url())?,
            egui::TextureOptions::NEAREST,
        );
        Ok(Self::Waiting {
            network: network.label(),
            session,
            code,
        })
    }

    pub(super) fn feedback(&self, ui: &mut egui::Ui) {
        if let Self::Error(text) = self {
            ui.colored_label(ui.visuals().error_fg_color, text);
        }
    }

    fn error(e: anyhow::Error) -> Self {
        Self::Error(e.to_string())
    }
}

impl Attachments {
    pub(in crate::desktop) fn phone_active(&self) -> bool {
        matches!(self.phone, Picker::Choose(_) | Picker::Waiting { .. })
    }

    #[cfg(test)]
    pub(in crate::desktop) fn simulate_network_choice(&mut self) {
        // Do not enumerate real networks or open a port in desktop tests.
        self.phone = Picker::Choose(vec![]);
    }

    pub(in crate::desktop) fn stop_phone(&mut self) {
        if self.phone_active() {
            self.phone_trace
                .cancel("Phone transfer stopped before receiving a photo");
        }
        self.phone_trace = Default::default();
        self.phone = Picker::Off;
        if self.source == sources::Source::Phone {
            self.source = sources::Source::Files;
        }
    }

    fn pairing(&self, picker: Result<Picker>) -> Picker {
        match picker {
            Ok(state) => {
                self.phone_trace
                    .progress(if matches!(state, Picker::Choose(_)) {
                        "Waiting for a local network selection"
                    } else {
                        "Ready for phone photos"
                    });
                state
            }
            Err(error) => {
                self.phone_trace.failed(&error);
                Picker::error(error)
            }
        }
    }

    pub(super) fn open_phone(&mut self, ctx: &egui::Context) {
        self.phone = if self.slots() == 0 || self.remaining_pixels() == 0 {
            self.phone_trace
                .blocked("Attachment count or total pixel limit reached");
            Picker::Error("Remove a still before adding another photo.".into())
        } else {
            self.pairing(networks().and_then(|options| match options.as_slice() {
                [network] => Picker::listen(ctx, network, self),
                _ => Ok(Picker::Choose(options)),
            }))
        };
    }

    pub(super) fn poll_phone(&mut self) -> Option<usize> {
        let Picker::Waiting { session, .. } = &self.phone else {
            return None;
        };
        let result = session.poll()?;
        self.phone = Picker::Off;
        self.receive_phone(result)
    }

    fn receive_phone(&mut self, result: Result<Vec<Photo>>) -> Option<usize> {
        let index = self.photos.len();
        let trace = std::mem::take(&mut self.phone_trace);
        match result.and_then(|photos| {
            let data = photos
                .into_iter()
                .map(|photo| ("Phone camera".into(), photo))
                .collect();
            self.received(Change::Photos(data))
        }) {
            Ok(()) => {
                trace.succeed(if self.photos.len() == index + 1 {
                    "Phone photo attached locally"
                } else {
                    "Phone photos attached locally"
                });
                Some(index)
            }
            Err(e) => {
                trace.failed(&e);
                self.phone = Picker::error(e);
                None
            }
        }
    }

    /// The receiver never holds an egui handle or sees a desktop project.
    pub(super) fn phone_panel(&mut self, ui: &mut egui::Ui) -> bool {
        match &self.phone {
            Picker::Off | Picker::Error(_) => return false,
            Picker::Choose(options) => {
                ui.heading("Which network does your phone share?");
                ui.label("Choose this computer’s Wi-Fi or Ethernet connection. Use a trusted private network.");
                for network in options {
                    if ui.button(network.label()).clicked() {
                        self.phone = self.pairing(Picker::listen(ui.ctx(), network, self));
                        return true;
                    }
                }
                if ui.button("Cancel").clicked() {
                    self.stop_phone();
                }
            }
            Picker::Waiting {
                network,
                code,
                session,
            } => {
                ui.ctx().request_repaint_after(Duration::from_millis(300));
                let seconds = session.remaining().as_secs_f64().ceil() as u64;
                pairing_guide(ui, code, seconds, self.slots(), network);
            }
        }
        true
    }

    pub(super) fn transfer_footer(&mut self, ui: &mut Ui) {
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(icon("info", 23.));
            ui.label("One transfer only");
            let width = ui.available_width();
            if width > 260. {
                ui.add_space(width - 252.);
            }
            if action(ui, "Stop phone camera", "", 238., 49., true).clicked() {
                self.stop_phone();
            }
        });
    }
}

fn pairing_guide(
    ui: &mut Ui,
    code: &egui::TextureHandle,
    seconds: u64,
    slots: usize,
    network: &str,
) {
    let wide = ui.available_width() >= 568.;
    ui.add_space(8.);
    ui.label(strong("Scan with your phone", if wide { 32. } else { 25. }));
    ui.add_space(5.);
    let qr = |ui: &mut Ui| {
        // Align every module to physical pixels, including at fractional DPI.
        let modules = code.size_vec2().x;
        let dpi = ui.ctx().pixels_per_point();
        let scale = (ui.available_width().min(236.) * dpi / modules)
            .floor()
            .max(1.);
        let size = code.size_vec2() * (scale / dpi);
        egui::Frame::new()
            .corner_radius(16)
            .stroke(Stroke::new(1., LINE))
            .fill(Color32::WHITE)
            .inner_margin(6)
            .show(ui, |ui| {
                ui.image((code.id(), size));
            });
        ui.label(strong(
            format!(
                "{}  Expires in {}:{:02}",
                crate::skin::glyph("clock"),
                seconds / 60,
                seconds % 60
            ),
            18.,
        ));
    };
    let steps = |ui: &mut Ui| {
        let tip = if slots == 1 {
            "Take or choose one photo.".to_owned()
        } else {
            format!("Take or choose up to {slots} photos.")
        };
        for (i, label) in [
            "Join the same private network.",
            "Scan the code and open the link.",
            &tip,
        ]
        .into_iter()
        .enumerate()
        {
            ui.horizontal(|ui| {
                let (marker, _) = ui.allocate_exact_size(vec2(43., 43.), Sense::hover());
                ui.painter()
                    .circle_stroke(marker.center(), 19., Stroke::new(3., AMBER));
                ui.painter().text(
                    marker.center(),
                    Align2::CENTER_CENTER,
                    i + 1,
                    bold(23.),
                    INK,
                );
                ui.add(
                    egui::Label::new(RichText::new(label).size(if wide { 20. } else { 17. }))
                        .wrap(),
                );
            });
        }
        ui.add_space(5.);
        ui.weak("Use a trusted network. Keep this code private.");
        ui.add(egui::Label::new(RichText::new(network).small()).truncate());
    };
    if wide {
        ui.horizontal_top(|ui| {
            ui.vertical_centered(|ui| {
                ui.set_width(258.);
                qr(ui);
            });
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                steps(ui);
            });
        });
    } else {
        ui.vertical_centered(qr);
        steps(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Result<Photo> {
        media::decode_photo(
            include_bytes!("../../../../../packaging/layerwork.png"),
            &AtomicBool::new(false),
        )
    }

    #[test]
    fn phone_still_is_attached_once_and_respects_the_existing_limits() -> Result<()> {
        let mut picker = Attachments::default();
        let input = fixture()?;
        let jpeg = input.jpeg()?;
        let cancel = AtomicBool::new(false);
        let received = decode(&[&jpeg], &cancel, pixels(&input))?;
        assert_eq!(picker.receive_phone(Ok(received)), Some(0));
        assert_eq!(picker.photos[0].label, "Phone camera");
        assert_eq!(encode(&picker.included()?)?.len(), 1);
        assert!(decode(&[&jpeg], &cancel, pixels(&input) - 1).is_err());
        assert!(decode(&[&jpeg], &AtomicBool::new(true), u64::MAX).is_err());
        assert!(decode(&[b"not a photo"], &cancel, u64::MAX).is_err());
        assert!(decode(&[&[0xff, 0xd8, 0xff]], &cancel, u64::MAX).is_err());
        for index in 1..8 {
            assert_eq!(picker.receive_phone(Ok(vec![input.clone()])), Some(index));
        }
        assert_eq!(picker.included()?.len(), 8);
        assert_eq!(picker.receive_phone(Ok(vec![input])), None);
        assert_eq!(picker.photos.len(), 8);
        picker.open_phone(&egui::Context::default());
        assert!(matches!(picker.phone, Picker::Error(_)));
        picker.clear();
        assert!(picker.included()?.is_empty());
        assert!(matches!(picker.phone, Picker::Off));
        Ok(())
    }

    #[test]
    fn batch_attaches_every_photo_in_order_or_none() -> Result<()> {
        let mut a = Attachments::default();
        let p = fixture()?;
        let full = p.jpeg()?;
        let corner = p
            .crop(Crop {
                x: 0,
                y: 0,
                width: 24,
                height: 18,
            })?
            .jpeg()?;
        let group = [corner.as_slice(), full.as_slice()];
        let cancel = AtomicBool::new(false);
        let budget = pixels(&p) + 24 * 18;
        assert!(decode(&group, &cancel, budget - 1).is_err());
        assert!(decode(&[&full, b"invalid"], &cancel, budget).is_err());
        a.received(Change::Photos(vec![("Photo".into(), p.clone())]))?;
        assert_eq!(a.receive_phone(decode(&group, &cancel, budget)), Some(1));
        let photos = a.included()?;
        assert_eq!(photos.len(), 3);
        assert_eq!(photos[1].1.dimensions(), [24, 18]);
        assert_eq!(photos[2].1.dimensions(), p.dimensions());
        assert_eq!(a.slots(), 5);
        assert_eq!(a.receive_phone(Ok(vec![p; 6])), None);
        assert_eq!(a.included()?.len(), 3);
        Ok(())
    }

    #[test]
    fn transfer_log_distinguishes_cancel_expiry_and_success_without_pairing_data() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let log = diagnostics::Log::new(folder.path().join("logs"));
        log.set_enabled(true)?;
        let mut picker = Attachments {
            phone_trace: log.start("Receive phone photo"),
            ..Default::default()
        };
        picker.simulate_network_choice();
        picker.stop_phone();
        picker.phone_trace = log.start("Receive phone photo");
        picker.receive_phone(Err(anyhow!(
            "Phone camera expired. Private pairing details"
        )));
        picker.phone_trace = log.start("Receive phone photo");
        picker.receive_phone(Ok(vec![fixture()?]));
        picker.phone_trace = log.start("Receive phone photos");
        picker.receive_phone(Ok(vec![fixture()?, fixture()?]));
        let raw = log.read()?;
        assert!(raw.contains("canceled"));
        assert!(raw.contains("expired"));
        assert!(raw.contains("Phone photo attached locally"));
        assert!(raw.contains("Phone photos attached locally"));
        assert!(!raw.contains("Private pairing details"));
        Ok(())
    }

    #[test]
    fn pairing_code_has_a_full_white_quiet_zone() -> Result<()> {
        let qr = qr_image(&format!(
            "http://192.168.1.12:12345/{}#{}",
            "a".repeat(22),
            "b".repeat(43)
        ))?;
        let [w, h] = qr.size;
        assert_eq!(w, h);
        assert_eq!(qr[(4, 4)], Color32::BLACK);
        for i in 0..w {
            for n in 0..4 {
                for point in [(i, n), (n, i), (w - 1 - n, i), (i, h - 1 - n)] {
                    assert_eq!(qr[point], Color32::WHITE);
                }
            }
        }
        Ok(())
    }
}
