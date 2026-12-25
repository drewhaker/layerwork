use crate::{
    http::{self, Failure, Provider, RESOURCE},
    interruptible,
};
use crate::{unix_now, WeeklyUsage};
use anyhow::{bail, ensure, Context, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::{Method, Response};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{sync::atomic::AtomicBool, time::Duration};

const MAX_OUTPUT: usize = 128 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, Deserialize)]
pub struct Model {
    pub slug: String,
    pub display_name: String,
}

/// Only pass stills explicitly approved for the current request.
#[derive(Clone)]
pub struct Image {
    pub mime: String,
    pub bytes: Vec<u8>,
}

impl Image {
    fn check(&self) -> Result<()> {
        let valid = match self.mime.as_str() {
            "image/png" => self.bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
            "image/jpeg" => self.bytes.starts_with(b"\xff\xd8\xff"),
            "image/webp" => {
                self.bytes.starts_with(b"RIFF") && self.bytes.get(8..12) == Some(b"WEBP")
            }
            _ => false,
        };
        ensure!(valid, "Choose a JPEG, PNG or WebP still");
        Ok(())
    }
}

#[derive(Deserialize)]
struct Catalog {
    models: Vec<Choice>,
}
#[derive(Deserialize)]
struct Choice {
    slug: String,
    display_name: Option<String>,
    visibility: Option<String>,
    input_modalities: Option<Vec<String>>,
}

async fn catalog(service: &Provider, access: &str, cancel: &AtomicBool) -> Result<Vec<Choice>> {
    let request = service
        .request(Method::GET, &format!("{RESOURCE}/models"))
        .bearer_auth(access);
    let catalog: Catalog = interruptible(cancel, http::json(request)).await?;
    let choices = catalog
        .models
        .into_iter()
        .filter(|m| {
            m.visibility.as_deref() == Some("list")
                && !m.slug.is_empty()
                && m.slug.len() <= 256
                && !m.slug.chars().any(char::is_control)
        })
        .collect::<Vec<_>>();
    ensure!(
        !choices.is_empty(),
        "No plan models are available for this ChatGPT account."
    );
    Ok(choices)
}

pub async fn models(service: &Provider, access: &str, cancel: &AtomicBool) -> Result<Vec<Model>> {
    let choices = catalog(service, access, cancel).await?;
    Ok(choices
        .into_iter()
        .map(|m| Model {
            display_name: m
                .display_name
                .filter(|v| {
                    !v.trim().is_empty() && v.len() <= 256 && !v.chars().any(char::is_control)
                })
                .unwrap_or_else(|| m.slug.clone()),
            slug: m.slug,
        })
        .collect())
}

fn request_body(slug: &str, instructions: &str, prompt: &str, images: &[Image]) -> Result<Value> {
    ensure!(
        !prompt.trim().is_empty() && instructions.len() + prompt.len() <= 128 * 1024,
        "Enter a request with at most 128 KiB of text and context"
    );
    ensure!(
        images.len() <= 8
            && images.iter().map(|i| i.bytes.len()).sum::<usize>() <= 16 * 1024 * 1024,
        "Select up to eight approved stills totaling 16 MiB or less"
    );
    let mut content = vec![json!({"type":"input_text","text":prompt})];
    for image in images {
        image.check()?;
        let url = format!(
            "data:{};base64,{}",
            image.mime,
            STANDARD.encode(&image.bytes)
        );
        content.push(json!({"type":"input_image","image_url":url}));
    }
    Ok(json!({
        "model":slug,
        "instructions":instructions,
        "input":[{"role":"user","content":content}],
        "store":false,
        "stream":true
    }))
}

pub async fn complete(
    service: &Provider,
    access: &str,
    slug: &str,
    instructions: &str,
    prompt: &str,
    images: &[Image],
    cancel: &AtomicBool,
) -> Result<(String, Option<WeeklyUsage>)> {
    let choices = catalog(service, access, cancel).await?;
    let choice = choices
        .iter()
        .find(|m| m.slug == slug)
        .context("Select an available model for this ChatGPT account")?;
    if let Some(modes) = &choice.input_modalities {
        ensure!(
            images.is_empty() || modes.iter().any(|mode| mode == "image"),
            "Choose a model with image input or remove the attachments"
        );
    }
    let body = request_body(slug, instructions, prompt, images)?;
    let request = service
        .request(Method::POST, &format!("{RESOURCE}/responses"))
        .timeout(Duration::from_secs(120))
        .bearer_auth(access)
        .header("Accept", "text/event-stream")
        .json(&body);
    interruptible(cancel, async {
        read_stream(http::send(request).await?).await
    })
    .await
}

async fn read_stream(mut stream: Response) -> Result<(String, Option<WeeklyUsage>)> {
    let mut parser = Events {
        usage: WeeklyUsage::headers(stream.headers(), unix_now()),
        ..Default::default()
    };
    while let Some(chunk) = stream
        .chunk()
        .await
        .map_err(|_| anyhow::anyhow!("ChatGPT stream interrupted. Retry the request."))?
    {
        if let Some(text) = parser.feed(&chunk)? {
            return Ok((text, parser.usage));
        }
    }
    bail!("ChatGPT stream ended before completion. Retry the request.")
}

/// Keep partial output private until a successful terminal event. Split raw
/// bytes into lines before decoding UTF-8 so transport chunks can cut a glyph.
#[derive(Default)]
struct Events {
    usage: Option<WeeklyUsage>,
    received: usize,
    line: Vec<u8>,
    data: String,
    output: String,
}
impl Events {
    fn feed(&mut self, bytes: &[u8]) -> Result<Option<String>> {
        self.received += bytes.len();
        ensure!(
            self.received <= 4 * 1024 * 1024,
            "ChatGPT stream exceeds 4 MiB"
        );
        for piece in bytes.split_inclusive(|&b| b == b'\n') {
            self.line.extend_from_slice(piece);
            ensure!(self.line.len() <= 1024 * 1024, "ChatGPT event too large");
            if !piece.ends_with(b"\n") {
                continue;
            }
            let line = std::str::from_utf8(&self.line)?.trim_end_matches(['\r', '\n']);
            if let Some(data) = line.strip_prefix("data:") {
                if !self.data.is_empty() {
                    self.data.push('\n');
                }
                self.data.push_str(data.trim_start_matches(' '));
                ensure!(self.data.len() <= 1024 * 1024, "ChatGPT event too large");
            } else if line.is_empty() && !self.data.is_empty() {
                let event: Value = serde_json::from_str(&self.data)
                    .map_err(|_| anyhow::anyhow!("Malformed ChatGPT event"))?;
                self.data.clear();
                if let Some(text) = self.event(event)? {
                    return Ok(Some(text));
                }
            }
            self.line.clear();
        }
        Ok(None)
    }

    fn event(&mut self, event: Value) -> Result<Option<String>> {
        let response = &event["response"];
        match event["type"]
            .as_str()
            .context("Missing ChatGPT event type")?
        {
            "codex.rate_limits" => {
                if let Some(usage) = WeeklyUsage::event(&event, unix_now()) {
                    self.usage = Some(usage);
                }
            }
            "response.output_text.delta" => {
                self.output
                    .push_str(event["delta"].as_str().context("Missing response text")?);
                ensure!(
                    self.output.len() <= MAX_OUTPUT,
                    "ChatGPT output exceeds 128 KiB"
                );
            }
            "response.completed" => {
                ensure!(
                    response["status"].as_str().is_none_or(|s| s == "completed")
                        && response["error"].is_null(),
                    "ChatGPT returned an incomplete response"
                );
                if let Some(items) = response["output"].as_array() {
                    let mut text = String::new();
                    for item in items {
                        match item["type"].as_str() {
                            Some("reasoning") => continue,
                            Some("message") => {}
                            _ => bail!("Unexpected action in ChatGPT response"),
                        }
                        for part in item["content"]
                            .as_array()
                            .context("Missing ChatGPT message content")?
                        {
                            ensure!(
                                part["type"] == "output_text",
                                "ChatGPT declined this request or returned unsupported content"
                            );
                            text.push_str(part["text"].as_str().context("Missing ChatGPT text")?);
                        }
                    }
                    self.output = text;
                }
                ensure!(
                    !self.output.trim().is_empty() && self.output.len() <= MAX_OUTPUT,
                    "Empty or oversized ChatGPT response"
                );
                return Ok(Some(std::mem::take(&mut self.output)));
            }
            "response.failed" => return Err(Failure::parse(0, response, None).into()),
            "error" => return Err(Failure::parse(0, &event, None).into()),
            "response.incomplete" | "response.cancelled" => {
                bail!("ChatGPT stopped before completing the response")
            }
            "response.refusal.delta" | "response.refusal.done" => {
                bail!("ChatGPT declined this request")
            }
            _ => {}
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_and_terminal_events_can_span_transport_chunks() -> Result<()> {
        let bytes = concat!(
            "event: response.output_text.delta\r\n",
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Ø9\"}\r\n\r\n",
            "data: {\"type\":\"response.completed\"}\n\n"
        );
        let mut events = Events::default();
        let mut result = None;
        for byte in bytes.as_bytes() {
            assert!(result.is_none());
            result = events.feed(&[*byte])?;
        }
        assert_eq!(result.as_deref(), Some("Ø9"));
        Ok(())
    }

    #[test]
    fn never_yields_partial_output_on_quota_loss_or_aborted_stream() -> Result<()> {
        for kind in [
            "response.failed",
            "response.incomplete",
            "response.cancelled",
            "error",
        ] {
            let mut events = Events::default();
            assert!(events
                .feed(
                    b"data: {\"type\":\"response.output_text.delta\",\"delta\":\"unapproved\"}\n\n"
                )?
                .is_none());
            let event = json!({"type":kind,"response":{"error":{"code":"subscription_sharing_usage_limit_exceeded","message":"fixture private body"}}});
            let error = events
                .feed(format!("data: {event}\n\n").as_bytes())
                .unwrap_err()
                .to_string();
            assert!(!error.contains("fixture private body"));
            if kind == "response.failed" {
                assert!(error.contains("Manage usage"));
            }
        }
        let mut events = Events::default();
        assert!(events.feed(&vec![b'x'; 1024 * 1024 + 1]).is_err());
        Ok(())
    }

    #[test]
    fn requests_include_only_explicit_context_and_approved_stills() -> Result<()> {
        let image = Image {
            mime: "image/png".into(),
            bytes: b"\x89PNG\r\n\x1a\nexample".to_vec(),
        };
        let payload = request_body("model", "Rules", "My prompt", &[image])?;
        assert_eq!(payload["store"], false);
        assert_eq!(payload["stream"], true);
        assert_eq!(payload["input"][0]["content"][1]["type"], "input_image");
        assert!(payload["input"][0]["content"][1]["image_url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,"));
        assert_eq!(payload.as_object().unwrap().len(), 5);
        let movie = Image {
            mime: "video/mp4".into(),
            bytes: b"mp4".to_vec(),
        };
        assert!(request_body("model", "Rules", "Prompt", &[movie]).is_err());
        assert!(request_body("model", "Rules", &"x".repeat(130 * 1024), &[]).is_err());
        Ok(())
    }
}
