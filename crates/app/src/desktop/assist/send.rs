//! Sending starts with a single user action. Local preparation may finish on a
//! later frame, so bind it to the selected account, model and checkpoint.
use super::*;

#[derive(Clone, PartialEq, Eq)]
pub(in crate::desktop) struct SendTarget {
    account: String,
    model: String,
    checkpoint: Option<(String, usize)>,
}

#[cfg(test)]
pub(super) type FakeReply = Arc<dyn Fn(&str, &[Image]) -> Result<String> + Send + Sync>;

impl Assistant {
    pub(super) fn forget_history(&mut self) {
        self.turns.clear();
        self.media.clear();
    }

    pub(super) fn clear_conversation(&mut self) {
        self.forget_history();
        self.invalidate();
        self.input.prompt.clear();
        self.input.compare.clear();
        self.focus_prompt = true;
        self.log
            .start("Clear assistant conversation")
            .succeed("Current conversation cleared from memory");
    }

    pub(super) fn remember(&mut self, reply: &str) {
        if !self.question.is_empty() && !reply.is_empty() {
            self.turns.push((self.question.clone(), reply.to_owned()));
            // Retain all turns that could fit in a future request. The
            // serializer accounts for the actual project and JSON overhead.
            let mut budget = 128 * 1024usize;
            let keep = self
                .turns
                .iter()
                .rev()
                .take_while(|(q, a)| {
                    let Some(rest) = budget.checked_sub(q.len() + a.len()) else {
                        return false;
                    };
                    budget = rest;
                    true
                })
                .count();
            self.turns.drain(..self.turns.len() - keep);
        }
    }

    pub(super) fn send_trace(&self) -> Trace {
        self.log.start(match self.input.intent {
            Intent::Auto => "Prepare ChatGPT message · Assistant",
            Intent::Inspect => "Prepare ChatGPT message · Ask (read-only)",
            Intent::Design => "Prepare ChatGPT message · Model",
            Intent::Reference => "Prepare ChatGPT message · From photo",
            Intent::History => "Prepare ChatGPT message · History",
            Intent::Test => "Prepare ChatGPT message · Test result",
            Intent::Label => "Prepare ChatGPT message · Scan label",
            Intent::Export => "Prepare ChatGPT message · Handoff",
        })
    }

    pub(super) fn send_target(&self) -> Result<SendTarget, &'static str> {
        if self.checking_accounts() {
            return Err("Wait for the saved account check, then press Send.");
        }
        let account = self
            .current
            .as_ref()
            .filter(|a| a.signed_in && a.plan_enabled)
            .ok_or("Connect your ChatGPT account, then press Send.")?;
        let model = self
            .model
            .as_ref()
            .ok_or("Choose a ChatGPT model, then press Send.")?;
        Ok(SendTarget {
            account: account.id.clone(),
            model: model.slug.clone(),
            checkpoint: self.checkpoint.clone(),
        })
    }

    pub(super) fn send_packet(
        &mut self,
        ctx: &egui::Context,
        target: SendTarget,
        packet: Arc<Packet>,
    ) -> Result<()> {
        let trace = packet.trace.step("Send message to ChatGPT");
        let blocked = |reason: &'static str| {
            trace.blocked(reason);
            anyhow!(reason)
        };
        if self.flight.is_some() || self.packet.is_some() || self.response.is_some() {
            return Err(blocked("A request is already running."));
        }
        if self.send_target().map_err(blocked)? != target {
            return Err(blocked(
                "The account, model or checkpoint changed. Press Send to use the current selection.",
            ));
        }
        if self.scan.is_none() {
            self.dialog = None;
            self.question.clone_from(&packet.prompt);
            self.input.compare.clear();
            self.packet = Some(packet.clone());
            self.local_trace = None;
            self.answer.clear();
        }
        #[cfg(test)]
        let fixture = self.fake_reply.clone();
        // Only the submitted message belongs in the chat log. Never serialize
        // the full context, conversation history, images or account selector.
        trace.user_message(&packet.prompt);
        self.start_traced(ctx, "Waiting for ChatGPT", trace, move |cancel| {
            #[cfg(test)]
            if let Some(reply) = fixture {
                return Ok(ResultData::Answer(
                    reply(&packet.request.text, &packet.images)?,
                    None,
                ));
            }
            let (text, weekly) = chat::complete_with_usage(
                &target.account,
                &target.model,
                packet.request.instructions(),
                &packet.request.text,
                &packet.images,
                cancel,
            )?;
            Ok(ResultData::Answer(text, weekly))
        });
        Ok(())
    }

    /// A canceled or failed request never retries on a subsequent repaint,
    /// reconnection or change of account. Leave the user's input available.
    pub(super) fn release_request(&mut self) {
        if let Some(scan) = &mut self.scan {
            scan.reset(None);
        } else if self.approval.is_none() && self.packet.take().is_some() {
            self.question.clear();
        }
    }

    #[cfg(test)]
    pub(in crate::desktop) fn sending(&self) -> bool {
        self.flight.is_some() || self.response.is_some()
    }

    #[cfg(test)]
    pub(in crate::desktop) fn fixture(
        &mut self,
        reply: impl Fn(&str, &[Image]) -> Result<String> + Send + Sync + 'static,
    ) {
        self.lookup = accounts::Lookup::Done;
        self.current = Some(Account {
            id: "test-account".into(),
            label: "Local fixture".into(),
            signed_in: true,
            plan_enabled: true,
            welcome: false,
            selected: true,
            model: None,
        });
        self.model = Some(Model {
            slug: "fixture".into(),
            display_name: "Test model".into(),
        });
        self.models = self.model.iter().cloned().collect();
        self.fake_reply = Some(Arc::new(reply));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn setup(
        reply: impl Fn(&str, &[Image]) -> Result<String> + Send + Sync + 'static,
    ) -> Result<(Assistant, Arc<Packet>)> {
        let tmp = tempfile::tempdir()?;
        let bench = Bench::create(&tmp.path().join("Pin"), true, tmp.path())?;
        let mut a = Assistant::default();
        a.fixture(reply);
        a.input.prompt = "Check the print".into();
        let p = Packet::prepare(
            &bench,
            &a.input,
            0,
            &[],
            None,
            &AtomicBool::new(false),
            a.send_trace(),
        )?;
        Ok((a, Arc::new(p)))
    }

    fn wait(a: &mut Assistant, ctx: &egui::Context) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while a.flight.is_some() {
            assert!(Instant::now() < deadline);
            a.receive(ctx);
            thread::yield_now();
        }
    }

    #[test]
    fn preparation_cannot_follow_a_different_account_model_or_checkpoint() -> Result<()> {
        let (mut a, p) = setup(|_, _| panic!("stale ticket sent"))?;
        let ctx = egui::Context::default();
        let original = a.send_target().unwrap();
        a.current.as_mut().unwrap().id = "another".into();
        assert!(a.send_packet(&ctx, original, p.clone()).is_err());
        let original = a.send_target().unwrap();
        a.model.as_mut().unwrap().slug = "different".into();
        assert!(a.send_packet(&ctx, original, p.clone()).is_err());
        let original = a.send_target().unwrap();
        a.checkpoint = Some(("abc".into(), 1));
        assert!(a.send_packet(&ctx, original, p).is_err());
        assert!(a.flight.is_none());
        assert_eq!(a.input.prompt, "Check the print");
        Ok(())
    }

    #[test]
    fn error_and_cancel_keep_input_but_never_resend() -> Result<()> {
        use std::sync::atomic::AtomicUsize;
        let sent = Arc::new(AtomicUsize::new(0));
        let counter = sent.clone();
        let (mut a, p) = setup(move |_, _| {
            counter.fetch_add(1, Ordering::AcqRel);
            anyhow::bail!("offline")
        })?;
        let ctx = egui::Context::default();
        a.send_packet(&ctx, a.send_target().unwrap(), p.clone())?;
        assert!(a
            .send_packet(&ctx, a.send_target().unwrap(), p.clone())
            .is_err());
        wait(&mut a, &ctx);
        assert!(a.error && a.status.contains("offline"));
        assert!(!a.reviewing());
        for _ in 0..5 {
            a.receive(&ctx);
        }
        assert_eq!(sent.load(Ordering::Acquire), 1);
        a.send_packet(&ctx, a.send_target().unwrap(), p)?;
        a.flight
            .as_ref()
            .unwrap()
            .cancel
            .store(true, Ordering::Release);
        wait(&mut a, &ctx);
        assert!(!a.reviewing());
        assert_eq!(a.input.prompt, "Check the print");
        assert!(a.turns.is_empty());
        assert!(a.response.is_none());
        assert!(a.status.contains("Canceled"));
        Ok(())
    }

    #[test]
    fn only_dispatched_text_reaches_the_log_with_the_transport_failure() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let bench = Bench::create(&tmp.path().join("Pin"), true, tmp.path())?;
        let ctx = egui::Context::default();
        let mut a = Assistant::default();
        a.fixture(|body, _| {
            assert!(body.contains("Previous private turn"));
            anyhow::bail!("Cannot connect to ChatGPT. Extra private error text")
        });
        a.log = diagnostics::Log::new(tmp.path().join("logs"));
        a.log.set_enabled(true)?;
        a.input.intent = Intent::Inspect;
        a.input
            .conversation
            .push(("Previous private turn".into(), "Old reply".into()));
        let prepare = |a: &Assistant| -> Result<Arc<Packet>> {
            Ok(Arc::new(Packet::prepare(
                &bench,
                &a.input,
                0,
                &[],
                None,
                &AtomicBool::new(false),
                a.send_trace(),
            )?))
        };
        let stale = a.send_target().unwrap();
        a.model.as_mut().unwrap().slug = "private-model-name".into();
        a.input.prompt = "Unsent draft".into();
        assert!(a.send_packet(&ctx, stale, prepare(&a)?).is_err());
        a.input.prompt = "What is this pin for?".into();
        a.send_packet(&ctx, a.send_target().unwrap(), prepare(&a)?)?;
        wait(&mut a, &ctx);
        assert!(a.status.contains("Extra private error text"));

        let raw = a.log.read()?;
        for private in [
            "Unsent draft",
            "private",
            "Old reply",
            "test-account",
            "source_sha256",
        ] {
            assert!(!raw.contains(private));
        }
        let events = raw
            .lines()
            .map(serde_json::from_str)
            .collect::<serde_json::Result<Vec<diagnostics::Record>>>()?;
        let blocked = events.iter().find(|r| r.status == "blocked").unwrap();
        let sent = events.iter().find(|r| r.chat.is_some()).unwrap();
        assert_ne!(blocked.id, sent.id);
        assert!(events
            .iter()
            .any(|r| r.id == sent.id && r.action.contains("Ask (read-only)")));
        assert_eq!(events.iter().filter(|r| r.chat.is_some()).count(), 1);
        let message = sent.chat.as_ref().unwrap();
        assert_eq!(message.role, "user");
        assert_eq!(message.text, a.input.prompt);
        let failed = events.last().unwrap();
        assert_eq!(failed.id, sent.id);
        assert_eq!(failed.status, "failed");
        assert_eq!(
            failed.reason.as_deref(),
            Some("Connection to ChatGPT failed.")
        );
        a.send_packet(&ctx, a.send_target().unwrap(), prepare(&a)?)?;
        a.flight
            .as_ref()
            .unwrap()
            .cancel
            .store(true, Ordering::Release);
        wait(&mut a, &ctx);
        let log = a.log.read()?;
        let canceled: diagnostics::Record = serde_json::from_str(log.lines().last().unwrap())?;
        assert_ne!(canceled.id, failed.id);
        assert_eq!(canceled.status, "canceled");
        assert!(canceled.reason.is_some());
        Ok(())
    }

    #[test]
    fn turning_on_logs_during_preparation_does_not_capture_the_earlier_message() -> Result<()> {
        let (mut a, p) = setup(|_, _| Ok("Unvalidated backend text".into()))?;
        let dir = tempfile::tempdir()?;
        a.log = diagnostics::Log::new(dir.path().join("logs"));
        a.log.set_enabled(true)?;
        let ctx = egui::Context::default();
        a.send_packet(&ctx, a.send_target().unwrap(), p)?;
        wait(&mut a, &ctx);
        assert!(a.response.is_some());
        a.invalidate();
        assert!(a.log.read()?.is_empty());
        Ok(())
    }

    #[test]
    fn clearing_chat_forgets_exchanges_and_unsent_attachments() -> Result<()> {
        let (mut a, _) = setup(|_, _| unreachable!())?;
        a.question = "About that pin".into();
        for _ in 0..40 {
            a.remember("Try a fit test");
        }
        let unsent = layerwork_media::decode_photo(
            include_bytes!("../../../../../packaging/layerwork.png"),
            &Default::default(),
        )?;
        a.media
            .received(media::Change::Photos(vec![("Photo".into(), unsent)]))?;
        assert_eq!(a.media.count(), 1);
        assert_eq!(a.turns.len(), 40);
        a.clear_conversation();
        assert!(a.turns.is_empty());
        assert!(a.question.is_empty());
        assert_eq!(a.media.count(), 0);
        assert!(a.input.prompt.is_empty());
        Ok(())
    }
}
