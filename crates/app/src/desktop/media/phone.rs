//! Phone controls live in the shared picker so label scans and design
//! references go through the same attachment limits, crop and direct send.
use super::*;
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
        session: Session<Photo>,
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

fn decode(bytes: &[u8], cancel: &AtomicBool, remaining: u64) -> Result<Photo> {
    anyhow::ensure!(
        bytes.starts_with(&[0xff, 0xd8, 0xff]),
        "Expected a JPEG photo"
    );
    let photo = media::decode_photo(bytes, cancel)?;
    anyhow::ensure!(
        photo.dimensions().into_iter().all(|n| n <= 2048) && pixels(&photo) <= remaining,
        "Choose a smaller photo"
    );
    Ok(photo)
}

impl Picker {
    fn listen(ctx: &egui::Context, network: &Network, remaining: u64) -> Result<Self> {
        let session = Session::start(network, move |bytes, cancel| {
            decode(bytes, cancel, remaining)
        })?;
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
    }

    fn pairing(&self, picker: Result<Picker>) -> Picker {
        match picker {
            Ok(state) => {
                self.phone_trace
                    .progress(if matches!(state, Picker::Choose(_)) {
                        "Waiting for a local network selection"
                    } else {
                        "Ready for a single phone photo"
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
        self.phone = if self.photos.len() >= 8 || self.remaining_pixels() == 0 {
            self.phone_trace
                .blocked("Attachment count or total pixel limit reached");
            Picker::Error("Remove a still before adding another photo.".into())
        } else {
            self.pairing(networks().and_then(|options| match options.as_slice() {
                [network] => Picker::listen(ctx, network, self.remaining_pixels()),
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

    fn receive_phone(&mut self, result: Result<Photo>) -> Option<usize> {
        let index = self.photos.len();
        let trace = std::mem::take(&mut self.phone_trace);
        match result
            .and_then(|photo| self.received(Change::Photos(vec![("Phone camera".into(), photo)])))
        {
            Ok(()) => {
                trace.succeed("Phone photo attached locally");
                Some(index)
            }
            Err(e) => {
                trace.failed(&e);
                self.phone = Picker::error(e);
                None
            }
        }
    }

    /// While pairing, keep the other media controls out of the way and the
    /// available pixel budget fixed. The receiver never holds an egui handle.
    pub(super) fn phone_panel(&mut self, ui: &mut egui::Ui) -> bool {
        match &self.phone {
            Picker::Off | Picker::Error(_) => return false,
            Picker::Choose(options) => {
                ui.heading("Which network does your phone share?");
                ui.label("Choose this computer’s Wi-Fi or Ethernet connection. Use a trusted private network.");
                for network in options {
                    if ui.button(network.label()).clicked() {
                        self.phone = self.pairing(Picker::listen(
                            ui.ctx(),
                            network,
                            self.remaining_pixels(),
                        ));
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
                let mut stop = false;
                ui.horizontal_wrapped(|ui| {
                    stop = ui.button("Stop phone camera").clicked();
                    ui.label(format!(
                        "Code expires in {}:{:02}",
                        seconds / 60,
                        seconds % 60
                    ));
                });
                if stop {
                    self.stop_phone();
                    return true;
                }
                let qr = |ui: &mut egui::Ui| {
                    let modules = code.size_vec2().x;
                    let scale = (ui.available_width() / modules).floor().clamp(1., 5.);
                    let size = code.size_vec2() * scale;
                    ui.image((code.id(), size));
                };
                let help = |ui: &mut egui::Ui| {
                    ui.heading("Scan with your phone");
                    ui.label("Use the same network as this computer. Open the QR link, take a photo and tap Send photo to Layerwork.");
                    ui.label("Use a trusted network. Keep this code private.");
                    ui.small(network);
                };
                if ui.available_width() >= 485. {
                    ui.horizontal_top(|ui| {
                        qr(ui);
                        ui.vertical(help);
                    });
                } else {
                    ui.vertical_centered(qr);
                    help(ui);
                }
            }
        }
        true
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
        let received = decode(&jpeg, &cancel, pixels(&input))?;
        assert_eq!(picker.receive_phone(Ok(received)), Some(0));
        assert_eq!(picker.photos[0].label, "Phone camera");
        assert_eq!(encode(&picker.included()?)?.len(), 1);
        assert!(decode(&jpeg, &cancel, pixels(&input) - 1).is_err());
        assert!(decode(&jpeg, &AtomicBool::new(true), u64::MAX).is_err());
        assert!(decode(b"not a photo", &cancel, u64::MAX).is_err());
        assert!(decode(&[0xff, 0xd8, 0xff], &cancel, u64::MAX).is_err());
        for index in 1..8 {
            assert_eq!(picker.receive_phone(Ok(input.clone())), Some(index));
        }
        assert_eq!(picker.included()?.len(), 8);
        assert_eq!(picker.receive_phone(Ok(input)), None);
        assert_eq!(picker.photos.len(), 8);
        picker.open_phone(&egui::Context::default());
        assert!(matches!(picker.phone, Picker::Error(_)));
        picker.clear();
        assert!(picker.included()?.is_empty());
        assert!(matches!(picker.phone, Picker::Off));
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
        picker.receive_phone(Ok(fixture()?));
        let raw = log.read()?;
        assert!(raw.contains("canceled"));
        assert!(raw.contains("expired"));
        assert!(raw.contains("Phone photo attached locally"));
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
