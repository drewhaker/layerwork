//! Non-ChatGPT endpoints. Only public routing metadata is kept in settings.
//! Credential lookup is deferred until dispatch, with the exact target bound
//! to the stored key. No retries, redirects, inherited proxies or fallback.
use super::*;
use anyhow::{bail, ensure};
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::{Client, Url};
use serde_json::{json, Value};
use std::time::Duration;
use zeroize::Zeroizing;

const INVALID: &str = "The selected provider returned an incomplete or unsupported response.";
const FAILED: &str = "Could not reach the selected endpoint. Check its address and availability.";

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::desktop::assist) struct Target {
    provider: Provider,
    model: String,
    location: String,
    account: String,
    revision: String,
}

impl Target {
    fn blank(provider: Provider) -> Self {
        Self {
            provider,
            model: String::new(),
            location: match provider {
                Provider::Bedrock => "us-east-1".into(),
                _ => String::new(),
            },
            account: String::new(),
            revision: String::new(),
        }
    }

    fn path(provider: Provider) -> Result<PathBuf> {
        let name = match provider {
            Provider::Grok => "grok",
            Provider::Bedrock => "bedrock",
            Provider::Ollama => "ollama",
            Provider::Compatible => "compatible",
            _ => bail!("Choose an endpoint provider"),
        };
        Ok(crate::platform::config_dir()?.join(format!("assistant-{name}.json")))
    }

    fn read(provider: Provider) -> Result<Self> {
        let target: Self = serde_json::from_slice(&std::fs::read(Self::path(provider)?)?)?;
        ensure!(
            target.provider == provider && uuid::Uuid::parse_str(&target.revision).is_ok(),
            "Reconfigure this provider"
        );
        target.url()?;
        Ok(target)
    }

    fn url(&self) -> Result<Url> {
        ensure!(
            (1..=150).contains(&self.model.len())
                && self.model.bytes().all(|c| c.is_ascii_alphanumeric()
                    || b".-_:".contains(&c)
                    || (c == b'/' && self.provider != Provider::Bedrock))
                && !matches!(self.model.as_str(), "." | ".."),
            "Enter a valid model ID."
        );
        if self.provider != Provider::Ollama {
            ensure!(
                !self.account.trim().is_empty()
                    && self.account.len() <= 80
                    && !self.account.chars().any(char::is_control),
                "Enter a short account label."
            );
        }
        let url = match self.provider {
            Provider::Ollama => {
                ensure!(
                    !self.model.to_ascii_lowercase().contains("cloud"),
                    "Select a locally installed Ollama model."
                );
                "http://127.0.0.1:11434/api/chat".to_string()
            }
            Provider::Grok => "https://api.x.ai/v1/chat/completions".into(),
            Provider::Bedrock => {
                ensure!(
                    (5..=32).contains(&self.location.len())
                        && self
                            .location
                            .bytes()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-'),
                    "Enter a valid AWS region."
                );
                format!(
                    "https://bedrock-runtime.{}.amazonaws.com/model/{}/converse",
                    self.location, self.model
                )
            }
            Provider::Compatible => {
                ensure!(
                    self.location.len() <= 512
                        && self.location.starts_with("https://")
                        && !self
                            .location
                            .chars()
                            .any(|c| c.is_whitespace() || c.is_control() || "@?#\\".contains(c)),
                    "Enter a trusted HTTPS base URL without credentials, query or fragment."
                );
                format!("{}/chat/completions", self.location.trim_end_matches('/'))
            }
            _ => bail!("Unsupported provider"),
        };
        let url = Url::parse(&url).map_err(|_| anyhow!("Invalid endpoint address."))?;
        ensure!(
            url.host_str().is_some() && url.username().is_empty() && url.password().is_none(),
            "Use an endpoint without credentials."
        );
        Ok(url)
    }

    fn binding(&self) -> Result<String> {
        // Includes account, endpoint, model and a unique credential revision.
        Ok(layerwork_storage::digest(&serde_json::to_vec(self)?))
    }

    fn save(mut self, key: Zeroizing<String>) -> Result<Self> {
        self.url()?;
        self.revision = uuid::Uuid::new_v4().to_string();
        if self.provider != Provider::Ollama {
            ensure!(
                !key.is_empty()
                    && ![&self.model, &self.location, &self.account]
                        .iter()
                        .any(|v| v.contains(key.as_str())),
                "Enter a key only in the masked credential field."
            );
            chat::provider_keys::change(self.provider.name(), &self.binding()?, Some(key))?;
        }
        preferences::write_config(&Self::path(self.provider)?, &serde_json::to_vec(&self)?)?;
        Ok(self)
    }

    fn disconnect(&self) -> Result<()> {
        ensure!(
            Self::read(self.provider)? == *self,
            "Provider changed. Reopen the app."
        );
        if self.provider != Provider::Ollama {
            chat::provider_keys::change(self.provider.name(), &self.binding()?, None)?;
        }
        std::fs::remove_file(Self::path(self.provider)?)?;
        Ok(())
    }

    fn payload(&self, instructions: &str, text: &str, images: &[Image]) -> Result<Value> {
        ensure!(
            text.len() + instructions.len() <= 128 * 1024
                && images.len() <= 8
                && images.iter().map(|i| i.bytes.len()).sum::<usize>() <= 16 * 1024 * 1024,
            "Request exceeds assistant input limits."
        );
        let mut blocks = vec![json!({"type":"text","text":text})];
        let mut photos = Vec::new();
        for image in images {
            ensure!(
                matches!(
                    image.mime.as_str(),
                    "image/png" | "image/webp" | "image/jpeg"
                ),
                "Unsupported photo format."
            );
            let encoded = STANDARD.encode(&image.bytes);
            match self.provider {
                Provider::Ollama=>photos.push(encoded),
                Provider::Bedrock=>blocks.push(json!({"image":{"format":image.mime.trim_start_matches("image/"),"source":{"bytes":encoded}}})),
                _=>blocks.push(json!({"type":"image_url","image_url":{"url":format!("data:{};base64,{encoded}",image.mime)}})),
            }
        }
        if self.provider == Provider::Bedrock {
            blocks[0] = json!({"text":text});
            return Ok(
                json!({"system":[{"text":instructions}],"messages":[{"role":"user","content":blocks}]}),
            );
        }
        let mut user = json!({"role":"user","content":text});
        if !photos.is_empty() {
            user["images"] = json!(photos);
        } else if !images.is_empty() {
            user["content"] = json!(blocks);
        }
        Ok(
            json!({"model":self.model,"stream":false,"messages":[{"role":"system","content":instructions},user]}),
        )
    }

    fn answer(&self, value: &Value) -> Result<String> {
        let text = match self.provider {
            Provider::Bedrock => {
                ensure!(value["stopReason"] == "end_turn", INVALID);
                value["output"]["message"]["content"]
                    .as_array()
                    .context(INVALID)?
                    .iter()
                    .filter_map(|block| block["text"].as_str())
                    .collect::<String>()
            }
            Provider::Ollama => {
                ensure!(
                    value["done"] == true
                        && (value["done_reason"].is_null() || value["done_reason"] == "stop")
                        && value["message"]["tool_calls"].is_null(),
                    INVALID
                );
                value["message"]["content"]
                    .as_str()
                    .context(INVALID)?
                    .into()
            }
            _ => {
                let choice = &value["choices"][0];
                ensure!(
                    choice["finish_reason"] == "stop" && choice["message"]["tool_calls"].is_null(),
                    INVALID
                );
                choice["message"]["content"]
                    .as_str()
                    .context(INVALID)?
                    .into()
            }
        };
        ensure!(!text.trim().is_empty() && text.len() <= 128 * 1024, INVALID);
        Ok(text)
    }

    pub(super) fn complete(
        &self,
        instructions: &str,
        text: &str,
        images: &[Image],
        cancel: &AtomicBool,
    ) -> Result<String> {
        ensure!(!cancel.load(Ordering::Acquire), "Canceled");
        ensure!(
            Self::read(self.provider).is_ok_and(|saved| saved == *self),
            "Provider changed. Reconnect before sending."
        );
        let url = self.url()?;
        let payload = self.payload(instructions, text, images)?;
        let key = if self.provider == Provider::Ollama {
            None
        } else {
            Some(chat::provider_keys::read(
                self.provider.name(),
                &self.binding()?,
                cancel,
            )?)
        };
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        runtime.block_on(async {
            let client=Client::builder().redirect(reqwest::redirect::Policy::none()).no_proxy()
                .connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(150))
                .build().map_err(|_|anyhow!(FAILED))?;
            let mut request=client.post(url).json(&payload);
            if let Some(key)=&key {request=request.bearer_auth(key.as_str());}
            let send=async {
                ensure!(!cancel.load(Ordering::Acquire),"Canceled");
                let mut response=request.send().await.map_err(|_|anyhow!(FAILED))?;
                let code=response.status();
                ensure!(code.is_success(),"HTTP {code}. Check the model, endpoint and account.");
                let mut bytes=Vec::new();
                while let Some(chunk)=response.chunk().await.map_err(|_|anyhow!(INVALID))? {
                    ensure!(bytes.len()+chunk.len()<=2*1024*1024,INVALID);
                    bytes.extend_from_slice(&chunk);
                }
                let answer=self.answer(&serde_json::from_slice(&bytes).map_err(|_|anyhow!(INVALID))?)?;
                ensure!(!key.as_ref().is_some_and(|k|answer.contains(k.as_str())),INVALID);
                Ok(answer)
            };
            tokio::select!{
                result=send=>result,
                _=async {while !cancel.load(Ordering::Acquire) {tokio::time::sleep(Duration::from_millis(50)).await;}}=>Err(anyhow!("Canceled")),
            }
        })
    }
}

pub(super) enum Outcome {
    Saved(Target),
    Disconnected,
    Tested,
}

#[derive(Default)]
pub(in crate::desktop::assist) struct Editor {
    pub(super) active: Option<Target>,
    draft: Option<Target>,
    secret: Zeroizing<String>,
    pub(super) worker: Option<mpsc::Receiver<Result<Outcome>>>,
}

impl Editor {
    pub(super) fn load(provider: Provider) -> Self {
        let active = Target::read(provider).ok();
        Self {
            draft: Some(active.clone().unwrap_or_else(|| Target::blank(provider))),
            active,
            ..Default::default()
        }
    }
    fn start(
        &mut self,
        ctx: &egui::Context,
        op: impl FnOnce() -> Result<Outcome> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        self.worker = Some(rx);
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(op());
            ctx.request_repaint();
        });
    }
}

impl Assistant {
    pub(in crate::desktop::assist) fn poll_endpoint(&mut self, modal: bool) {
        if !modal {
            self.endpoint.secret = Default::default();
        }
        let Some(worker) = &self.endpoint.worker else {
            return;
        };
        let result = match worker.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err(anyhow!("Connection worker stopped.")),
            Ok(result) => result,
        };
        self.endpoint.worker = None;
        self.error = result.is_err();
        self.status = match result {
            Ok(Outcome::Tested) => "Connection test succeeded.".into(),
            Ok(Outcome::Saved(target)) => {
                self.choice.model.clone_from(&target.model);
                self.endpoint.draft = Some(target.clone());
                self.endpoint.active = Some(target);
                "Provider configured. Test the connection before sending project data.".into()
            }
            Ok(Outcome::Disconnected) => {
                self.choice.model.clear();
                self.endpoint = Editor::load(self.provider());
                "Disconnected from this provider.".into()
            }
            Err(err) => err.to_string(),
        };
    }

    pub(super) fn endpoint_model(&self) -> String {
        self.endpoint
            .active
            .as_ref()
            .map_or_else(String::new, |t| t.model.clone())
    }
    pub(in crate::desktop::assist) fn endpoint_identity(&self) -> Option<&str> {
        self.endpoint.active.as_ref().map(|t| t.revision.as_str())
    }
    pub(super) fn endpoint_target(&self) -> Result<Target, &'static str> {
        if self.endpoint.worker.is_some() {
            return Err("Wait for the provider update.");
        }
        self.endpoint
            .active
            .clone()
            .ok_or("Configure this provider in Manage account.")
    }
    pub(in crate::desktop) fn billing(&self) -> String {
        match self.provider() {
            Provider::ChatGPT => self
                .current
                .as_ref()
                .map(|a| format!("{} · ChatGPT plan", a.label))
                .unwrap_or_else(|| "ChatGPT plan".into()),
            Provider::Gemini | Provider::Claude => {
                "Send uses the CLI’s active account and billing. Verify both in the CLI.".into()
            }
            Provider::Ollama => "Local Ollama · loopback only".into(),
            _ => self.endpoint.active.as_ref().map_or_else(
                || "Configure API billing before sending.".into(),
                |t| {
                    format!(
                        "{} · {} · API billing · {}",
                        t.provider.name(),
                        t.account,
                        t.url()
                            .ok()
                            .and_then(|u| u.host_str().map(str::to_owned))
                            .unwrap_or_default()
                    )
                },
            ),
        }
    }

    pub(super) fn endpoint_ui(&mut self, ui: &mut egui::Ui) {
        let provider = self.provider();
        let local = provider == Provider::Ollama;
        ui.label(self.billing());
        let editor = &mut self.endpoint;
        let draft = editor.draft.get_or_insert_with(|| Target::blank(provider));
        if local {
            ui.label("Start Ollama on 127.0.0.1:11434. Select an installed local model and disable cloud access in Ollama for offline use.");
        } else {
            ui.label("Account label · for display only, never paste credentials here");
            ui.text_edit_singleline(&mut draft.account);
            if provider == Provider::Compatible {
                ui.label("Trusted HTTPS base URL including /v1. The API key and requests go to this endpoint.");
                ui.text_edit_singleline(&mut draft.location);
            } else if provider == Provider::Bedrock {
                ui.label("AWS region · use an Amazon Bedrock API key with Converse access");
                ui.text_edit_singleline(&mut draft.location);
            }
        }
        ui.label("Model ID");
        ui.text_edit_singleline(&mut draft.model);
        if !local {
            ui.label("API key · stored in the desktop credential manager");
            let mut field = egui::TextEdit::singleline(&mut *editor.secret)
                .password(true)
                .char_limit(8192)
                .hint_text("Enter key to connect or replace")
                .show(ui);
            // A password must never be recoverable via undo after switching accounts.
            field.state.clear_undoer();
            field.state.store(ui.ctx(), field.response.id);
        }
        let candidate = draft.clone();
        let active = editor.active.clone();
        let save = ui
            .button(if local {
                "Use local model"
            } else if active.is_some() {
                "Replace API key and settings"
            } else {
                "Save API connection"
            })
            .clicked();
        let mut test = false;
        let mut disconnect = false;
        if active.is_some() {
            ui.horizontal_wrapped(|ui| {
                test = ui
                    .button(if local {
                        "Test local connection"
                    } else {
                        "Test saved connection · may incur charges"
                    })
                    .on_hover_text(
                        "Send a short test prompt with no project, conversation or attachments.",
                    )
                    .clicked();
                disconnect = ui.button("Disconnect").clicked();
            });
        }
        if save || disconnect {
            self.forget_history();
            self.invalidate();
            self.input.conversation.clear();
            if let Some(input) = &mut self.live_input {
                input.conversation.clear();
            }
            self.endpoint.active = None;
            let key = std::mem::take(&mut self.endpoint.secret);
            self.endpoint.start(ui.ctx(), move || {
                if disconnect {
                    active.context("Choose an account")?.disconnect()?;
                    Ok(Outcome::Disconnected)
                } else {
                    candidate.save(key).map(Outcome::Saved)
                }
            });
        } else if test {
            self.endpoint.start(ui.ctx(), move || {
                active.context("Choose an account")?.complete(
                    "Reply briefly.",
                    "Reply with OK.",
                    &[],
                    &AtomicBool::new(false),
                )?;
                Ok(Outcome::Tested)
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(provider: Provider) -> Target {
        let mut target = Target::blank(provider);
        target.model = "demo".into();
        target.account = "fixture label".into();
        if provider == Provider::Compatible {
            target.location = "https://models.example.invalid/v1".into();
        }
        target
    }

    #[test]
    fn endpoint_and_billing_boundaries() -> Result<()> {
        let mut local = target(Provider::Ollama);
        assert_eq!(local.url()?.as_str(), "http://127.0.0.1:11434/api/chat");
        local.model = "demo:cloud".into();
        assert!(local.url().is_err());
        let mut custom = target(Provider::Compatible);
        assert_eq!(
            custom.url()?.as_str(),
            "https://models.example.invalid/v1/chat/completions"
        );
        let original = custom.binding()?;
        custom.location = "https://other.example.invalid/v1".into();
        assert_ne!(original, custom.binding()?);
        for invalid in [
            "http://example.invalid",
            "https://user@example.invalid",
            "https://example.invalid/?key=value",
            "https://example.invalid/#fragment",
        ] {
            custom.location = invalid.into();
            assert!(custom.url().is_err());
        }
        let mut aws = target(Provider::Bedrock);
        assert_eq!(
            aws.url()?.as_str(),
            "https://bedrock-runtime.us-east-1.amazonaws.com/model/demo/converse"
        );
        aws.location = "other.example.invalid".into();
        assert!(aws.url().is_err());
        assert_eq!(target(Provider::Grok).url()?.host_str(), Some("api.x.ai"));
        Ok(())
    }

    #[test]
    fn fixture_packets_for_each_endpoint_exclude_routing_metadata_and_reject_incomplete_results(
    ) -> Result<()> {
        for provider in [
            Provider::Ollama,
            Provider::Grok,
            Provider::Bedrock,
            Provider::Compatible,
        ] {
            let config = target(provider);
            let body = config.payload(
                "instruction",
                "request",
                &[Image {
                    mime: "image/png".into(),
                    bytes: vec![1, 2, 3],
                }],
            )?;
            let encoded = body.to_string();
            assert!(
                encoded.contains("AQID")
                    && encoded.contains("instruction")
                    && encoded.contains("request")
            );
            assert!(!encoded.contains("fixture label"));
            assert!(config.answer(&json!({"error":"invalid"})).is_err());
            let good = match provider {
                Provider::Ollama => json!({"done":true,"message":{"content":"complete"}}),
                Provider::Bedrock => {
                    json!({"stopReason":"end_turn","output":{"message":{"content":[{"text":"complete"}]}}})
                }
                _ => json!({"choices":[{"finish_reason":"stop","message":{"content":"complete"}}]}),
            };
            assert_eq!(config.answer(&good)?, "complete");
        }
        Ok(())
    }
}
