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

/// Only pass stills attached to the current request.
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
        "Attach up to eight stills totaling 16 MiB or less"
    );
    let mut content = Vec::with_capacity(images.len() + 1);
    for image in images {
        image.check()?;
        let url = format!(
            "data:{};base64,{}",
            image.mime,
            STANDARD.encode(&image.bytes)
        );
        content.push(json!({"type":"input_image","image_url":url}));
    }
    content.push(json!({"type":"input_text","text":prompt}));
    let mut body = json!({
        "model":slug,
        "instructions":instructions,
        "input":[{"role":"user","content":content}],
        "store":false,
        "stream":true
    });
    if !images.is_empty() {
        // Both Layerwork photo workflows explicitly request a JSON object.
        // JSON mode constrains syntax only. The app still validates the plan.
        body["text"] = json!({"format":{"type":"json_object"}});
    }
    Ok(body)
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
    items: Option<Messages>,
}

/// Progress and the final answer are separate assistant messages. Combining
/// their text breaks JSON and could turn an intermediate draft into a plan.
#[derive(Default)]
struct Messages {
    answer: Option<String>,
}

impl Messages {
    fn push(&mut self, item: &Value) -> Result<()> {
        match item["type"].as_str() {
            Some("reasoning") => return Ok(()),
            Some("message") => {}
            _ => bail!("Unexpected action in ChatGPT response"),
        }
        ensure!(
            (item["role"].is_null() || item["role"] == "assistant")
                && (item["status"].is_null() || item["status"] == "completed"),
            "ChatGPT returned an incomplete response"
        );
        let commentary = item["phase"] == "commentary";
        ensure!(
            self.answer.is_none()
                && (commentary || item["phase"].is_null() || item["phase"] == "final_answer"),
            "ChatGPT returned an ambiguous answer. Ask for one result and retry."
        );
        let mut text = String::new();
        for part in item["content"]
            .as_array()
            .context("Missing ChatGPT message content")?
        {
            ensure!(
                part["type"] == "output_text",
                "ChatGPT declined this request or returned unsupported content"
            );
            text.push_str(part["text"].as_str().context("Missing ChatGPT text")?);
            ensure!(text.len() <= MAX_OUTPUT, "ChatGPT output exceeds 128 KiB");
        }
        if !commentary {
            self.answer = Some(text);
        }
        Ok(())
    }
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
            "response.output_item.added" => {
                self.items.get_or_insert_default();
            }
            "response.output_item.done" => {
                self.items.get_or_insert_default().push(&event["item"])?;
            }
            "response.completed" => {
                ensure!(
                    (response["status"].is_null() || response["status"] == "completed")
                        && response["error"].is_null()
                        && response["incomplete_details"].is_null(),
                    "ChatGPT returned an incomplete response"
                );
                // Prefer the completed snapshot. Only legacy streams without
                // item metadata may use undifferentiated text deltas.
                if let Some(output) = response.get("output") {
                    let mut messages = Messages::default();
                    for item in output
                        .as_array()
                        .context("Missing ChatGPT message content")?
                    {
                        messages.push(item)?;
                    }
                    self.items = Some(messages);
                }
                if let Some(messages) = self.items.take() {
                    self.output = messages
                        .answer
                        .context("ChatGPT returned no final answer. Retry the request.")?;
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

    fn message(phase: Option<&str>, text: &str) -> Value {
        json!({"type":"message","role":"assistant","phase":phase,"status":"completed",
               "content":[{"type":"output_text","text":text}]})
    }

    fn completed(items: Value) -> Result<String> {
        let event =
            json!({"type":"response.completed","response":{"status":"completed","output":items}});
        let mut events = Events::default();
        events.feed(
            b"data: {\"type\":\"response.output_text.delta\",\"delta\":\"Checking photos\"}\n\n",
        )?;
        events
            .feed(format!("data: {event}\n\n").as_bytes())?
            .context("Missing answer")
    }

    #[test]
    fn progress_on_photos_never_becomes_part_of_the_answer() -> Result<()> {
        let progress = message(Some("commentary"), "Checking photos");
        let answer = r#"{"operations":[]}"#;
        let mut final_message = message(Some("final_answer"), r#"{"operations":"#);
        final_message["content"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type":"output_text","text":"[]}" }));
        assert_eq!(
            completed(json!([progress,{"type":"reasoning"},final_message]))?,
            answer
        );
        assert_eq!(completed(json!([message(None, answer)]))?, answer);
        Ok(())
    }

    #[test]
    fn reject_ambiguous_incomplete_or_unsupported_output_even_with_a_final_answer() {
        let progress = message(Some("commentary"), "private");
        let answer = message(Some("final_answer"), "{}");
        let mut incomplete = answer.clone();
        incomplete["status"] = json!("incomplete");
        let mut refusal = progress.clone();
        refusal["content"][0] = json!({"type":"refusal","refusal":"private"});
        for items in [
            json!([progress]),
            json!([incomplete]),
            json!([answer, answer]),
            json!([message(None, "private"), answer]),
            json!([message(Some("unrecognized"), "private"), answer]),
            json!([refusal, answer]),
            json!([{"type":"function_call","arguments":"private"},answer]),
        ] {
            assert!(!completed(items)
                .unwrap_err()
                .to_string()
                .contains("private"));
        }
    }

    #[test]
    fn item_events_keep_progress_out_when_completion_omits_the_snapshot() -> Result<()> {
        let mut events = Events::default();
        for (phase, text) in [("commentary", "Checking photos"), ("final_answer", "{}")] {
            events.event(json!({"type":"response.output_text.delta","delta":text}))?;
            assert!(events
                .event(
                    json!({"type":"response.output_item.done","item":message(Some(phase),text)})
                )?
                .is_none());
        }
        assert_eq!(
            events
                .event(json!({"type":"response.completed"}))?
                .as_deref(),
            Some("{}")
        );
        let mut events = Events::default();
        events.event(
            json!({"type":"response.output_item.added","item":message(Some("commentary"),"")}),
        )?;
        events.event(json!({"type":"response.output_text.delta","delta":"{}"}))?;
        assert!(events.event(json!({"type":"response.completed"})).is_err());
        Ok(())
    }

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
    fn requests_include_only_provided_context_and_attached_stills() -> Result<()> {
        let image = Image {
            mime: "image/png".into(),
            bytes: b"\x89PNG\r\n\x1a\nexample".to_vec(),
        };
        let other = Image {
            mime: "image/jpeg".into(),
            bytes: vec![255, 216, 255, 1],
        };
        let payload = request_body(
            "model",
            "Return one JSON object",
            "Return one JSON object",
            &[image, other],
        )?;
        assert_eq!(payload["store"], false);
        assert_eq!(payload["stream"], true);
        assert_eq!(payload["text"]["format"]["type"], "json_object");
        let content = payload["input"][0]["content"].as_array().unwrap();
        assert_eq!(content.len(), 3);
        assert_eq!(content[0]["type"], "input_image");
        assert!(content[0]["image_url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,"));
        assert_eq!(content[1]["type"], "input_image");
        assert_eq!(content[1]["image_url"], "data:image/jpeg;base64,/9j/AQ==");
        assert_eq!(
            content[2],
            json!({"type":"input_text","text":"Return one JSON object"})
        );
        let plain = request_body("model", "Rules", "Prompt", &[])?;
        assert!(plain.get("text").is_none());
        assert_eq!(plain.as_object().unwrap().len(), 5);
        let movie = Image {
            mime: "video/mp4".into(),
            bytes: b"mp4".to_vec(),
        };
        assert!(request_body("model", "Rules", "Prompt", &[movie]).is_err());
        assert!(request_body("model", "Rules", &"x".repeat(130 * 1024), &[]).is_err());
        Ok(())
    }
}
