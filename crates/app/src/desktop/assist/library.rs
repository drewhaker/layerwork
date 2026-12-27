//! Scanning from Filaments is independent of the editor. Reuse the active
//! account and the single assistant worker, but never reuse project inputs.
use super::*;
use crate::assistant::LabelReading;
use crate::skin::{action, icon, strong};
use egui::{vec2, Align, Align2, Layout, Ui};
use layerwork_phone::MAX_PHOTOS;

#[derive(Default)]
enum Stage {
    #[default]
    Attach,
    Waiting(Arc<Packet>),
    Read(Arc<Packet>, LabelReading),
}

pub(super) struct Scan {
    pub(super) media: media::Attachments,
    prompt: String,
    stage: Stage,
}

impl Scan {
    pub(super) fn close_review(&self) {
        let Stage::Read(packet, reading) = &self.stage else {
            return;
        };
        if reading.fields.is_some() {
            packet
                .trace
                .step("Discard label scan")
                .cancel("Layerwork closed before the label fields were reviewed");
        }
    }

    pub(super) fn reset(&mut self, user: Option<&diagnostics::Log>) {
        self.media.stop_phone();
        if let Stage::Read(packet, _) = &self.stage {
            let action = "Discard label scan";
            let trace = match user {
                Some(log) => log.user_action(action, Some(&packet.trace)),
                None => packet.trace.step(action),
            };
            trace.succeed("Scan closed without opening the editor");
        }
        self.stage = Stage::Attach;
    }

    pub(super) fn wait_for(&mut self, packet: Arc<Packet>) {
        self.stage = Stage::Waiting(packet);
    }

    pub(super) fn read(&mut self, text: &str) -> Result<()> {
        let Stage::Waiting(packet) = std::mem::take(&mut self.stage) else {
            anyhow::bail!("Start a fresh label scan");
        };
        let trace = packet.trace.step("Interpret label response");
        let reading = packet
            .request
            .read_label(text)
            .inspect_err(|e| trace.failed(e))?;
        trace.assistant_message(reading.reply_text());
        trace.succeed(if reading.fields.is_some() {
            "Label fields await review. Nothing saved"
        } else {
            "Explanation only. No fields proposed"
        });
        // The sent JPEGs stay with this reading for an optional profile save.
        // A subsequent scan starts empty. Failed requests keep their inputs.
        self.media.clear();
        self.stage = Stage::Read(packet, reading);
        Ok(())
    }

    fn into_editor(
        self,
        log: &diagnostics::Log,
    ) -> Option<(assistant::ScannedLabel, Vec<Vec<u8>>)> {
        let Stage::Read(packet, reading) = self.stage else {
            return None;
        };
        let fields = reading.fields?;
        let images = packet.images.iter().map(|i| i.bytes.clone()).collect();
        log.user_action("Review scanned label fields", Some(&packet.trace))
            .succeed("Fields ready for editing. Nothing saved");
        Some((fields, images))
    }
}

impl Packet {
    fn for_label(
        prompt: String,
        photos: &[(String, layerwork_media::Photo)],
        cancel: &AtomicBool,
        trace: Trace,
    ) -> Result<Self> {
        anyhow::ensure!(!cancel.load(Ordering::Acquire), "Canceled");
        let labels: Vec<_> = photos.iter().map(|(label, _)| label.clone()).collect();
        let images = media::encode(photos)?;
        let hashes: Vec<_> = images
            .iter()
            .map(|i| layerwork_storage::digest(&i.bytes))
            .collect();
        let request =
            Request::capture_label(&prompt, &labels, &hashes)?.with_label_previews(photos);
        Ok(Self {
            _recovery: None,
            trace,
            request,
            images,
            prompt,
        })
    }
}

impl Assistant {
    pub(in crate::desktop) fn scanning(&self) -> bool {
        self.scan.is_some()
    }

    fn begin_scan(&mut self) -> Result<()> {
        let trace = self.log.start("Open label scanner");
        // A completed suggestion can still own the editor packet. Explain
        // that before the user starts attaching and preparing photos.
        let blocked = if self.approval.is_some() && self.packet.is_some() {
            Some("Approve or discard the suggestion in Assistant before scanning a label.")
        } else if self.scan.is_some() {
            Some("A label scan is already open.")
        } else if self.flight.is_some() || self.response.is_some() || self.packet.is_some() {
            Some("Finish or cancel the current assistant request first.")
        } else {
            None
        };
        if let Some(reason) = blocked {
            trace.blocked(reason);
            anyhow::bail!(reason);
        }
        self.status.clear();
        self.error = false;
        self.scan = Some(Scan {
            prompt: LABEL_PROMPT.into(),
            media: media::Attachments::label_scan(),
            stage: Stage::Attach,
        });
        trace.succeed("Ready to attach label photos");
        Ok(())
    }

    fn send_label(&mut self, ctx: &egui::Context) -> Result<()> {
        let trace = self.log.start("Prepare label scan from Filaments");
        let blocked = |reason: &'static str| {
            trace.blocked(reason);
            anyhow!(reason)
        };
        if self.flight.is_some() {
            return Err(blocked("Finish the current request first."));
        }
        let target = self.send_target().map_err(blocked)?;
        let scan = self
            .scan
            .as_ref()
            .ok_or_else(|| blocked("Open the label scanner first."))?;
        if !matches!(scan.stage, Stage::Attach) {
            return Err(blocked("Start a fresh scan."));
        }
        let photos = scan.media.included().inspect_err(|e| trace.failed(e))?;
        if photos.is_empty() {
            return Err(blocked("Attach a label photo first."));
        }
        let prompt = scan.prompt.clone();
        self.start_traced(
            ctx,
            "Preparing label photos",
            trace.clone(),
            move |cancel| {
                let packet = Packet::for_label(prompt, &photos, cancel, trace)?;
                Ok(ResultData::LabelPacket(Arc::new(packet), target))
            },
        );
        Ok(())
    }

    fn end_scan(&mut self) -> Option<Scan> {
        // Do not route an in-flight photo or answer to the project after
        // closing the modal. receive() discards canceled worker replies.
        if let Some(f) = &self.flight {
            f.cancel.store(true, Ordering::Release);
        }
        self.status.clear();
        self.error = false;
        if let Some(scan) = &mut self.scan {
            scan.media.stop_phone();
        }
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
        let reviewing = matches!(scan.stage, Stage::Attach) && scan.media.reviewing();
        let (title, max_width) = match scan.stage {
            Stage::Attach if reviewing => ("Review photos", 1268.),
            Stage::Attach => ("Add photos", 1090.),
            Stage::Waiting(_) => ("Scanning label", 740.),
            Stage::Read(..) => ("Scan results", 740.),
        };
        let count = scan.media.count();
        let subtitle = if count == 0 {
            "Filament label scan".to_string()
        } else {
            format!("Filament label scan   ·   {count} of {MAX_PHOTOS} photos")
        };
        let mut close = false;
        let mut edit = false;
        let id = egui::Id::new("library-scan");
        let size = ctx.screen_rect().size();
        let compact = size.x < 805. || size.y < 630.;
        let margin = if compact { 12 } else { 32 };
        let width = (size.x - 2. * margin as f32 - 26.).min(max_width);
        let offset = if compact {
            0.
        } else {
            ((size.y - 830.) / 2.).clamp(0., 82.)
        };
        let frame =
            egui::Frame::window(&ctx.style()).inner_margin(egui::Margin::symmetric(margin, 16));
        let modal = egui::Modal::new(id)
            .area(egui::Modal::default_area(id).default_height(size.y - 30.).anchor(Align2::CENTER_CENTER, vec2(0., offset)))
            .frame(frame)
            .backdrop_color(egui::Color32::from_rgba_unmultiplied(63, 29, 20, 45))
            .show(ctx, |ui| {
                if self.busy || self.picker.is_some() {
                    ui.disable();
                }
                ui.set_width(width);
                ui.set_max_height(size.y - 60.);
                ui.horizontal(|ui| {
                    ui.label(strong(title, if compact { 25. } else { 40. }));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        close = ui.add(egui::Button::new(icon("x", 29.)).frame(false))
                            .on_hover_text("Close scan")
                            .clicked();
                    });
                });
                ui.label(egui::RichText::new(subtitle).size(if compact { 15. } else { 22. }));
                ui.separator();
                // Keep Back and Send reachable while editing large crops.
                let mut reserved = if compact { 148. } else { 175. };
                if reviewing {
                    reserved += if compact { 126. } else { 80. };
                    if self.assistant.log.is_enabled() {
                        reserved += 32.;
                    }
                }
                egui::ScrollArea::vertical()
                    .id_salt(title)
                    .max_height((size.y - reserved).max(74.))
                    .show(ui, |ui| {
                        let Some(scan) = &self.assistant.scan else { return };
                        match &scan.stage {
                            Stage::Attach => self.scan_attachments(ui),
                            Stage::Waiting(_) => self.assistant.progress(ui),
                            Stage::Read(_, reading) => {
                                ui.label(&reading.description);
                                ui.separator();
                                if reading.fields.is_some() {
                                    ui.label("Check the color and printed details before saving. Opening the editor replaces the unsaved profile form.");
                                    let label = if ui.available_width() < 300. { "Open editor" } else { "Review fields in editor" };
                                    edit = action(ui, label, "check", 0., 47., true).clicked();
                                }
                                ui.horizontal_wrapped(|ui| {
                                    if ui.button("Scan another label").clicked() {
                                        if let Some(scan) = &mut self.assistant.scan {
                                            scan.reset(Some(&self.log));
                                        }
                                    }
                                    close |= ui.button("Discard scan").clicked();
                                });
                            }
                        }
                    });
                if reviewing {
                    self.scan_actions(ui, compact);
                }
            });
        if self.busy || self.picker.is_some() || !(edit || close || modal.should_close()) {
            return;
        }
        let scan = self.assistant.end_scan();
        if edit {
            if let Some((label, images)) = scan.and_then(|s| s.into_editor(&self.log)) {
                self.filaments
                    .load_scan_with_color(*label.printed, images, label.color);
                self.panel = Panel::Materials;
                self.error = false;
                self.status = "Check the scanned values and print settings before saving".into();
            }
        } else if let Some(mut scan) = scan {
            scan.reset(Some(&self.log));
        }
    }

    fn scan_attachments(&mut self, ui: &mut Ui) {
        // Show scan progress and failures here, but keep account management
        // in the same dialog that Settings opens. Photos survive that detour.
        self.assistant.progress(ui);
        self.attachment_controls(ui);
        let a = &mut self.assistant;
        let Some(scan) = &mut a.scan else { return };
        if scan.media.reviewing() {
            ui.add_enabled_ui(a.flight.is_none(), |ui| {
                ui.collapsing("Scan instructions", |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut scan.prompt)
                            .desired_width(ui.available_width())
                            .desired_rows(2),
                    );
                });
            });
        }
    }

    fn scan_actions(&mut self, ui: &mut Ui, compact: bool) {
        let a = &mut self.assistant;
        let provider = a.provider();
        let ready = a.connection().is_ok();
        let checking = a.checking_accounts();
        let Some(scan) = &mut a.scan else { return };
        if !scan.media.reviewing() {
            return;
        }
        ui.separator();
        let note = format!(
            "Only the cropped photos and scan instructions go to {}.",
            provider.name()
        );
        if a.log.is_enabled() {
            ui.label(strong(CHAT_LOG_NOTICE, 16.));
        }
        let width = ui.available_width();
        let mut send = false;
        let mut buttons = |ui: &mut Ui| {
            ui.add_enabled_ui(a.flight.is_none(), |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let primary = if compact {
                        (width - 98.).min(226.)
                    } else {
                        240.
                    };
                    if !ready && !checking {
                        if action(ui, "Account settings", "", primary, 48., true)
                            .on_hover_text("Connect an account and choose a model to scan.")
                            .clicked()
                        {
                            self.manage_account = true;
                        }
                    } else {
                        send = ui
                            .add_enabled_ui(
                                ready && !checking && !scan.prompt.trim().is_empty(),
                                |ui| {
                                    action(ui, provider.send_label(), "", primary, 48., true)
                                        .clicked()
                                },
                            )
                            .inner;
                    }
                    if action(ui, "Back", "", if compact { 84. } else { 138. }, 48., false)
                        .clicked()
                    {
                        scan.media.add_more();
                    }
                });
            });
        };
        if compact {
            ui.small(note);
            buttons(ui);
        } else {
            ui.horizontal(|ui| {
                ui.label(icon("shield-check", 29.));
                ui.allocate_ui(vec2(width - 454., 48.), |ui| {
                    ui.add(
                        egui::Label::new(egui::RichText::new(note).size(if width > 1050. {
                            19.
                        } else {
                            16.
                        }))
                        .wrap(),
                    );
                });
                buttons(ui);
            });
        }
        if send {
            if let Err(error) = a.send_label(ui.ctx()) {
                a.status = error.to_string();
                a.error = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn packet(trace: Trace) -> Result<Arc<Packet>> {
        let cancel = AtomicBool::new(false);
        let photo = layerwork_media::decode_photo(
            include_bytes!("../../../../../packaging/layerwork.png"),
            &cancel,
        )?;
        Ok(Arc::new(Packet::for_label(
            LABEL_PROMPT.into(),
            &[("Photo".into(), photo)],
            &cancel,
            trace,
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

    fn sample_reply(packet: &Packet) -> Result<String> {
        let request: Value = serde_json::from_str(&packet.request.text)?;
        Ok(json!({
            "request_id":request["request_id"],
            "source_sha256":request["source_sha256"],
            "rationale":"Read the label and inspect the strand.",
            "assumptions":[], "affected_ids":[],
            "operations":[{
                "tool":"label","fields":{"product":"Test PLA","material":"PLA","color":null,"lot":null,"bed":null},
                "color_sample":{"source":"filament","photo":2,"x":500,"y":500,"hex":"#409687"}
            }]
        })
        .to_string())
    }

    #[test]
    fn a_cropped_second_photo_supplies_the_same_preview_in_both_scan_paths() -> Result<()> {
        let cancel = AtomicBool::new(false);
        let label = layerwork_media::decode_photo(
            include_bytes!("../../../../../packaging/layerwork.png"),
            &cancel,
        )?;
        let strand = layerwork_media::decode_photo(
            include_bytes!("../../../../storage/tests/test-photo.png"),
            &cancel,
        )?
        .crop(layerwork_media::Crop {
            x: 1,
            y: 0,
            width: 1,
            height: 2,
        })?;
        let photos = [("Label".into(), label), ("Spool".into(), strand)];
        let packet = Arc::new(Packet::for_label(
            LABEL_PROMPT.into(),
            &photos,
            &cancel,
            Trace::default(),
        )?);
        let mut a = Assistant::default();
        a.begin_scan()?;
        let scan = a.scan.as_mut().unwrap();
        scan.wait_for(packet.clone());
        scan.read(&sample_reply(&packet)?)?;
        let Stage::Read(_, reading) = &scan.stage else {
            panic!("Expected scan review")
        };
        assert!(reading
            .description
            .contains("Estimated from filament · photo 2 · #379784"));
        assert!(!reading.reply_text().contains("#379784"));
        let (label, saved) = a.end_scan().and_then(|s| s.into_editor(&a.log)).unwrap();
        assert_eq!(saved.len(), 2);
        assert_eq!(
            layerwork_media::decode_photo(&saved[1], &cancel)?.dimensions(),
            [1, 2]
        );
        assert!(label.printed.color.is_empty());
        assert!(label.printed.lot.is_empty() && label.printed.bed.is_none());
        assert_eq!(label.color.as_ref().unwrap().hex, "#379784");

        // Chat uses its own packet and explicit approval. Neither path may
        // invent printed fields or save a profile before the editor opens.
        let dir = tempfile::tempdir()?;
        let mut bench = Bench::create(&dir.path().join("pins"), true, dir.path())?;
        let input = Input {
            prompt: "Add this spool".into(),
            ..Default::default()
        };
        let chat = Packet::prepare(&bench, &input, 0, &photos, None, &cancel, Trace::default())?;
        let before = bench.lib.profiles()?;
        let Answer::Approval(review) =
            chat.request
                .interpret_with_progress(&bench, &sample_reply(&chat)?, |_| {})?
        else {
            panic!("Expected a label suggestion")
        };
        let Outcome::ReviewLabel(accepted) = review.accept(&mut bench)? else {
            panic!("Expected editor fields")
        };
        assert_eq!(accepted.printed, label.printed);
        assert_eq!(accepted.color, label.color);
        assert_eq!(bench.lib.profiles()?, before);
        Ok(())
    }

    fn queue(a: &mut Assistant, result: ResultData) {
        let (tx, receiver) = mpsc::sync_channel(1);
        assert!(tx.send(Ok(result)).is_ok());
        a.flight = Some(Flight {
            label: "Local test",
            trace: Trace::default(),
            receiver,
            cancel: Default::default(),
        });
    }

    fn pending_suggestion(a: &mut Assistant, bench: &Bench) -> Result<()> {
        a.input.intent = Intent::History;
        a.input.prompt = "Create a branch".into();
        let packet = Packet::prepare(
            bench,
            &a.input,
            0,
            &[],
            None,
            &AtomicBool::new(false),
            a.send_trace(),
        )?;
        let payload: Value = serde_json::from_str(&packet.request.text)?;
        let response = json!({
            "request_id": payload["request_id"],
            "source_sha256": payload["source_sha256"],
            "rationale": "Try this branch.", "assumptions": [], "affected_ids": [],
            "operations": [{"tool":"branch","name":"private-branch"}]
        });
        let Answer::Approval(action) =
            packet
                .request
                .interpret_with_progress(bench, &response.to_string(), |_| {})?
        else {
            panic!("Expected a branch suggestion")
        };
        a.approval = Some(action);
        a.packet = Some(Arc::new(packet));
        Ok(())
    }

    #[test]
    fn window_close_ends_a_pending_suggestion_or_label_without_reviving_an_old_request(
    ) -> Result<()> {
        let dir = tempfile::tempdir()?;
        let bench = Bench::create(&dir.path().join("pins"), true, dir.path())?;
        let mut a = Assistant::default();
        a.log = diagnostics::Log::new(dir.path().join("logs"));
        a.log.set_enabled(true)?;
        pending_suggestion(&mut a, &bench)?;
        a.close_reviews(None);
        assert!(a
            .log
            .read()?
            .contains("Layerwork closed before the suggestion was approved"));
        assert!(!bench
            .project
            .branches()?
            .iter()
            .any(|name| name == "private-branch"));
        a.log.clear()?;
        a.close_reviews(None);
        assert!(a.log.read()?.is_empty());

        a.approval = None;
        a.packet = None;
        a.begin_scan()?;
        let packet = packet(a.log.start("Prepare label scan"))?;
        a.scan.as_mut().unwrap().wait_for(packet.clone());
        queue(&mut a, reply(&packet)?);
        a.receive(&egui::Context::default());
        a.close_reviews(None);
        let records = a
            .log
            .read()?
            .lines()
            .map(serde_json::from_str)
            .collect::<serde_json::Result<Vec<diagnostics::Record>>>()?;
        let reply = records.iter().find(|r| r.chat.is_some()).unwrap();
        let outcome = records.last().unwrap();
        assert_eq!(reply.id, outcome.id);
        assert_eq!(outcome.action, "Discard label scan");
        assert_eq!(outcome.status, "canceled");
        assert!(outcome
            .reason
            .as_ref()
            .unwrap()
            .contains("Layerwork closed"));
        a.log.set_enabled(false)?;
        a.log.set_enabled(true)?;
        let before = a.log.read()?;
        a.close_reviews(None);
        assert_eq!(a.log.read()?, before);
        Ok(())
    }

    #[test]
    fn opening_the_scanner_distinguishes_unapproved_suggestions_from_active_work() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let bench = Bench::create(&dir.path().join("pins"), true, dir.path())?;
        let mut a = Assistant::default();
        pending_suggestion(&mut a, &bench)?;
        a.log = diagnostics::Log::new(dir.path().join("logs"));
        a.log.set_enabled(true)?;
        let review = a.begin_scan().unwrap_err().to_string();
        assert!(review.contains("Approve or discard"));
        assert!(a.approval.is_some() && a.packet.is_some() && a.scan.is_none());

        // This pending suggestion predates the opt-in. A new click is
        // eligible to log, while the original suggestion remains private.
        a.discard_suggestion();
        assert!(a.log.read()?.contains("Suggestion closed without approval"));
        queue(&mut a, ResultData::Models(Vec::new()));
        let running = a.begin_scan().unwrap_err().to_string();
        assert!(running.contains("Finish or cancel"));
        assert!(a.flight.is_some() && a.scan.is_none());
        a.receive(&egui::Context::default());
        a.begin_scan()?;

        let raw = a.log.read()?;
        assert!(!raw.contains("private-"));
        let outcomes = raw
            .lines()
            .map(serde_json::from_str)
            .collect::<serde_json::Result<Vec<diagnostics::Record>>>()?
            .into_iter()
            .filter(|r| r.action == "Open label scanner" && r.status != "started")
            .collect::<Vec<_>>();
        assert_eq!(outcomes.len(), 3);
        for (entry, reason) in outcomes.iter().zip([review, running]) {
            assert_eq!(entry.status, "blocked");
            assert_eq!(entry.reason.as_ref(), Some(&reason));
        }
        assert_eq!(outcomes[2].status, "succeeded");
        Ok(())
    }

    #[test]
    fn logged_label_reply_excludes_scanned_fields_and_respects_an_interrupted_opt_in() -> Result<()>
    {
        use std::time::{Duration, Instant};
        let dir = tempfile::tempdir()?;
        let ctx = egui::Context::default();
        let mut a = Assistant::default();
        a.log = diagnostics::Log::new(dir.path().join("logs"));
        a.log.set_enabled(true)?;
        a.fixture(|body, images| {
            assert_eq!(images.len(), 1);
            let request: Value = serde_json::from_str(body)?;
            Ok(json!({
                "request_id":request["request_id"],
                "source_sha256":request["source_sha256"],
                "rationale":"Review the label carefully.",
                "assumptions":["The text is blurry."],
                "affected_ids":[],
                "operations":[{"tool":"label","fields":{"color":"Private color"}}]
            })
            .to_string())
        });
        for (interrupt, review) in [(false, true), (false, false), (true, true), (true, false)] {
            a.begin_scan()?;
            a.log.clear()?;
            a.scan.as_mut().unwrap().prompt = "Can you read this label?".into();
            let photo = layerwork_media::decode_photo(
                include_bytes!("../../../../../packaging/layerwork.png"),
                &AtomicBool::new(false),
            )?;
            a.attachments()
                .received(media::Change::Photos(vec![("Photo".into(), photo)]))?;
            a.send_label(&ctx)?;
            let until = Instant::now() + Duration::from_secs(10);
            let mut revoked = false;
            while a.flight.is_some() {
                assert!(Instant::now() < until);
                a.receive(&ctx);
                if interrupt
                    && !revoked
                    && matches!(a.scan.as_ref().unwrap().stage, Stage::Waiting(_))
                {
                    // The user changes the opt-in after submission, before
                    // the response is delivered to the desktop.
                    a.log.set_enabled(false)?;
                    a.log.set_enabled(true)?;
                    revoked = true;
                }
                thread::yield_now();
            }
            assert_eq!(revoked, interrupt);
            assert!(!a.error, "{}", a.status);
            if !review {
                a.scan.as_mut().unwrap().reset(Some(&a.log));
            }
            assert_eq!(
                a.end_scan().and_then(|s| s.into_editor(&a.log)).is_some(),
                review
            );
            let raw = a.log.read()?;
            assert!(!raw.contains("Private color") && !raw.contains("source_sha256"));
            assert!(!raw.contains("test-account") && !raw.contains("operations"));
            let records = raw
                .lines()
                .map(serde_json::from_str)
                .collect::<serde_json::Result<Vec<diagnostics::Record>>>()?;
            let decision = records.last().unwrap();
            assert_eq!(decision.id != records[0].id, interrupt);
            assert_eq!(
                decision.action,
                if review {
                    "Review scanned label fields"
                } else {
                    "Discard label scan"
                }
            );
            assert!(records
                .iter()
                .all(|r| r.id == records[0].id
                    || (interrupt && r.id == decision.id && r.chat.is_none())));
            let messages = records
                .iter()
                .filter_map(|r| r.chat.as_ref())
                .collect::<Vec<_>>();
            assert_eq!(messages.len(), if interrupt { 1 } else { 2 });
            assert_eq!(messages[0].role, "user");
            assert_eq!(messages[0].text, "Can you read this label?");
            if !interrupt {
                assert_eq!(messages[1].role, "assistant");
                assert!(messages[1].text.contains("Review the label carefully."));
                assert!(messages[1].text.contains("The text is blurry."));
            }
        }
        Ok(())
    }

    #[test]
    fn standalone_scan_isolates_the_editor_and_sends_attached_stills_once() -> Result<()> {
        let ctx = egui::Context::default();
        let mut a = Assistant::default();
        a.input.prompt = "Private project request".into();
        a.input.compare = "v2-baseline".into();
        let photo = layerwork_media::decode_photo(
            include_bytes!("../../../../../packaging/layerwork.png"),
            &AtomicBool::new(false),
        )?;
        a.media.received(media::Change::Photos(vec![(
            "Private".into(),
            photo.clone(),
        )]))?;
        a.begin_scan()?;
        assert_eq!(a.attachments().count(), 0);
        assert_eq!(a.media.count(), 1);
        assert!(a.send_label(&ctx).is_err());
        a.current = Some(Account {
            id: "test".into(),
            label: "Test account".into(),
            signed_in: true,
            plan_enabled: true,
            welcome: false,
            selected: true,
            model: None,
        });
        a.model = Some(Model {
            slug: "test".into(),
            display_name: "Test model".into(),
        });
        a.models.push(a.model.clone().unwrap());
        assert!(a.send_label(&ctx).is_err());
        a.attachments().received(media::Change::Photos(vec![
            ("Photo".into(), photo.clone()),
            ("Frame at 0 s".into(), photo),
        ]))?;
        a.attachments().simulate_network_choice();
        assert!(a.send_label(&ctx).is_err());
        a.scan.as_mut().unwrap().reset(Some(&a.log));
        assert!(!a.attachments().phone_active());
        assert_eq!(a.attachments().count(), 2);
        assert!(a.flight.is_none());
        a.send_label(&ctx)?;
        assert!(a.send_label(&ctx).is_err());
        // Intercept the locally prepared packet before the provider boundary.
        let prepared = a
            .flight
            .take()
            .unwrap()
            .receiver
            .recv_timeout(std::time::Duration::from_secs(10))??;
        let ResultData::LabelPacket(packet, _) = prepared else {
            panic!("Expected a prepared scan");
        };
        assert!(!packet.request.text.contains("Private"));
        assert!(!packet.request.text.contains("/home/"));
        assert_eq!(packet.images.len(), 2);
        a.scan.as_mut().unwrap().wait_for(packet.clone());
        queue(&mut a, reply(&packet)?);
        a.receive(&ctx);
        assert!(a.response.is_none());
        assert_eq!(a.attachments().count(), 0);
        let (fields, images) = a.end_scan().and_then(|s| s.into_editor(&a.log)).unwrap();
        assert_eq!(fields.printed.color, "Sky");
        assert_eq!(fields.printed.nozzle, None);
        assert_eq!(images.len(), 2);
        assert_eq!(images[0], packet.images[0].bytes);
        assert_eq!(images[1], packet.images[1].bytes);
        assert!(a.scan.is_none());
        assert_eq!(a.input.prompt, "Private project request");
        assert_eq!(a.input.compare, "v2-baseline");
        assert_eq!(a.attachments().included()?[0].0, "Private");
        Ok(())
    }

    #[test]
    fn closed_scan_drops_late_answers_and_a_broken_response_cannot_be_applied() -> Result<()> {
        let ctx = egui::Context::default();
        let mut a = Assistant::default();
        let dir = tempfile::tempdir()?;
        a.log = diagnostics::Log::new(dir.path().join("logs"));
        a.log.set_enabled(true)?;
        let packet = packet(a.log.start("Prepare label scan"))?;
        a.begin_scan()?;
        a.scan.as_mut().unwrap().wait_for(packet.clone());
        queue(&mut a, reply(&packet)?);
        assert!(a.end_scan().and_then(|s| s.into_editor(&a.log)).is_none());
        assert!(a.begin_scan().is_err());
        a.receive(&ctx);
        assert!(a.response.is_none());
        a.begin_scan()?;
        a.scan.as_mut().unwrap().wait_for(packet.clone());
        let still = layerwork_media::decode_photo(&packet.images[0].bytes, &Default::default())?;
        a.attachments().received(media::Change::Photos(vec![(
            "Keep for retry".into(),
            still,
        )]))?;
        queue(
            &mut a,
            ResultData::Answer(
                r#"{"private":"data:image/jpeg;base64,example"}"#.into(),
                None,
            ),
        );
        a.receive(&ctx);
        assert!(a.error);
        assert!(a.status.contains("enter the fields manually"));
        let log = a.log.read()?;
        assert!(log.contains("The assistant returned an unsupported label response."));
        for value in [
            "private",
            "data:image",
            "base64",
            "Keep for retry",
            "source_sha256",
        ] {
            assert!(!log.contains(value) && !a.status.contains(value));
        }
        a.receive(&ctx);
        assert!(a.flight.is_none());
        assert_eq!(a.attachments().included()?[0].0, "Keep for retry");
        assert!(a.response.is_none());
        assert!(a.end_scan().and_then(|s| s.into_editor(&a.log)).is_none());
        a.begin_scan()?;
        a.scan.as_mut().unwrap().wait_for(packet.clone());
        a.invalidate();
        assert!(matches!(a.scan.as_ref().unwrap().stage, Stage::Attach));
        Ok(())
    }
}
