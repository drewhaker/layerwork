//! Scanning from Filaments is independent of the editor. Reuse the active
//! account and the single assistant worker, but never reuse project inputs.
use super::*;
use crate::assistant::LabelReading;
use crate::skin::{action, icon, strong};
use egui::{Align, Ui};

#[derive(Default)]
enum Stage {
    #[default]
    Attach,
    Review(Arc<Packet>),
    Read(Arc<Packet>, LabelReading),
}

pub(super) struct Scan {
    pub(super) media: media::Attachments,
    prompt: String,
    stage: Stage,
}

impl Scan {
    pub(super) fn reset(&mut self) {
        self.stage = Stage::Attach;
        self.media.clear_consent();
    }

    pub(super) fn review(&mut self, packet: Arc<Packet>) {
        self.stage = Stage::Review(packet);
    }

    pub(super) fn read(&mut self, text: &str) -> Result<()> {
        self.media.clear_consent();
        let Stage::Review(packet) = std::mem::take(&mut self.stage) else {
            anyhow::bail!("Prepare a fresh label scan");
        };
        let reading = packet.request.read_label(text)?;
        self.stage = Stage::Read(packet, reading);
        Ok(())
    }

    fn into_editor(self) -> Option<(Box<crate::materials::Claims>, Vec<Vec<u8>>)> {
        let Stage::Read(packet, reading) = self.stage else {
            return None;
        };
        let fields = reading.fields?;
        let images = packet.images.iter().map(|i| i.bytes.clone()).collect();
        Some((fields, images))
    }
}

impl Packet {
    fn for_label(
        prompt: String,
        photos: &[(String, layerwork_media::Photo)],
        cancel: &AtomicBool,
    ) -> Result<Self> {
        let labels: Vec<_> = photos.iter().map(|(label, _)| label.clone()).collect();
        let images = media::encode(photos)?;
        let hashes: Vec<_> = images
            .iter()
            .map(|i| layerwork_storage::digest(&i.bytes))
            .collect();
        let request = Request::capture_label(&prompt, &labels, &hashes)?;
        let thumbnails = Self::thumbnails(&images, cancel)?;
        Ok(Self {
            request,
            images,
            labels,
            summary: LABEL_SUMMARY.into(),
            prompt,
            thumbnails,
        })
    }
}

impl Assistant {
    fn begin_scan(&mut self) -> Result<()> {
        anyhow::ensure!(
            self.flight.is_none() && self.response.is_none() && self.scan.is_none(),
            "Finish or cancel the current assistant request first."
        );
        self.confirmed = false;
        self.previews.clear();
        self.status.clear();
        self.error = false;
        self.scan = Some(Scan {
            prompt: LABEL_PROMPT.into(),
            media: Default::default(),
            stage: Stage::Attach,
        });
        Ok(())
    }

    fn end_scan(&mut self) -> Option<Scan> {
        // Do not route an in-flight photo or answer to the project after
        // closing the modal. receive() discards canceled worker replies.
        if let Some(f) = &self.flight {
            f.cancel.store(true, Ordering::Release);
        }
        self.confirmed = false;
        self.previews.clear();
        self.status.clear();
        self.error = false;
        self.scan.take()
    }
}

impl App {
    pub(in crate::desktop) fn start_library_scan(&mut self) {
        if let Err(err) = self.assistant.begin_scan() {
            self.status = err.to_string();
            self.error = true;
        }
    }

    pub(in crate::desktop) fn library_scan_overlay(&mut self, ctx: &egui::Context) {
        let Some(scan) = &self.assistant.scan else {
            return;
        };
        if self.assistant.welcome || self.manage_account {
            return;
        }
        let title = match scan.stage {
            Stage::Attach => "Scan a label",
            Stage::Review(_) => "Review request",
            Stage::Read(..) => "Printed details",
        };
        let mut close = false;
        let mut edit = false;
        let id = egui::Id::new("library-scan");
        let size = ctx.screen_rect().size();
        let modal = egui::Modal::new(id)
            .area(egui::Modal::default_area(id).default_height(size.y - 30.))
            .frame(egui::Frame::window(&ctx.style()).inner_margin(22))
            .show(ctx, |ui| {
                if self.busy || self.picker.is_some() {
                    ui.disable();
                }
                ui.set_width((size.x - 66.).min(740.));
                ui.set_max_height(size.y - 82.);
                ui.horizontal(|ui| {
                    ui.label(strong(title, if size.x < 440. { 21. } else { 28. }));
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        close = ui.add(egui::Button::new(icon("x", 26.)).frame(false))
                            .on_hover_text("Close scan")
                            .clicked();
                    });
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt(title)
                    .max_height((size.y - 172.).max(120.))
                    .show(ui, |ui| {
                        let Some(scan) = &self.assistant.scan else { return };
                        match &scan.stage {
                            Stage::Attach => self.scan_attachments(ui),
                            Stage::Review(_) => self.review_scan(ui),
                            Stage::Read(_, reading) => {
                                ui.label(&reading.description);
                                ui.separator();
                                if reading.fields.is_some() {
                                    ui.label("Check these details against the box. Opening the editor replaces the unsaved profile form.");
                                    let label = if ui.available_width() < 300. { "Open editor" } else { "Review fields in editor" };
                                    edit = action(ui, label, "check", 0., 47., true).clicked();
                                }
                                ui.horizontal_wrapped(|ui| {
                                    if ui.button("Change photos").clicked() {
                                        if let Some(scan) = &mut self.assistant.scan {
                                            scan.reset();
                                        }
                                    }
                                    close |= ui.button("Discard scan").clicked();
                                });
                            }
                        }
                    });
            });
        if self.busy || self.picker.is_some() || !(edit || close || modal.should_close()) {
            return;
        }
        let scan = self.assistant.end_scan();
        if edit {
            if let Some((claims, images)) = scan.and_then(Scan::into_editor) {
                self.filaments.load_scan(*claims, images);
                self.panel = Panel::Materials;
                self.error = false;
                self.status = "Check the printed claims and your own settings before saving".into();
            }
        }
    }

    fn scan_attachments(&mut self, ui: &mut Ui) {
        ui.label("Add a photo of your filament box. You can review the request before sharing anything with ChatGPT.");
        self.attachment_controls(ui);
        ui.separator();
        let a = &mut self.assistant;
        let Some(scan) = &mut a.scan else { return };
        let review = ui
            .add_enabled_ui(a.flight.is_none(), |ui| {
                field(ui, "Request", &mut scan.prompt);
                primary(ui, "Review request")
            })
            .inner;
        if review {
            let prompt = scan.prompt.clone();
            let photos = scan.media.approved();
            a.start(ui.ctx(), "Preparing label photos locally", move |cancel| {
                Ok(ResultData::LabelPacket(Arc::new(Packet::for_label(
                    prompt, &photos, cancel,
                )?)))
            });
        }
    }

    fn review_scan(&mut self, ui: &mut Ui) {
        let a = &mut self.assistant;
        a.account_and_usage(ui);
        ui.separator();
        // Signing out or changing accounts invalidates the prepared request.
        if a.flight.is_some() {
            return;
        }
        let Some(Scan {
            stage: Stage::Review(packet),
            ..
        }) = &a.scan
        else {
            return;
        };
        if a.review_packet(ui, packet.clone(), true) {
            if let Some(scan) = &mut a.scan {
                scan.stage = Stage::Attach;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn packet() -> Result<Arc<Packet>> {
        let cancel = AtomicBool::new(false);
        let photo = layerwork_media::decode_photo(
            include_bytes!("../../../../../packaging/layerwork.png"),
            &cancel,
        )?;
        Ok(Arc::new(Packet::for_label(
            LABEL_PROMPT.into(),
            &[("Photo".into(), photo)],
            &cancel,
        )?))
    }

    fn reply(packet: &Packet) -> Result<ResultData> {
        let payload: Value = serde_json::from_str(&packet.request.text)?;
        Ok(ResultData::Answer(
            json!({
                "request_id": payload["request_id"],
                "source_sha256": payload["source_sha256"],
                "rationale": "Read the printed text.",
                "assumptions": [],
                "affected_ids": [],
                "operations":[{"tool":"label","fields":{"color":"Sky","product":"PLA"}}],
            })
            .to_string(),
            None,
        ))
    }

    fn queue(a: &mut Assistant, result: ResultData) {
        let (tx, receiver) = mpsc::sync_channel(1);
        assert!(tx.send(Ok(result)).is_ok());
        a.flight = Some(Flight {
            label: "Local test",
            receiver,
            cancel: Default::default(),
        });
    }

    #[test]
    fn standalone_scan_keeps_editor_input_private_and_transfers_only_the_reviewed_photo(
    ) -> Result<()> {
        let ctx = egui::Context::default();
        let mut a = Assistant::default();
        a.input.prompt = "Private project request".into();
        a.input.include_colors = true;
        a.media.path = "/home/example/private.png".into();
        a.confirmed = true;
        a.begin_scan()?;
        assert!(!a.confirmed);
        assert!(a.attachments().path.is_empty());
        a.attachments().path = "/home/example/box.jpg".into();
        assert_eq!(a.media.path, "/home/example/private.png");
        let packet = packet()?;
        assert!(!packet.request.text.contains("Private"));
        assert!(!packet.request.text.contains("/home/"));
        assert_eq!(packet.thumbnails.len(), 1);
        assert_eq!(packet.images.len(), 1);
        queue(&mut a, ResultData::LabelPacket(packet.clone()));
        a.receive(&ctx);
        assert!(a.packet.is_none());
        queue(&mut a, reply(&packet)?);
        a.receive(&ctx);
        assert!(a.response.is_none());
        assert!(a.approval.is_none());
        let (fields, images) = a.end_scan().and_then(Scan::into_editor).unwrap();
        assert_eq!(fields.color, "Sky");
        assert_eq!(fields.nozzle, None);
        assert_eq!(images, vec![packet.images[0].bytes.clone()]);
        assert!(a.scan.is_none());
        assert!(!a.confirmed);
        assert_eq!(a.input.prompt, "Private project request");
        assert!(a.input.include_colors);
        assert_eq!(a.attachments().path, "/home/example/private.png");
        Ok(())
    }

    #[test]
    fn closed_scan_drops_late_answers_and_a_broken_response_cannot_be_applied() -> Result<()> {
        let ctx = egui::Context::default();
        let mut a = Assistant::default();
        let packet = packet()?;
        a.begin_scan()?;
        a.scan.as_mut().unwrap().review(packet.clone());
        queue(&mut a, reply(&packet)?);
        assert!(a.end_scan().and_then(Scan::into_editor).is_none());
        assert!(a.begin_scan().is_err());
        a.receive(&ctx);
        assert!(a.response.is_none());
        a.begin_scan()?;
        a.scan.as_mut().unwrap().review(packet.clone());
        queue(&mut a, ResultData::Answer("broken".into(), None));
        a.receive(&ctx);
        assert!(a.error);
        assert!(a.response.is_none());
        assert!(a.end_scan().and_then(Scan::into_editor).is_none());
        a.begin_scan()?;
        a.scan.as_mut().unwrap().review(packet.clone());
        a.confirmed = true;
        a.invalidate();
        assert!(!a.confirmed);
        assert!(matches!(a.scan.as_ref().unwrap().stage, Stage::Attach));
        Ok(())
    }
}
