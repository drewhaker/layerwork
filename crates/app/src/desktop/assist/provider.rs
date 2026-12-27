//! A send target is captured before local preparation and rechecked before
//! dispatch. Only the selected adapter receives the bounded request.
use super::*;
use serde::{Deserialize, Serialize};

pub(super) mod api;
mod cli;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(in crate::desktop) enum Provider {
    #[default]
    ChatGPT,
    Gemini,
    Claude,
    Grok,
    Bedrock,
    Ollama,
    Compatible,
}

impl Provider {
    pub(in crate::desktop) const ALL: [Self; 7] = [
        Self::ChatGPT,
        Self::Gemini,
        Self::Claude,
        Self::Grok,
        Self::Bedrock,
        Self::Ollama,
        Self::Compatible,
    ];
    pub(super) fn endpoint(self) -> bool {
        matches!(
            self,
            Self::Grok | Self::Bedrock | Self::Ollama | Self::Compatible
        )
    }
    pub(in crate::desktop) fn name(self) -> &'static str {
        match self {
            Self::ChatGPT => "ChatGPT",
            Self::Gemini => "Gemini",
            Self::Claude => "Claude",
            Self::Grok => "Grok",
            Self::Bedrock => "AWS Bedrock",
            Self::Ollama => "Ollama",
            Self::Compatible => "OpenAI-compatible",
        }
    }
    pub(super) fn send_label(self) -> &'static str {
        match self {
            Self::ChatGPT => "Send to ChatGPT",
            Self::Gemini => "Send to Gemini",
            Self::Claude => "Send to Claude",
            Self::Grok => "Send to Grok",
            Self::Bedrock => "Send to AWS Bedrock",
            Self::Ollama => "Send to local Ollama",
            Self::Compatible => "Send to selected API",
        }
    }
    fn models(self) -> &'static [&'static str] {
        match self {
            Self::ChatGPT | Self::Grok | Self::Bedrock | Self::Ollama | Self::Compatible => &[],
            Self::Gemini => &["pro", "flash"],
            Self::Claude => &["sonnet", "opus", "haiku"],
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) enum Connection {
    Endpoint(api::Target),
    ChatGPT {
        account: String,
        model: String,
    },
    Local {
        provider: Provider,
        program: PathBuf,
        model: String,
    },
}

impl Connection {
    pub(super) fn complete(&self, packet: &Packet, cancel: &AtomicBool) -> Result<ResultData> {
        let (text, weekly) = match self {
            Self::Endpoint(target) => (
                target.complete(
                    packet.request.instructions(),
                    &packet.request.text,
                    &packet.images,
                    cancel,
                )?,
                None,
            ),
            Self::ChatGPT { account, model } => chat::complete_with_usage(
                account,
                model,
                packet.request.instructions(),
                &packet.request.text,
                &packet.images,
                cancel,
            )?,
            Self::Local {
                provider,
                program,
                model,
            } => (
                cli::complete(
                    *provider,
                    program,
                    model,
                    packet.request.instructions(),
                    &packet.request.text,
                    &packet.images,
                    cancel,
                )?,
                None,
            ),
        };
        Ok(ResultData::Answer(text, weekly))
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Choice {
    pub(super) provider: Provider,
    pub(super) model: String,
}

impl Choice {
    fn path() -> Result<PathBuf> {
        Ok(crate::platform::config_dir()?.join("assistant-provider.json"))
    }

    fn read() -> Result<Self> {
        let path = Self::path()?;
        let value: Self = match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        anyhow::ensure!(
            value.provider == Provider::ChatGPT
                || value.provider.endpoint()
                || value.provider.models().contains(&value.model.as_str()),
            "Choose a supported model"
        );
        Ok(value)
    }

    fn save(&self) -> Result<()> {
        preferences::write_config(&Self::path()?, &serde_json::to_vec(self)?)
    }
}

impl Assistant {
    pub(in crate::desktop) fn load_provider(&mut self) {
        match Choice::read() {
            Ok(choice) => {
                self.choice = choice;
                if self.provider().endpoint() {
                    self.endpoint = api::Editor::load(self.provider());
                    self.choice.model = self.endpoint_model();
                }
            }
            Err(_) => {
                self.provider_error = true;
                self.error = true;
                self.status = "Choose an assistant provider again in Manage account.".into();
            }
        }
    }

    pub(in crate::desktop) fn provider(&self) -> Provider {
        self.choice.provider
    }

    pub(super) fn connection(&self) -> Result<Connection, &'static str> {
        if self.provider_error {
            return Err("Choose an assistant provider again in Manage account.");
        }
        if self.provider().endpoint() {
            return Ok(Connection::Endpoint(self.endpoint_target()?));
        }
        if self.provider() != Provider::ChatGPT {
            return Ok(Connection::Local {
                provider: self.provider(),
                program: cli::find(self.provider()).ok_or(match self.provider() {
                    Provider::Claude => {
                        "Install Claude Code and sign in with claude before sending."
                    }
                    _ => "Install Antigravity CLI and sign in with agy acp --login before sending.",
                })?,
                model: self.choice.model.clone(),
            });
        }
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
        Ok(Connection::ChatGPT {
            account: account.id.clone(),
            model: model.slug.clone(),
        })
    }

    fn select_provider(&mut self, provider: Provider) {
        if provider != self.provider() {
            // A returning ChatGPT keyring lookup must not invalidate a CLI session.
            if self.checking_accounts() {
                self.lookup = accounts::Lookup::Pending;
            }
            self.forget_history();
            self.invalidate();
            self.input.conversation.clear();
            if let Some(input) = &mut self.live_input {
                input.conversation.clear();
            }
            self.weekly = Default::default();
            self.endpoint = if provider.endpoint() {
                api::Editor::load(provider)
            } else {
                Default::default()
            };
            self.choice = Choice {
                provider,
                model: provider
                    .models()
                    .first()
                    .copied()
                    .unwrap_or_default()
                    .into(),
            };
            if provider.endpoint() {
                self.choice.model = self.endpoint_model();
            }
        }
        self.provider_error = false;
        self.status.clear();
        self.error = false;
    }

    pub(super) fn provider_picker(&mut self, ui: &mut egui::Ui, enabled: bool) {
        if self.endpoint.worker.is_some() {
            ui.spinner();
            ui.label("Checking provider settings…");
            return;
        }
        let selected = self.provider();
        let mut next = selected;
        let mut changed = false;
        ui.add_enabled_ui(enabled, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong("Assistant");
                for provider in Provider::ALL {
                    if ui.selectable_value(&mut next, provider, provider.name())
                        .on_hover_text("Switching providers clears the current conversation and project attachments.")
                        .clicked() && (next != selected || self.provider_error) {
                        self.select_provider(next);
                        changed = true;
                    }
                }
            });
            if self.provider_error {
                ui.colored_label(ui.visuals().error_fg_color, "Select a provider to replace the unreadable preference.");
            }
            if next.endpoint() {
                self.endpoint_ui(ui);
            } else if next != Provider::ChatGPT {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Model");
                    for &model in next.models() {
                        changed |= ui.selectable_value(&mut self.choice.model, model.into(), model).changed();
                    }
                });
                ui.label(if next == Provider::Gemini {
                    "Install Google Antigravity CLI and run agy acp --login in a terminal."
                } else {
                    "Install Claude Code and run claude in a terminal to sign in."
                });
                if let Some(path) = cli::find(next) {
                    ui.add(egui::Label::new(format!("Using {}", path.display())).wrap());
                } else {
                    ui.colored_label(ui.visuals().error_fg_color, "Program not found. Check PATH and reopen Layerwork.");
                }
                ui.label("Check the signed-in CLI account and billing before sending. CLI settings, hooks and retention can apply. Clear conversation before changing CLI accounts.");
            }
        });
        if !enabled {
            ui.weak("Finish the current request or review before changing providers.");
        }
        if changed && self.choice.save().is_err() {
            self.error = true;
            self.status =
                "Could not save the provider. This choice applies to this window only.".into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_drops_context_and_cannot_dispatch_pending_chatgpt_input() -> Result<()> {
        let root = tempfile::tempdir()?;
        let b = Bench::create(&root.path().join("Pins"), true, root.path())?;
        let mut a = Assistant::default();
        a.fixture(|_, _| panic!("stale request sent"));
        a.turns
            .push(("private exchange".into(), "private reply".into()));
        a.input.prompt = "Ask about this".into();
        let original = a.send_target().unwrap();
        let packet = Packet::prepare(
            &b,
            &a.input,
            0,
            &[],
            None,
            &AtomicBool::new(false),
            Trace::default(),
        )?;
        a.select_provider(Provider::Gemini);
        assert!(a.turns.is_empty());
        assert!(a
            .send_packet(&egui::Context::default(), original, Arc::new(packet))
            .is_err());
        assert!(a.flight.is_none());
        assert_eq!(a.input.prompt, "Ask about this");
        a.select_provider(Provider::ChatGPT);
        assert!(a.connection().is_ok());
        assert!(a.turns.is_empty());
        Ok(())
    }
}
