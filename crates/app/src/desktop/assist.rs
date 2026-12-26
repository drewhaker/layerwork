//! Native account controls, direct ChatGPT requests and explicit
//! acceptance of typed suggestions. A separate worker never owns the project.
mod accounts;
mod conversation;
mod history;
mod library;
mod send;
use send::SendTarget;
mod weekly;
use super::*;
use crate::assistant::{self, Answer, Input, Intent, Outcome, Pending, Request};
use conversation::Dialog;
use diagnostics::Trace;
use layerwork_chatgpt::{self as chat, Account, Image, Model};
use std::sync::atomic::{AtomicBool, Ordering};

const LABEL_PROMPT: &str = "Read the printed label. Keep missing or uncertain values unknown.";
const CHAT_LOG_NOTICE: &str = "Debug logs include chat text";
#[derive(Clone)]
pub(super) struct Packet {
    // Keep the initial opt-in and action ID across the project and network
    // workers. Enabling logging later must never expose a previous request.
    trace: Trace,
    request: Request,
    images: Vec<Image>,
    prompt: String,
}
pub(super) enum Update {
    Ready(Arc<Packet>, SendTarget),
    Approval(Box<Pending>, Arc<Packet>),
    Answer(String, Trace),
    Intent(Intent),
    LocalPins(&'static str),
    LocalPair(Box<Pending>),
    Label(Box<crate::materials::Claims>, Vec<Vec<u8>>),
    Evidence(layerwork_media::Photo),
}
enum ResultData {
    Login(Account),
    Logout(bool),
    Models(Vec<Model>),
    ModelSaved(Model),
    Answer(String, Option<chat::WeeklyUsage>),
    Media(media::Change),
    LabelPacket(Arc<Packet>, SendTarget),
}
struct Flight {
    label: &'static str,
    trace: Trace,
    receiver: mpsc::Receiver<Result<ResultData>>,
    cancel: Arc<AtomicBool>,
}
#[derive(Default)]
pub(super) struct Assistant {
    pub(super) log: diagnostics::Log,
    weekly: weekly::Meter,
    dialog: Option<Dialog>,
    checkpoint: Option<(String, usize)>,
    live_input: Option<Input>,
    names: [String; 2],
    question: String,
    turns: Vec<(String, String)>,
    #[cfg(test)]
    fake_reply: Option<send::FakeReply>,
    // Some even with logging off. A local preview is independent of the
    // connected account and never becomes part of a ChatGPT conversation.
    pub(super) local_trace: Option<Trace>,
    input: Input,
    pub media: media::Attachments,
    scan: Option<library::Scan>,
    lookup: accounts::Lookup,
    accounts: Vec<Account>,
    current: Option<Account>,
    models: Vec<Model>,
    model: Option<Model>,
    pub(super) welcome: bool,
    focus_prompt: bool,
    flight: Option<Flight>,
    status: String,
    error: bool,
    packet: Option<Arc<Packet>>,
    approval: Option<Box<Pending>>,
    answer: String,
    response: Option<String>,
    // A validated response can arrive while the user is on another branch.
    // Retain it until they return or explicitly dismiss the suggestion.
    away: Option<String>,
}
impl Drop for Assistant {
    fn drop(&mut self) {
        if let Some(f) = &self.flight {
            f.cancel.store(true, Ordering::Release);
            f.trace.cancel("The assistant closed");
        }
    }
}

impl Assistant {
    pub(in crate::desktop) fn attachments(&mut self) -> &mut media::Attachments {
        self.scan.as_mut().map_or(&mut self.media, |s| &mut s.media)
    }

    pub(super) fn connected(&self) -> bool {
        self.current
            .as_ref()
            .is_some_and(|a| a.signed_in && a.plan_enabled)
    }
    pub(super) fn usage_strip(&mut self, ui: &egui::Ui, rect: egui::Rect) -> bool {
        self.weekly
            .strip(ui, rect, self.current.as_ref(), &self.log)
    }
    pub(super) fn account_controls(&mut self, ui: &mut egui::Ui) {
        self.account_ui(ui);
        ui.separator();
        self.weekly.ui(ui, self.current.as_ref(), &self.log);
    }
    pub(super) fn reviewing(&self) -> bool {
        self.packet.is_some() || self.approval.is_some()
    }

    // These reviews are in memory only. Record a normal window close on
    // each original trace, without starting new events after clear or opt-out.
    pub(super) fn close_reviews(&self, preview: Option<&Preview>) {
        if let Some(trace) = preview.and_then(|p| p.trace.as_ref()) {
            trace
                .step("Discard preview")
                .cancel("Layerwork closed before the preview was applied");
        }
        if let Some((action, trace)) = self.pending_discard() {
            trace
                .step(action)
                .cancel("Layerwork closed before the suggestion was approved");
        } else if let (Some(packet), Some(_)) = (&self.packet, &self.response) {
            packet
                .trace
                .step("Interpret ChatGPT response")
                .cancel("Layerwork closed before the response was interpreted");
        }
        if let Some(scan) = &self.scan {
            scan.close_review();
        }
    }

    fn start(
        &mut self,
        ctx: &egui::Context,
        label: &'static str,
        job: impl FnOnce(&AtomicBool) -> Result<ResultData> + Send + 'static,
    ) {
        self.start_traced(ctx, label, self.log.start(label), job);
    }

    fn start_traced(
        &mut self,
        ctx: &egui::Context,
        label: &'static str,
        trace: Trace,
        job: impl FnOnce(&AtomicBool) -> Result<ResultData> + Send + 'static,
    ) {
        if self.flight.is_some() {
            trace.blocked("Another assistant task is running");
            return;
        }
        self.error = false;
        self.status.clear();
        let (tx, rx) = mpsc::sync_channel(1);
        let flag = Arc::new(AtomicBool::new(false));
        let ctx = ctx.clone();
        self.flight = Some(Flight {
            label,
            trace,
            receiver: rx,
            cancel: flag.clone(),
        });
        thread::spawn(move || {
            let result = job(&flag);
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    fn show_local(&mut self, trace: Trace, question: String, reply: Option<&str>) {
        self.invalidate();
        let shown = trace.step("Show local preview");
        shown.user_message(&question);
        if let Some(text) = reply {
            shown.assistant_message(text);
        }
        shown.succeed("Local preview awaiting approval. No request sent");
        self.local_trace = Some(trace);
        self.question = question;
    }

    fn pending_discard(&self) -> Option<(&'static str, &Trace)> {
        self.approval.as_ref()?;
        if let Some(packet) = &self.packet {
            Some(("Discard ChatGPT suggestion", &packet.trace))
        } else {
            Some(("Discard local suggestion", self.local_trace.as_ref()?))
        }
    }

    fn discard_suggestion(&mut self) {
        if let Some((action, parent)) = self.pending_discard() {
            self.log
                .user_action(action, Some(parent))
                .succeed("Suggestion closed without approval");
        }
        self.approval = None;
        self.invalidate();
    }

    pub(super) fn invalidate(&mut self) {
        if let Some(scan) = &mut self.scan {
            scan.reset(None);
        }
        if let Some((action, trace)) = self.pending_discard() {
            trace
                .step(action)
                .succeed("Suggestion closed without approval");
        } else if let (Some(packet), Some(_)) = (&self.packet, &self.response) {
            packet
                .trace
                .step("Interpret ChatGPT response")
                .cancel("Request closed before review");
        }
        if self.packet.is_some() {
            if let Some(flight) = &self.flight {
                flight.cancel.store(true, Ordering::Release);
            }
        }
        self.packet = None;
        self.dialog = None;
        self.local_trace = None;
        self.question.clear();
        self.approval = None;
        self.answer.clear();
        self.response = None;
        self.away = None;
        self.media.clear();
    }
    pub(super) fn branch_changed(&mut self, view: &View) {
        // Leave the transcript, unsent message, attachments and any network
        // request in this project. An approval belongs to the old revision.
        if self.approval.is_some() || self.local_trace.is_some() {
            self.invalidate();
        } else if let Some(packet) = self.packet.as_mut() {
            if packet.request.branch() == Some(&view.branch) {
                Arc::make_mut(packet).request.reopened(&view.base);
                self.away = None;
            }
        }
    }

    fn hold_reply_away(&mut self, view: &View) -> bool {
        let (Some(packet), Some(response)) = (&self.packet, &self.response) else {
            return false;
        };
        if self.away.is_some() {
            return true;
        }
        if packet
            .request
            .branch()
            .is_none_or(|branch| branch == view.branch)
        {
            return false;
        }
        let trace = packet.trace.step("Receive reply for another branch");
        match packet.request.reply_away(response) {
            Ok((reply, edits)) => {
                if edits {
                    trace.succeed("Suggestion waiting for its original branch");
                    self.away = Some(reply);
                } else {
                    trace.assistant_message(&reply);
                    trace.succeed("Explanation only. No changes proposed");
                    self.remember(&reply);
                    self.answer = reply;
                    self.input.prompt.clear();
                    self.packet = None;
                    self.response = None;
                    self.media.clear();
                }
            }
            Err(e) => {
                trace.failed(&e);
                self.response = None;
                self.release_request();
                self.error = true;
                self.status = e.to_string();
            }
        }
        true
    }

    pub(super) fn reset_project(&mut self) {
        self.scan = None;
        self.invalidate();
        self.forget_history();
        self.input = Input::default();
        self.media = Default::default();
        self.checkpoint = None;
        self.live_input = None;
        if let Some(f) = &self.flight {
            f.cancel.store(true, Ordering::Release);
        }
    }
    pub(super) fn choose_intent(&mut self, intent: Intent) {
        self.invalidate();
        self.input = Input {
            intent,
            ..Default::default()
        };
        if intent == Intent::Label {
            self.input.prompt = LABEL_PROMPT.into();
        }
    }
    fn select(&mut self, ctx: &egui::Context, account: Account) {
        self.forget_history();
        self.invalidate();
        self.lookup = accounts::Lookup::Done;
        self.models.clear();
        self.weekly = Default::default();
        self.welcome = account.welcome;
        let mut saved = account.clone();
        saved.welcome = false;
        self.accounts.retain(|a| a.id != saved.id);
        for other in &mut self.accounts {
            other.selected = false;
        }
        self.accounts.push(saved.clone());
        self.current = Some(saved);
        self.restore_model();
        if account.plan_enabled && account.signed_in {
            self.fetch_models(ctx);
        } else {
            self.status="This account needs permission for ChatGPT plan usage. Continue again to grant access.".into();
        }
    }
    fn fetch_models(&mut self, ctx: &egui::Context) {
        if let Some(account) = self.current.clone() {
            self.start(ctx, "Retrieving available models", move |flag| {
                Ok(ResultData::Models(chat::models(&account.id, flag)?))
            });
        }
    }
    fn receive(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.flight else {
            return;
        };
        let result = match job.receiver.try_recv() {
            Err(mpsc::TryRecvError::Disconnected) => {
                Err(anyhow!("Assistant worker stopped. Try again."))
            }
            Err(mpsc::TryRecvError::Empty) => return,
            Ok(value) => value,
        };
        let canceled = job.cancel.load(Ordering::Acquire);
        let trace = job.trace.clone();
        self.flight = None;
        if canceled
            && !matches!(
                &result,
                Ok(ResultData::Logout(_) | ResultData::Login(_) | ResultData::ModelSaved(_))
            )
        {
            trace.cancel("The pending assistant result was discarded");
            self.status = "Canceled. Nothing was applied.".into();
            self.release_request();
            return;
        }
        match result {
            Err(e) => {
                trace.failed(&e);
                self.error = true;
                self.release_request();
                self.status = format!("{e:#}");
            }
            Ok(ResultData::Login(a)) => {
                trace.succeed(if a.signed_in && a.plan_enabled {
                    "Account connected"
                } else {
                    "Account selected but plan access still needs permission"
                });
                self.select(ctx, a);
            }
            Ok(ResultData::Models(models)) => {
                trace.succeed(if models.is_empty() {
                    "The service returned no available models"
                } else {
                    "Available models received"
                });
                self.apply_models(ctx, models);
            }
            Ok(ResultData::ModelSaved(model)) => {
                trace.succeed("Model selection saved");
                if let Some(active) = &mut self.current {
                    active.model = Some(model);
                    if let Some(saved) = self.accounts.iter_mut().find(|a| a.id == active.id) {
                        saved.model.clone_from(&active.model);
                    }
                }
            }
            Ok(ResultData::Logout(remote)) => {
                trace.succeed(if remote {
                    "Signed out"
                } else {
                    "Signed out locally. Remote sign-out is unconfirmed"
                });
                self.weekly = Default::default();
                if let Some(previous) = self.current.take() {
                    if let Some(a) = self.accounts.iter_mut().find(|a| a.id == previous.id) {
                        a.signed_in = false;
                        a.plan_enabled = false;
                        a.selected = false;
                    }
                }
                self.forget_history();
                self.invalidate();
                self.model = None;
                self.models.clear();
                self.status = if remote {
                    "Signed out of ChatGPT".into()
                } else {
                    "Signed out locally. Remote revocation could not be confirmed. Check your ChatGPT settings.".into()
                };
            }
            Ok(ResultData::Media(change)) => {
                if let Err(e) = self.attachments().received(change) {
                    trace.failed(&e);
                    self.status = e.to_string();
                    self.error = true;
                } else {
                    trace.succeed("Media ready for review");
                }
            }
            Ok(ResultData::LabelPacket(packet, target)) => {
                if let Some(scan) = &mut self.scan {
                    trace.succeed("Label photos prepared");
                    scan.wait_for(packet.clone());
                    if let Err(e) = self.send_packet(ctx, target, packet) {
                        self.release_request();
                        self.status = format!("{e:#}");
                        self.error = true;
                    }
                } else {
                    trace.cancel("The label scanner closed before sending");
                }
            }
            Ok(ResultData::Answer(text, usage)) => {
                trace.succeed("ChatGPT response received");
                if let Some(r) = usage {
                    self.weekly.response(r);
                }
                if let Some(scan) = &mut self.scan {
                    if let Err(err) = scan.read(&text) {
                        self.status = format!("{err:#}");
                        self.error = true;
                    }
                } else if self.packet.is_some() {
                    self.response = Some(text);
                }
            }
        }
    }
    pub(super) fn account_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if self.lookup_ui(ui) {
            return;
        }
        self.progress(ui);
        ui.add_enabled_ui(self.flight.is_none()&&self.response.is_none(),|ui|{
            if let Some(a)=&self.current{
                ui.strong(format!("ChatGPT · {}",a.label));
            }else{
                ui.heading("ChatGPT assistant");
                ui.label("Eligible requests use your ChatGPT plan or credits.\nLive access is pending verification. You can work offline.");
            }
            ui.horizontal_wrapped(|ui|{
                let active=self.current.clone();
                if active.as_ref().is_none_or(|a|!a.signed_in || !a.plan_enabled) && ui.add(egui::Button::new(RichText::new("Continue with ChatGPT").color(Color32::WHITE)).fill(Color32::BLACK)).clicked(){
                    let id=active.as_ref().map(|a|a.id.clone());
                    self.start(&ctx,"Complete sign-in in your browser",move|flag|Ok(ResultData::Login(chat::sign_in(id.as_deref(),flag)?)));
                }
                if ui.button("Saved accounts").clicked(){
                    self.status.clear();
                    self.error = false;
                    self.read_accounts(&ctx);
                }
                if let Some(account)=active {
                    if ui.button("Add another account").clicked(){
                        self.start(&ctx,"Complete sign-in in your browser",|flag|Ok(ResultData::Login(chat::sign_in(None,flag)?)));
                    }
                    if account.signed_in && ui.button("Sign out").clicked(){
                        self.invalidate();
                        self.start(&ctx,"Signing out",move|flag|Ok(ResultData::Logout(chat::sign_out(&account.id,flag)?)));
                    }
                }
            });
            for account in self.accounts.clone(){
                if self.current.as_ref().is_some_and(|a|a.id==account.id){continue}
                let label=if account.signed_in{format!("Use {}",account.label)}else{format!("Sign in again · {}",account.label)};
                if ui.button(label).clicked(){
                    if account.signed_in{
                        self.start(&ctx, "Selecting saved account", move |flag| {
                            Ok(ResultData::Login(chat::select_account(&account.id, flag)?))
                        });
                    }
                    else{self.start(&ctx,"Complete sign-in in your browser",move|flag|Ok(ResultData::Login(chat::sign_in(Some(&account.id),flag)?)));}
                }
            }
            if self.connected() {
                self.model_picker(ui);
            }
        });
    }
    fn account_and_usage(&mut self, ui: &mut egui::Ui) {
        // Resolve the account first so a switch clears the old reading in
        // the same frame. Keep the meter beside the account on wide screens.
        let account = |a: &mut Assistant, ui: &mut egui::Ui| {
            if a.current.is_some() {
                ui.heading("AI assistant");
            }
            a.account_ui(ui);
        };
        if ui.available_width() >= 1040. {
            filaments::two_cards(ui, |ui, right| {
                // Reserve the reading's height before the first lookup so
                // that a refresh does not move the controls being edited.
                ui.set_min_height(114.);
                if right {
                    self.weekly.ui(ui, self.current.as_ref(), &self.log);
                } else {
                    account(self, ui);
                }
            });
        } else {
            account(self, ui);
            if self.scan.is_some() && self.current.is_none() {
                // Keep the label photo and Send controls in view when a
                // keyring notice and sign-in controls are both visible.
                ui.collapsing("Weekly ChatGPT usage", |ui| {
                    self.weekly.ui(ui, None, &self.log)
                });
            } else {
                self.weekly.ui(ui, self.current.as_ref(), &self.log);
            }
        }
    }
    pub(super) fn welcome(&mut self, ctx: &egui::Context) {
        if self.welcome {
            egui::Modal::new(egui::Id::new("plan-welcome")).show(ctx,|ui|{
                ui.set_max_width(330.);
                ui.heading("You're using your ChatGPT plan");
                ui.label("Eligible requests use your ChatGPT plan or credits. You can manage usage and limits in ChatGPT settings.");
                usage(ui);
                if primary(ui,"Got it"){self.welcome=false;}
            });
        }
    }
}

fn usage(ui: &mut egui::Ui) {
    if ui.link("Manage usage").clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(chat::USAGE_URL));
    }
}

impl Packet {
    fn is_current(&self, view: &View) -> bool {
        self.request.matches(&view.base)
            && self
                .request
                .shared_colors()
                .iter()
                .all(|c| view.stock.is_available(&c.profile_id))
    }

    fn prepare(
        b: &Bench,
        input: &Input,
        selected: usize,
        photos: &[(String, layerwork_media::Photo)],
        checkpoint: Option<&(String, usize)>,
        cancel: &AtomicBool,
        trace: Trace,
    ) -> Result<Self> {
        let labels: Vec<_> = photos.iter().map(|(l, _)| l.clone()).collect();
        let request = if let Some((rev, plate)) = checkpoint {
            Request::capture_at(b, input, selected, &labels, rev, *plate)?
        } else {
            Request::capture(b, input, selected, &labels)?
        };
        let images = media::encode(photos)?;
        anyhow::ensure!(!cancel.load(Ordering::Acquire), "Canceled");
        Ok(Self {
            trace,
            request,
            images,
            prompt: input.prompt.clone(),
        })
    }
}

impl Assistant {
    fn compose(
        &mut self,
        ui: &mut egui::Ui,
        v: &View,
        index: usize,
        past: Option<&workspace::Past>,
    ) -> bool {
        let d = past.map_or(&v.design, |p| &p.design);
        let mut intent = self.input.intent;
        ui.horizontal_wrapped(|ui| {
            for (choice, label) in [
                (Intent::Design, "Model"),
                (Intent::Reference, "From photo"),
                (Intent::Inspect, "Ask"),
                (Intent::History, "History"),
                (Intent::Test, "Test result"),
                (Intent::Label, "Scan label"),
                (Intent::Export, "Handoff"),
            ] {
                if past.is_none() || matches!(choice, Intent::History | Intent::Inspect) {
                    ui.selectable_value(&mut intent, choice, label);
                }
            }
        });
        if intent != self.input.intent {
            self.change_intent(intent);
        }
        let i = &mut self.input;
        ui.label(match intent{
            Intent::Design=>"Describe an edit or a new dimensioned part.",
            Intent::Reference=>"Describe the reference photo and the feature you measured.",
            Intent::Inspect=>"Ask about the selected geometry, fit or revisions. This mode only returns an explanation.",
            Intent::History if past.is_some()=>"Ask for a branch, tag or both from this checkpoint. Use distinct names. Your current draft stays in place.",
            Intent::History=>"Request a branch, tag or checkpoint. Branches and tags include every saved plate.",
            Intent::Test=>"Describe your physical test of the selected part at this checkpoint.",
            Intent::Export=>"Ask to prepare the local Studio handoff. File creation requires a separate confirmation.",
            Intent::Label=>"Add one or more label photos. Printed claims go to your profile editor for review.",
        });
        if self.log.is_enabled() {
            ui.label(crate::skin::strong(CHAT_LOG_NOTICE, 16.));
        }
        let wide = ui.available_width() >= 480.;
        let mut send = false;
        let prompt = ui
            .horizontal(|ui| {
                let space = if wide { 165. } else { 10. };
                let text = ui.add(
                    egui::TextEdit::multiline(&mut i.prompt)
                        .desired_width(ui.available_width() - space)
                        .hint_text("Describe what you want to make or change…")
                        .desired_rows(4)
                        .char_limit(8192),
                );
                if wide {
                    send = primary(ui, "Send to ChatGPT");
                }
                text
            })
            .inner;
        if std::mem::take(&mut self.focus_prompt) {
            prompt.request_focus();
            prompt.scroll_to_me(None);
        }
        if intent == Intent::Reference {
            ui.horizontal_wrapped(|ui| {
                ui.label("Measured reference length");
                ui.add(
                    egui::DragValue::new(&mut i.reference_mm)
                        .speed(0.1)
                        .suffix(" mm"),
                );
            });
            field(ui, "Hidden features (or unknown)", &mut i.hidden);
            field(
                ui,
                "Tolerances and intended fit (or unknown)",
                &mut i.tolerance,
            );
        }
        let part = d
            .scene
            .parts
            .get(index)
            .map_or("No selected part", |p| p.name.as_str());
        ui.strong(format!(
            "{} · {} · {} · plate {}",
            part,
            past.map_or(v.branch.as_str(), |p| &p.rev[..8]),
            printer_name(&d.scene.printer),
            d.plate()
        ));
        ui.label(if past.is_some() {
            "Send includes your conversation, the saved project at this checkpoint, history and any attachments. Your current draft stays local."
        } else {
            "Send includes your conversation, all plates, materials, stock colors, print settings, history, test notes and any attachments."
        });
        field(ui, "Compare with a revision (optional)", &mut i.compare);
        if !wide {
            send = primary(ui, "Send to ChatGPT");
        }
        send
    }
}

impl App {
    pub(super) fn attach_photo(&mut self, ctx: &egui::Context, path: String) {
        let task = media::load_photo(path.into());
        self.assistant.start(ctx, "Attaching photo", move |cancel| {
            Ok(ResultData::Media(task(cancel)?))
        });
    }

    fn attachment_controls(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut pick = None;
        if self.assistant.scan.is_none() {
            self.assistant.progress(ui);
        }
        let task = ui
            .add_enabled_ui(self.assistant.flight.is_none(), |ui| {
                self.assistant.attachments().ui(ui, &mut pick, &self.log)
            })
            .inner;
        if let Some(k) = pick {
            self.pick(&ctx, k);
        }
        if let Some(task) = task {
            self.assistant
                .start(&ctx, "Preparing media locally", move |cancel| {
                    Ok(ResultData::Media(task(cancel)?))
                });
        }
    }

    pub(super) fn assistant_update(&mut self, ctx: &egui::Context, update: Update, trace: Trace) {
        let a = &mut self.assistant;
        match update {
            Update::Ready(packet, target) => {
                let send = if a.scan.is_none()
                    && self.view.as_ref().is_some_and(|v| packet.is_current(v))
                {
                    a.send_packet(ctx, target, packet)
                } else {
                    packet
                        .trace
                        .step("Send message to ChatGPT")
                        .blocked("The project or inventory changed during preparation");
                    Err(anyhow!(
                        "The project or inventory changed. Press Send to use the latest details."
                    ))
                };
                if let Err(e) = send {
                    self.status = format!("{e:#}");
                    self.error = true;
                }
            }
            Update::LocalPair(p) => {
                // The proposed names and revision are fields in a review
                // card. Only the question appears as a chat message.
                a.show_local(
                    trace,
                    "Create a branch and tag from this checkpoint.".into(),
                    None,
                );
                a.approval = Some(p);
            }
            Update::Approval(p, packet) => {
                let trace = packet.trace.step("Show ChatGPT suggestion");
                trace.assistant_message(p.reply_text());
                trace.succeed("Suggestion awaits approval. Nothing applied");
                a.remember(&p.description);
                a.packet = Some(packet);
                a.approval = Some(p);
                a.input.prompt.clear();
                a.dialog = None;
                a.media.clear();
            }
            Update::Answer(text, request) => {
                let trace = request.step("Show ChatGPT reply");
                if let Some(rationale) = self.preview.as_ref().and_then(Preview::explanation) {
                    trace.assistant_message(rationale);
                    trace.succeed("Design changes await preview approval. Nothing applied");
                    a.remember(rationale);
                } else {
                    trace.assistant_message(&text);
                    trace.succeed("Explanation only. No changes proposed");
                    a.remember(&text);
                }
                let question = std::mem::take(&mut a.question);
                a.invalidate();
                a.input.prompt.clear();
                a.question = question;
                a.answer = text;
            }
            Update::LocalPins(label) => {
                let reply = self.preview.as_ref().and_then(Preview::explanation);
                a.show_local(trace, format!("{label}."), reply);
            }
            Update::Intent(i) => {
                a.choose_intent(i);
                if i == Intent::Reference || i == Intent::Label {
                    a.dialog = Some(Dialog::Attachments);
                } else {
                    a.focus_prompt = true;
                }
            }
            Update::Label(fields, images) => {
                a.invalidate();
                self.filaments.load_scan(*fields, images);
                self.panel = Panel::Materials;
            }
            Update::Evidence(photo) => {
                let _ = a.media.received(media::Change::Evidence(photo));
            }
        }
    }
    pub(super) fn collect_assistant(&mut self, ctx: &egui::Context) {
        let hidden = self.assistant.welcome || self.manage_account || self.picker.is_some();
        if hidden
            || self.panel != Panel::Assistant
            || self.assistant.dialog != Some(Dialog::Attachments)
            || self.model_state.dialog.is_some()
            || self.assistant.scan.is_some()
        {
            self.assistant.media.stop_phone();
        }
        if hidden {
            if let Some(scan) = &mut self.assistant.scan {
                scan.media.stop_phone();
            }
        }
        let visible = matches!(self.panel, Panel::Settings | Panel::Assistant)
            || self.manage_account
            || self.assistant.scan.is_some();
        self.assistant.restore_account(ctx, visible);
        self.assistant
            .checkpoint_changed(self.model_state.past.as_ref());
        self.assistant.receive(ctx);
        if self.busy
            || self.preview.is_some()
            || self
                .view
                .as_ref()
                .is_some_and(|v| self.assistant.hold_reply_away(v))
        {
            return;
        }
        let Some(response) = self.assistant.response.take() else {
            return;
        };
        let Some(packet) = self.assistant.packet.take() else {
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Some(cancel.clone());
        let trace = packet.trace.step("Interpret ChatGPT response");
        self.act(trace.clone(), move |b| {
            let answer = packet
                .request
                .interpret_with_progress(b, &response, |proposal| trace.progress(proposal))?;
            anyhow::ensure!(!cancel.load(Ordering::Acquire), "Canceled");
            let mut result = Notice {
                destination: Some(Panel::Assistant),
                ..Default::default()
            };
            match answer {
                Answer::Draft(review) => {
                    result.assistant =
                        Some(Update::Answer(review.title.clone(), packet.trace.clone()));
                    result.preview = Some(Preview::from_review(b, *review, true)?);
                }
                Answer::Explanation(text) => {
                    result.assistant = Some(Update::Answer(text, packet.trace.clone()))
                }
                Answer::Approval(p) => result.assistant = Some(Update::Approval(p, packet)),
            }
            Ok(result)
        });
    }
}

impl App {
    fn approval_ui(&mut self, ui: &mut egui::Ui) {
        let Some(approval) = &self.assistant.approval else {
            return;
        };
        ui.label(&approval.description);
        let label = match self.assistant.packet.as_ref().map(|p| p.request.intent) {
            Some(Intent::Label) => "Review fields in editor",
            Some(Intent::Export) => "Review handoff",
            _ => "Approve this action",
        };
        ui.horizontal_wrapped(|ui|{
            if crate::skin::action(ui, label,"check",0.,47.,true).clicked() {
                if let Some(action) = self.assistant.approval.take() {
                    let packet = self.assistant.packet.take();
                    let trace = match &packet {
                        Some(p) => self.log.user_action(match p.request.intent {
                            Intent::Label => "Review scanned label fields",
                            Intent::Export => "Review suggested Studio handoff",
                            Intent::Test => "Approve checkpoint observation",
                            Intent::History => "Approve ChatGPT history change",
                            _ => "Approve ChatGPT suggestion",
                        }, Some(&p.trace)),
                        None => self.log.user_action("Approve local branch and tag", self.assistant.local_trace.as_ref()),
                    };
                    self.assistant.invalidate();
                    self.act(trace, move |b| {
                        Ok(match action.accept(b)? {
                            Outcome::InspectExport=>Notice{show_studio:true,..note("Review the version and materials before exporting")},
                            Outcome::ReviewLabel(fields)=>{
                                let images=packet.map(|p|p.images.iter().map(|i|i.bytes.clone()).collect()).unwrap_or_default();
                                Notice{assistant:Some(Update::Label(fields,images)),..note("Check the printed claims and your own settings before saving")}
                            }
                            Outcome::Message(text)=>note(text),
                        })
                    });
                }
            }
            if ui.button("Discard suggestion").clicked() {self.assistant.discard_suggestion();}
        });
    }

    fn submit_request(&mut self) {
        let trace = self.assistant.send_trace();
        if self.busy {
            trace.blocked("A project operation is running");
            return;
        }
        if self.preview.is_some() || self.assistant.reviewing() {
            trace.blocked("Finish reviewing the pending response first");
            return;
        }
        if self.assistant.media.phone_active() {
            trace.blocked("Finish the phone photo transfer first");
            return;
        }
        if self.assistant.flight.is_some() {
            trace.blocked("Another assistant task is running");
            return;
        }
        let mut input = self.assistant.input.clone();
        input.conversation.clone_from(&self.assistant.turns);
        if input.prompt.trim().is_empty() {
            trace.blocked("The message is empty");
            self.assistant.focus_prompt = true;
            self.status = "Describe what you would like to make or change.".into();
            self.error = false;
            return;
        }
        let photos = match self.assistant.media.included() {
            Ok(photos) => photos,
            Err(e) => {
                trace.failed(&e);
                self.assistant.dialog = Some(Dialog::Attachments);
                self.status = format!("{e:#}");
                self.error = true;
                return;
            }
        };
        if matches!(input.intent, Intent::Reference | Intent::Label) && photos.is_empty() {
            trace.blocked("This request type needs a photo or video frame");
            self.assistant.dialog = Some(Dialog::Attachments);
            self.status = "Attach a photo or select a video frame.".into();
            self.error = false;
            return;
        }
        if input.intent == Intent::Reference
            && (!(0.01..=10_000.).contains(&input.reference_mm)
                || input.hidden.trim().is_empty()
                || input.tolerance.trim().is_empty())
        {
            trace.blocked("Reference length, hidden features or tolerance missing or invalid");
            self.assistant.dialog = Some(Dialog::Context);
            self.status = "Enter a reference length and describe the hidden features and fit, or enter unknown.".into();
            self.error = false;
            return;
        }
        let target = match self.assistant.send_target() {
            Ok(target) => target,
            Err(e) => {
                trace.blocked(e);
                self.assistant.dialog = None;
                self.manage_account = true;
                self.status = e.to_string();
                self.error = false;
                return;
            }
        };
        let selected = self.selected;
        let checkpoint = self.assistant.checkpoint.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Some(cancel.clone());
        trace.progress(if checkpoint.is_some() {
            "Preparing saved checkpoint context"
        } else {
            "Preparing current project context"
        });
        self.act(trace.clone(), move |b| {
            let packet = Packet::prepare(
                b,
                &input,
                selected,
                &photos,
                checkpoint.as_ref(),
                &cancel,
                trace,
            )?;
            Ok(Notice {
                assistant: Some(Update::Ready(Arc::new(packet), target)),
                destination: Some(Panel::Assistant),
                ..Default::default()
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_close_ends_only_a_logged_preview_from_the_current_opt_in() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let b = Bench::create(&dir.path().join("pins"), true, dir.path())?;
        let review = Review::new(&b, "Suggested changes", b.design.clone())?;
        let mut preview = Preview::from_review(&b, review, true)?;
        let mut a = Assistant::default();
        a.log = diagnostics::Log::new(dir.path().join("logs"));

        preview.trace = Some(a.log.start("Old preview"));
        a.log.set_enabled(true)?;
        a.close_reviews(Some(&preview));
        assert!(a.log.read()?.is_empty());

        preview.trace = Some(a.send_trace());
        a.close_reviews(Some(&preview));
        let records = a
            .log
            .read()?
            .lines()
            .map(serde_json::from_str)
            .collect::<serde_json::Result<Vec<diagnostics::Record>>>()?;
        let outcome = records.last().unwrap();
        assert_eq!(records[0].id, outcome.id);
        assert_eq!(outcome.action, "Discard preview");
        assert_eq!(outcome.status, "canceled");
        assert!(outcome
            .reason
            .as_ref()
            .unwrap()
            .contains("Layerwork closed"));

        a.log.clear()?;
        a.close_reviews(Some(&preview));
        assert!(a.log.read()?.is_empty());
        Ok(())
    }

    #[test]
    fn weekly_reading_and_send_fit_the_assistant_workspace() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let b = Bench::create(&dir.path().join("pins"), true, dir.path())?;
        let view = View::read(&b)?;
        for width in [320., 440., 855., 1080., 1280.] {
            let ctx = egui::Context::default();
            let mut a = Assistant::default();
            let now = chat::unix_now();
            a.weekly.response(chat::WeeklyUsage {
                used_percent: 37.,
                resets_at: Some(now + 170_000),
                checked_at: now,
                account_hint: "d…@example.org".into(),
            });
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 1650.),
                )),
                ..Default::default()
            };
            let frame = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(9., 8.);
                    ui.spacing_mut().interact_size = egui::vec2(48., 48.);
                    ui.spacing_mut().button_padding = egui::vec2(9., 6.);
                    let available = ui.available_width();
                    a.account_and_usage(ui);
                    ui.separator();
                    filaments::two_cards(ui, |ui, right| {
                        if !right {
                            assert!(!a.compose(ui, &view, 0, None));
                        }
                    });
                    assert!(
                        ui.min_rect().width() <= available + 1.,
                        "content at {width} points: {:?}",
                        ui.min_rect()
                    );
                });
            });
            for name in ["37% used · 63% left", "Send to ChatGPT"] {
                let text = frame
                    .shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        egui::Shape::Text(t) if t.galley.text() == name => Some(t),
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("Missing {name} at {width} points"));
                if width == 1280. {
                    // 800 minus project navigation, title and status area.
                    assert!(
                        text.pos.y + text.galley.size().y <= 520.,
                        "{name} below the fold"
                    );
                }
            }
        }
        Ok(())
    }

    #[test]
    fn included_colors_require_current_inventory_when_sending() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let b = Bench::create(&dir.path().join("pins"), true, dir.path())?;
        let id = b.save_profile(crate::materials::example_filaments()[0].clone())?;
        let mut assistant = Assistant::default();
        assistant.input.prompt = "Recolor the pin".into();
        let cancel = AtomicBool::new(false);
        let shared = Packet::prepare(
            &b,
            &assistant.input,
            0,
            &[],
            None,
            &cancel,
            Trace::default(),
        )?;
        assert!(shared
            .request
            .shared_colors()
            .iter()
            .any(|f| f.profile_id == id));
        assert!(shared.is_current(&View::read(&b)?));
        b.lib.set_profile_archived(&id, true)?;
        let view = View::read(&b)?;
        assert!(!shared.is_current(&view));
        assistant.invalidate();
        assert_eq!(assistant.input.prompt, "Recolor the pin");
        Ok(())
    }
}
