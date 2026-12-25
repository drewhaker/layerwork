//! Native account controls, local review of outbound context and explicit
//! acceptance of typed suggestions. A separate worker never owns the project.
mod accounts;
mod conversation;
mod history;
mod library;
mod weekly;
use super::*;
use crate::assistant::{self, Answer, Input, Intent, Outcome, Pending, Request};
use conversation::Dialog;
use layerwork_chatgpt::{self as chat, Account, Image, Model};
use std::sync::atomic::{AtomicBool, Ordering};

const LABEL_PROMPT: &str = "Read the printed label. Keep missing or uncertain values unknown.";
const LABEL_SUMMARY: &str =
    "Label scan · Only your prompt, approved pictures and request identifiers";

pub(super) struct Packet {
    request: Request,
    images: Vec<Image>,
    labels: Vec<String>,
    summary: String,
    prompt: String,
    thumbnails: Vec<layerwork_media::Preview>,
}
pub(super) enum Update {
    Ready(Arc<Packet>),
    Approval(Box<Pending>),
    Answer(String),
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
    LabelPacket(Arc<Packet>),
}
struct Flight {
    label: &'static str,
    receiver: mpsc::Receiver<Result<ResultData>>,
    cancel: Arc<AtomicBool>,
}
#[derive(Default)]
pub(super) struct Assistant {
    weekly: weekly::Meter,
    dialog: Option<Dialog>,
    checkpoint: Option<(String, usize)>,
    live_input: Option<Input>,
    names: [String; 2],
    question: String,
    pub(super) local: bool,
    default_profiles: bool,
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
    confirmed: bool,
    approval: Option<Box<Pending>>,
    answer: String,
    response: Option<String>,
    previews: Vec<egui::TextureHandle>,
}
impl Drop for Assistant {
    fn drop(&mut self) {
        if let Some(f) = &self.flight {
            f.cancel.store(true, Ordering::Release);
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
        self.weekly.strip(ui, rect, self.current.as_ref())
    }
    pub(super) fn account_controls(&mut self, ui: &mut egui::Ui) {
        self.account_ui(ui);
        ui.separator();
        self.weekly.ui(ui, self.current.as_ref());
    }
    pub(super) fn default_profiles(&mut self, enabled: bool) {
        self.default_profiles = enabled;
        if self.packet.is_none() && self.flight.is_none() && self.input.prompt.is_empty() {
            self.input.profiles = enabled;
        }
    }
    pub(super) fn reviewing(&self) -> bool {
        self.packet.is_some() || self.approval.is_some()
    }
    fn start(
        &mut self,
        ctx: &egui::Context,
        label: &'static str,
        job: impl FnOnce(&AtomicBool) -> Result<ResultData> + Send + 'static,
    ) {
        if self.flight.is_some() {
            return;
        }
        self.error = false;
        self.status.clear();
        let (tx, rx) = mpsc::sync_channel(1);
        let flag = Arc::new(AtomicBool::new(false));
        let ctx = ctx.clone();
        self.flight = Some(Flight {
            label,
            receiver: rx,
            cancel: flag.clone(),
        });
        thread::spawn(move || {
            let result = job(&flag);
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    pub(super) fn invalidate(&mut self) {
        if let Some(scan) = &mut self.scan {
            scan.reset();
        }
        self.packet = None;
        self.dialog = None;
        self.local = false;
        self.question.clear();
        self.confirmed = false;
        self.input.include_colors = false;
        self.approval = None;
        self.answer.clear();
        self.response = None;
        self.media.clear_consent();
        self.previews.clear();
    }
    pub(super) fn reset_project(&mut self) {
        self.scan = None;
        self.invalidate();
        self.input = Input {
            profiles: self.default_profiles,
            ..Default::default()
        };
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
            profiles: self.default_profiles,
            ..Default::default()
        };
        if intent == Intent::Label {
            self.input.prompt = LABEL_PROMPT.into();
        }
    }
    fn select(&mut self, ctx: &egui::Context, account: Account) {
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
            self.confirmed = false;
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
        self.flight = None;
        if canceled
            && !matches!(
                &result,
                Ok(ResultData::Logout(_) | ResultData::Login(_) | ResultData::ModelSaved(_))
            )
        {
            self.status = "Canceled. Nothing was applied.".into();
            self.confirmed = false;
            return;
        }
        match result {
            Err(e) => {
                self.error = true;
                self.confirmed = false;
                self.status = format!("{e:#}");
            }
            Ok(ResultData::Login(a)) => self.select(ctx, a),
            Ok(ResultData::Models(models)) => self.apply_models(ctx, models),
            Ok(ResultData::ModelSaved(model)) => {
                if let Some(active) = &mut self.current {
                    active.model = Some(model);
                    if let Some(saved) = self.accounts.iter_mut().find(|a| a.id == active.id) {
                        saved.model.clone_from(&active.model);
                    }
                }
            }
            Ok(ResultData::Logout(remote)) => {
                self.weekly = Default::default();
                if let Some(previous) = self.current.take() {
                    if let Some(a) = self.accounts.iter_mut().find(|a| a.id == previous.id) {
                        a.signed_in = false;
                        a.plan_enabled = false;
                        a.selected = false;
                    }
                }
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
                    self.status = e.to_string();
                    self.error = true;
                }
            }
            Ok(ResultData::LabelPacket(packet)) => {
                if let Some(scan) = &mut self.scan {
                    scan.review(packet);
                }
            }
            Ok(ResultData::Answer(text, usage)) => {
                if let Some(r) = usage {
                    self.weekly.response(r);
                }
                self.confirmed = false;
                if let Some(scan) = &mut self.scan {
                    self.previews.clear();
                    if let Err(err) = scan.read(&text) {
                        self.status = format!("{err:#}");
                        self.error = true;
                    }
                } else {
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
                    self.weekly.ui(ui, self.current.as_ref());
                } else {
                    account(self, ui);
                }
            });
        } else {
            account(self, ui);
            self.weekly.ui(ui, self.current.as_ref());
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

    fn thumbnails(images: &[Image], cancel: &AtomicBool) -> Result<Vec<layerwork_media::Preview>> {
        images
            .iter()
            .map(|image| Ok(layerwork_media::decode_photo(&image.bytes, cancel)?.thumbnail(512)))
            .collect()
    }

    fn prepare(
        b: &Bench,
        input: &Input,
        selected: usize,
        photos: &[(String, layerwork_media::Photo)],
        checkpoint: Option<&(String, usize)>,
        cancel: &AtomicBool,
    ) -> Result<Self> {
        let labels: Vec<_> = photos.iter().map(|(l, _)| l.clone()).collect();
        let request = if let Some((rev, plate)) = checkpoint {
            Request::capture_at(b, input, selected, &labels, rev, *plate)?
        } else {
            Request::capture(b, input, selected, &labels)?
        };
        let images = media::encode(photos)?;
        let thumbnails = Self::thumbnails(&images, cancel)?;
        let summary = if input.intent == Intent::Label {
            LABEL_SUMMARY.to_owned()
        } else {
            let mut saved;
            let d = if let Some((rev, plate)) = checkpoint {
                saved = Design::read_supported(&b.project.scene(rev)?)?;
                saved.select(*plate)?;
                &saved
            } else {
                &b.design
            };
            let location = if let Some((rev, _)) = checkpoint {
                format!("Read-only checkpoint {}", filaments::short(rev))
            } else {
                format!(
                    "{} · {}",
                    b.project.branch()?,
                    filaments::short(&b.project.head()?)
                )
            };
            let items = if input.full_plate {
                format!(
                    "Entire plate · {} {}",
                    d.scene.parts.len(),
                    if d.scene.parts.len() == 1 {
                        "part"
                    } else {
                        "parts"
                    }
                )
            } else {
                d.scene.parts.get(selected).map_or_else(
                    || "No part".to_owned(),
                    |p| format!("Selected part · {}", p.name),
                )
            };
            let fields = [
                (input.profiles, "material settings"),
                (
                    !request.shared_colors().is_empty(),
                    "available filaments and current part colors",
                ),
                (input.include_history, "history"),
                (input.tests, "test notes"),
            ]
            .into_iter()
            .filter_map(|(b, label)| b.then_some(label))
            .collect::<Vec<_>>();
            format!(
                "{} · plate {} · {} · {}\nGeometry, measurements, fit and printer settings{}",
                items,
                d.plate(),
                printer_name(&d.scene.printer),
                location,
                if fields.is_empty() {
                    String::new()
                } else {
                    format!(", {}", fields.join(", "))
                }
            )
        };
        Ok(Self {
            request,
            summary,
            prompt: input.prompt.clone(),
            images,
            labels,
            thumbnails,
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
        let wide = ui.available_width() >= 480.;
        let mut review = false;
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
                    review = primary(ui, "Review request");
                }
                text
            })
            .inner;
        if std::mem::take(&mut self.focus_prompt) {
            prompt.request_focus();
            prompt.scroll_to_me(None);
        }
        if intent == Intent::Reference || (intent == Intent::Design && d.scene.parts.is_empty()) {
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
        if intent != Intent::Label {
            let p = d
                .scene
                .parts
                .get(index)
                .map_or("No selected part", |p| p.name.as_str());
            ui.strong(format!(
                "{} · {} · {} · plate {}",
                p,
                past.map_or(v.branch.as_str(), |p| &p.rev[..8]),
                printer_name(&d.scene.printer),
                d.plate()
            ));
            ui.label(if past.is_some() {
                "Shares the saved geometry, printer and fit at this checkpoint. Your current draft stays private."
            }else{
                "Includes the selected dimensions, printer, fit summary, branch and checkpoint."
            });
            if matches!(intent, Intent::Design | Intent::Reference) && !d.scene.parts.is_empty() {
                ui.checkbox(
                    &mut i.include_colors,
                    "Share filament colors for recoloring or color bands",
                );
                if i.include_colors {
                    ui.label("Shares compatible in-stock profile IDs, names and hex colors, plus the selected parts’ colors and band positions. Spool labels and lot numbers stay local.");
                    let width = ui.available_width();
                    ui.add(
                        line(&mut i.color_filter, width)
                            .hint_text("Filter by name or hex code (optional)")
                            .char_limit(96),
                    );
                    ui.weak("Try “Make the top 3 mm of this part gold.” You can review up to four bands before applying.");
                }
            }
            let columns = if ui.available_width() >= 560. { 2 } else { 1 };
            let mut options = [
                (&mut i.full_plate, "Include all parts on this plate"),
                (&mut i.profiles, "Include material and process settings"),
                (&mut i.tests, "Include selected test notes and outcomes"),
                (
                    &mut i.include_history,
                    "Include recent checkpoints, branches and tags",
                ),
            ];
            for row in options.chunks_mut(columns) {
                ui.columns(columns, |cells| {
                    for (cell, (flag, text)) in cells.iter_mut().zip(row) {
                        cell.checkbox(flag, *text);
                    }
                });
            }
            if i.include_history {
                field(ui, "Compare with a revision (optional)", &mut i.compare);
            }
        }
        if !wide {
            review = primary(ui, "Review request");
        }
        review
    }
    fn review(&mut self, ui: &mut egui::Ui, v: &View) {
        let Some(packet) = self.packet.clone() else {
            return;
        };
        let fresh = packet.is_current(v);
        if self.review_packet(ui, packet, fresh) {
            self.focus_prompt = true;
            self.question.clear();
            self.packet = None;
        }
    }

    /// Review and send exactly this packet. Returning true takes the caller
    /// back to its own editor without touching any other draft.
    fn review_packet(&mut self, ui: &mut egui::Ui, packet: Arc<Packet>, fresh: bool) -> bool {
        ui.heading("Review before sharing");
        ui.label("Check the included details and each photo for private information.");
        card(ui, ui.available_width(), |ui| {
            ui.strong(&packet.prompt);
            ui.label(&packet.summary);
        });
        let colors = packet.request.shared_colors();
        if !colors.is_empty() {
            ui.strong(format!("Shared filament colors · {}", colors.len()));
            egui::ScrollArea::vertical()
                .id_salt("shared-colors")
                .max_height(148.)
                .show(ui, |ui| {
                    ui.spacing_mut().interact_size.y = 22.;
                    for c in colors {
                        ui.horizontal_wrapped(|ui| {
                            let color = Color32::from_hex(&c.hex).unwrap_or(Color32::GRAY);
                            let (rect, _) =
                                ui.allocate_exact_size(egui::vec2(20., 20.), egui::Sense::hover());
                            ui.painter().circle_filled(rect.center(), 9., color);
                            ui.painter().circle_stroke(
                                rect.center(),
                                9.,
                                egui::Stroke::new(1., Color32::from_black_alpha(70)),
                            );
                            ui.label(&c.name);
                            ui.monospace(format!(
                                "{} · {}",
                                c.hex,
                                filaments::short(&c.profile_id)
                            ));
                        });
                    }
                });
        }
        ui.collapsing("Exact text and context", |ui| {
            egui::ScrollArea::vertical()
                .id_salt("context")
                .max_height(250.)
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(egui::RichText::new(&packet.request.text).monospace())
                            .wrap()
                            .selectable(true),
                    );
                });
        });
        ui.collapsing("Model instructions", |ui| {
            ui.label(assistant::INSTRUCTIONS);
        });
        if self.previews.len() != packet.thumbnails.len() {
            self.previews = packet
                .thumbnails
                .iter()
                .map(|p| {
                    ui.ctx().load_texture(
                        "Approved JPEG",
                        egui::ColorImage::from_rgba_unmultiplied(
                            [p.width as usize, p.height as usize],
                            &p.rgba,
                        ),
                        Default::default(),
                    )
                })
                .collect();
        }
        for (label, texture) in packet.labels.iter().zip(&self.previews) {
            ui.strong(label);
            let size = texture.size_vec2();
            let factor = (ui.available_width() / size.x).min(280. / size.y).min(1.);
            ui.image((texture.id(), size * factor));
        }
        if packet.images.is_empty() {
            ui.label("No media included.");
        }
        let active = self
            .current
            .as_ref()
            .filter(|a| a.signed_in && a.plan_enabled);
        let ready = active
            .zip(self.model.as_ref())
            .map(|(a, m)| (a.id.clone(), m.slug.clone()));
        if active.is_some() && self.model.is_none() {
            ui.label("Load models and choose one before sending.");
        } else if ready.is_none() {
            ui.label("Sign in and select an eligible model to send. You can review locally without an account.");
        }
        if !fresh {
            ui.colored_label(
                Color32::DARK_RED,
                "The project or shared colors changed. Prepare a fresh request.",
            );
        }
        ui.checkbox(
            &mut self.confirmed,
            match packet.images.len() {
                0 => "I approve sending this request to ChatGPT".to_owned(),
                1 => "I approve sending this request and image to ChatGPT".to_owned(),
                n => format!("I approve sending this request and {n} images to ChatGPT"),
            },
        );
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    self.confirmed
                        && ready.is_some()
                        && fresh
                        && self.flight.is_none()
                        && !self.checking_accounts(),
                    egui::Button::new("Send to ChatGPT"),
                )
                .clicked()
            {
                let (id, model) = ready.unwrap();
                self.confirmed = false;
                self.start(ui.ctx(), "Waiting for ChatGPT", move |flag| {
                    let (text, weekly) = chat::complete_with_usage(
                        &id,
                        &model,
                        assistant::INSTRUCTIONS,
                        &packet.request.text,
                        &packet.images,
                        flag,
                    )?;
                    Ok(ResultData::Answer(text, weekly))
                });
            }
            if ui.button("Back to editing").clicked()
                || (!self.welcome
                    && !ui.memory(|m| m.any_popup_open())
                    && ui.input_mut(|keys| {
                        keys.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                    }))
            {
                self.confirmed = false;
                self.previews.clear();
                return true;
            }
            false
        })
        .inner
    }
}

impl App {
    fn attachment_controls(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut pick = None;
        self.assistant.progress(ui);
        let task = ui
            .add_enabled_ui(self.assistant.flight.is_none(), |ui| {
                self.assistant.attachments().ui(ui, &mut pick)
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

    pub(super) fn assistant_update(&mut self, update: Update) {
        let a = &mut self.assistant;
        match update {
            Update::Ready(packet) => {
                a.dialog = Some(Dialog::Review);
                a.question.clone_from(&packet.prompt);
                a.packet = Some(packet);
                a.confirmed = false;
                a.answer.clear();
                a.previews.clear();
                a.status.clear();
            }
            Update::LocalPair(p) => {
                a.invalidate();
                a.question = "Create a branch and tag from this checkpoint.".into();
                a.approval = Some(p);
                a.local = true;
            }
            Update::Approval(p) => {
                a.approval = Some(p);
                a.input.prompt.clear();
                a.dialog = None;
                a.media.clear_consent();
            }
            Update::Answer(text) => {
                let question = std::mem::take(&mut a.question);
                a.invalidate();
                a.input.prompt.clear();
                a.question = question;
                a.answer = text;
            }
            Update::LocalPins(label) => {
                a.invalidate();
                a.question = format!("{label}.");
                a.local = true;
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
        let visible = matches!(self.panel, Panel::Settings | Panel::Assistant)
            || self.manage_account
            || self.assistant.scan.is_some();
        self.assistant.restore_account(ctx, visible);
        self.assistant
            .checkpoint_changed(self.model_state.past.as_ref());
        self.assistant.receive(ctx);
        if self.busy || self.preview.is_some() {
            return;
        }
        let Some(response) = self.assistant.response.take() else {
            return;
        };
        let Some(packet) = self.assistant.packet.clone() else {
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Some(cancel.clone());
        self.act(move |b| {
            let answer = packet.request.interpret(b, &response)?;
            anyhow::ensure!(!cancel.load(Ordering::Acquire), "Canceled");
            let mut result = Notice {
                destination: Some(Panel::Assistant),
                ..Default::default()
            };
            match answer {
                Answer::Draft(review) => {
                    result.preview = Some(Preview::from_review(b, *review, true)?);
                    result.assistant = Some(Update::Answer(String::new()));
                }
                Answer::Explanation(text) => result.assistant = Some(Update::Answer(text)),
                Answer::Approval(p) => result.assistant = Some(Update::Approval(p)),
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
                    self.assistant.invalidate();
                    self.act(move |b| {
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
            if ui.button("Discard suggestion").clicked() {self.assistant.invalidate();}
        });
    }

    fn submit_request(&mut self) {
        if self.busy
            || self.preview.is_some()
            || self.assistant.flight.is_some()
            || self.assistant.reviewing()
        {
            return;
        }
        let input = self.assistant.input.clone();
        if input.prompt.trim().is_empty() {
            self.assistant.focus_prompt = true;
            self.status = "Describe what you would like to make or change.".into();
            self.error = false;
            return;
        }
        let photos = self.assistant.media.approved();
        if matches!(input.intent, Intent::Reference | Intent::Label) && photos.is_empty() {
            self.assistant.dialog = Some(Dialog::Attachments);
            self.status = "Choose and approve a still to include.".into();
            self.error = false;
            return;
        }
        let selected = self.selected;
        let checkpoint = self.assistant.checkpoint.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Some(cancel.clone());
        self.act(move |b| {
            let packet =
                Packet::prepare(b, &input, selected, &photos, checkpoint.as_ref(), &cancel)?;
            Ok(Notice {
                assistant: Some(Update::Ready(Arc::new(packet))),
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
    fn weekly_reading_and_review_fit_the_assistant_workspace() -> Result<()> {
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
            for name in [
                "37% used · 63% left",
                "Share filament colors for recoloring or color bands",
                "Review request",
            ] {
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
    fn color_sharing_requires_opt_in_and_a_current_inventory_on_review() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let b = Bench::create(&dir.path().join("pins"), true, dir.path())?;
        let id = b.save_profile(crate::materials::example_filaments()[0].clone())?;
        let mut assistant = Assistant::default();
        assistant.input.prompt = "Recolor the pin".into();
        let cancel = AtomicBool::new(false);
        let plain = Packet::prepare(&b, &assistant.input, 0, &[], None, &cancel)?;
        assert!(plain.request.shared_colors().is_empty());
        assert!(!plain.summary.contains("available filaments"));
        assistant.input.include_colors = true;
        let shared = Packet::prepare(&b, &assistant.input, 0, &[], None, &cancel)?;
        assert!(shared.summary.contains("available filaments"));
        assert!(shared.is_current(&View::read(&b)?));
        b.lib.set_profile_archived(&id, true)?;
        let view = View::read(&b)?;
        assert!(!shared.is_current(&view));
        assert!(plain.is_current(&view));
        assistant.invalidate();
        assert!(!assistant.input.include_colors);
        assert_eq!(assistant.input.prompt, "Recolor the pin");
        Ok(())
    }
}
