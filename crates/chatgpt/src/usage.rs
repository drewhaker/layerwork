//! Optional, read-only quota lookup via the locally installed Codex app server.
//! This client never starts a conversation, requests a login or handles a token.
use crate::{interruptible, Account};
use anyhow::{anyhow, bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::{
    process::Stdio,
    sync::atomic::AtomicBool,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    process::Command,
    time::timeout,
};

mod cli;

const WEEK_MINUTES: u64 = 7 * 24 * 60;
const MAX_REPLY: u64 = 1024 * 1024;
const UNAVAILABLE: &str = "This ChatGPT account did not report a weekly limit. Check Manage usage.";
const BAD_REPLY: &str = "Unexpected Codex usage response. Check the CLI version and try again.";

#[derive(Debug, Clone, PartialEq)]
pub struct WeeklyUsage {
    pub used_percent: f64,
    pub resets_at: Option<u64>,
    pub checked_at: u64,
    /// Masked source identifier for the UI. Never persisted.
    pub account_hint: String,
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

impl WeeklyUsage {
    pub fn current(&self, now: u64) -> bool {
        self.checked_at <= now
            && now - self.checked_at < 3600
            && self.resets_at.is_none_or(|end| now < end)
    }
    fn window(percent: f64, minutes: u64, reset: Option<u64>, now: u64) -> Option<Self> {
        if minutes != WEEK_MINUTES
            || !(0.0..=100.).contains(&percent)
            || reset.is_some_and(|end| end <= now)
        {
            return None;
        }
        Some(Self {
            used_percent: percent,
            resets_at: reset,
            checked_at: now,
            account_hint: String::new(),
        })
    }
    pub(crate) fn headers(headers: &reqwest::header::HeaderMap, now: u64) -> Option<Self> {
        ["primary", "secondary"].into_iter().find_map(|name| {
            let field = |key: &str| headers.get(format!("x-codex-{name}-{key}"))?.to_str().ok();
            Self::window(
                field("used-percent")?.parse().ok()?,
                field("window-minutes")?.parse().ok()?,
                match headers.get(format!("x-codex-{name}-reset-at")) {
                    None => None,
                    Some(v) => Some(v.to_str().ok()?.parse().ok()?),
                },
                now,
            )
        })
    }
    pub(crate) fn event(event: &Value, now: u64) -> Option<Self> {
        let limits = &event["rate_limits"];
        if event["type"] != "codex.rate_limits" || !default_limit(event) || !default_limit(limits) {
            return None;
        }
        ["primary", "secondary"].into_iter().find_map(|name| {
            let w = &limits[name];
            Self::window(
                w["used_percent"].as_f64()?,
                w["window_minutes"].as_u64()?,
                match &w["reset_at"] {
                    Value::Null => None,
                    v => Some(v.as_u64()?),
                },
                now,
            )
        })
    }
}
fn default_limit(v: &Value) -> bool {
    ["limitId", "limit_id", "metered_limit_name"]
        .iter()
        .all(|k| v[*k].is_null() || v[*k] == "codex")
}
fn parse_limits(reply: &Value, now: u64) -> Result<WeeklyUsage> {
    // A named, model-specific pool can have its own weekly limit. Never
    // substitute it when the account's default pool is absent.
    let named = &reply["rateLimitsByLimitId"]["codex"];
    let limit = if named.is_object() {
        named
    } else {
        &reply["rateLimits"]
    };
    ensure!(default_limit(limit), UNAVAILABLE);
    ["primary", "secondary"]
        .into_iter()
        .find_map(|name| {
            let w = &limit[name];
            WeeklyUsage::window(
                w["usedPercent"].as_f64()?,
                w["windowDurationMins"].as_u64()?,
                match &w["resetsAt"] {
                    Value::Null => None,
                    v => Some(v.as_u64()?),
                },
                now,
            )
        })
        .context(UNAVAILABLE)
}

fn check_identity(reply: &Value, active: Option<&Account>) -> Result<String> {
    let account = &reply["account"];
    ensure!(
        account["type"] == "chatgpt",
        "Sign in with ChatGPT in the local Codex CLI first, then refresh usage."
    );
    let email = account["email"]
        .as_str()
        .filter(|s| s.len() <= 320 && !s.chars().any(char::is_control));
    if let Some(active) = active {
        let (expected, _) = active
            .label
            .rsplit_once(" · ")
            .context("Unable to match the ChatGPT account")?;
        ensure!(active.signed_in && email.is_some_and(|s|s.eq_ignore_ascii_case(expected)),
            "The Codex account does not match this ChatGPT sign-in. Check Manage usage or switch accounts.");
    }
    Ok(email.and_then(|s| s.split_once('@')).map_or_else(
        || "local account".to_string(),
        |(user, host)| format!("{}…@{}", user.chars().next().unwrap_or('…'), host),
    ))
}

async fn write(writer: &mut (impl AsyncWrite + Unpin), message: Value) -> Result<()> {
    let mut line = serde_json::to_vec(&message)?;
    line.push(b'\n');
    writer
        .write_all(&line)
        .await
        .context("Could not contact the local Codex CLI")?;
    writer.flush().await?;
    Ok(())
}

async fn exchange(
    reader: impl AsyncRead + Unpin,
    mut writer: impl AsyncWrite + Unpin,
    active: Option<&Account>,
) -> Result<WeeklyUsage> {
    let mut lines = BufReader::new(reader.take(MAX_REPLY)).lines();
    let mut id = 0;
    let mut hint = String::new();
    write(&mut writer,json!({"id":0,"method":"initialize","params":{"clientInfo":{"name":"layerwork","title":"Layerwork","version":env!("CARGO_PKG_VERSION")}}})).await?;
    while let Some(line) = lines.next_line().await.context(BAD_REPLY)? {
        let msg: Value = serde_json::from_str(&line).map_err(|_| anyhow!(BAD_REPLY))?;
        if msg["id"] != id || msg.get("method").is_some() {
            continue;
        }
        ensure!(msg["error"].is_null(),"ChatGPT limits are unavailable from the local Codex CLI. Check your sign-in and retry.");
        let result = msg.get("result").context(BAD_REPLY)?;
        match id {
            0 => {
                write(&mut writer, json!({"method":"initialized","params":{}})).await?;
                write(
                    &mut writer,
                    json!({"method":"account/read","id":1,"params":{"refreshToken":false}}),
                )
                .await?;
            }
            1 => {
                hint = check_identity(result, active)?;
                write(
                    &mut writer,
                    json!({"method":"account/rateLimits/read","id":2}),
                )
                .await?;
            }
            _ => {
                let mut usage = parse_limits(result, unix_now())?;
                usage.account_hint = hint;
                return Ok(usage);
            }
        }
        id += 1;
    }
    bail!("Codex closed before reporting the weekly limit. Check your CLI sign-in.")
}

async fn lookup(active: Option<&Account>) -> Result<WeeklyUsage> {
    const INSTALL: &str =
        "Install the optional Codex CLI and sign in with ChatGPT, or open Manage usage";
    let bin = cli::find().context(INSTALL)?;
    let mut command = Command::new(&bin);
    #[cfg(windows)]
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    let mut proc = command
        .args([
            "app-server",
            "--listen",
            "stdio://",
            "-c",
            "analytics.enabled=false",
        ])
        .env_remove("OPENAI_API_KEY")
        .env_remove("CODEX_API_KEY")
        // Run outside the user's open project on the executable's volume.
        .current_dir(bin.ancestors().last().context(INSTALL)?)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .context(INSTALL)?;
    let result = exchange(
        proc.stdout.take().context(BAD_REPLY)?,
        proc.stdin.take().context(BAD_REPLY)?,
        active,
    )
    .await;
    if timeout(Duration::from_millis(450), proc.wait())
        .await
        .is_err()
    {
        let _ = proc.kill().await;
    }
    result
}

/// This runs only after the user explicitly chooses the Codex usage source.
pub fn weekly_usage(active: Option<&Account>, cancel: &AtomicBool) -> Result<WeeklyUsage> {
    crate::run_worker(async {
        timeout(
            Duration::from_secs(20),
            interruptible(cancel, lookup(active)),
        )
        .await
        .context("Timed out checking weekly usage. Try again later.")?
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uses_only_an_explicit_week_and_the_default_pool() -> Result<()> {
        let week = json!({"usedPercent":72.5,"windowDurationMins":10080,"resetsAt":200});
        let short = json!({"usedPercent":95,"windowDurationMins":300,"resetsAt":110});
        for (p, s) in [(&short, &week), (&week, &short)] {
            let v = json!({"rateLimitsByLimitId":{"codex":{"primary":p,"secondary":s},"other":{"primary":week}}});
            let data = parse_limits(&v, 100)?;
            assert_eq!(data.used_percent, 72.5);
            assert_eq!(data.resets_at, Some(200));
            assert!(!data.current(200));
            assert!(parse_limits(&v, 201).is_err());
        }
        for limit in [
            json!({"primary":short}),
            json!({"limitId":"other","secondary":week}),
            json!({"primary":{"usedPercent":110,"windowDurationMins":10080}}),
            json!({"secondary":{"usedPercent":44}}),
        ] {
            assert!(parse_limits(&json!({"rateLimits":limit}), 100).is_err());
        }
        Ok(())
    }

    #[test]
    fn weekly_headers_and_stream_events_do_not_infer_a_week_from_token_counts() {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("x-codex-secondary-used-percent", "33.2".parse().unwrap());
        assert!(WeeklyUsage::headers(&headers, 10).is_none());
        headers.insert("x-codex-secondary-window-minutes", "10080".parse().unwrap());
        assert_eq!(
            WeeklyUsage::headers(&headers, 10).unwrap().used_percent,
            33.2
        );
        let mut event = json!({"type":"codex.rate_limits","rate_limits":{"primary":{"used_percent":14.7,"window_minutes":10080,"reset_at":500}}});
        assert_eq!(WeeklyUsage::event(&event, 10).unwrap().used_percent, 14.7);
        event["limit_id"] = json!("other");
        assert!(WeeklyUsage::event(&event, 10).is_none());
        event["limit_id"] = Value::Null;
        event["rate_limits"]["limit_id"] = json!("other");
        assert!(WeeklyUsage::event(&event, 10).is_none());
        assert!(WeeklyUsage::event(
            &json!({"type":"response.completed","usage":{"total_tokens":5000}}),
            10
        )
        .is_none());
    }

    #[test]
    fn invalid_reset_times_are_not_open_ended_weekly_readings() {
        let mut reply = json!({"rateLimits":{"secondary":{"usedPercent":42,"windowDurationMins":10080,"resetsAt":null}}});
        assert!(parse_limits(&reply, 10).unwrap().current(3609));
        assert!(!parse_limits(&reply, 10).unwrap().current(3610));
        reply["rateLimits"]["secondary"]["resetsAt"] = json!(-1);
        assert!(parse_limits(&reply, 10).is_err());

        let event = json!({"type":"codex.rate_limits","rate_limits":{"primary":{"used_percent":42,"window_minutes":10080,"reset_at":-1}}});
        assert!(WeeklyUsage::event(&event, 10).is_none());

        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("x-codex-primary-used-percent", "42".parse().unwrap());
        headers.insert("x-codex-primary-window-minutes", "10080".parse().unwrap());
        headers.insert("x-codex-primary-reset-at", "-1".parse().unwrap());
        assert!(WeeklyUsage::headers(&headers, 10).is_none());
    }

    #[test]
    fn wrong_account_never_supplies_a_percentage() {
        let cli = json!({"account":{"type":"chatgpt","email":"maker@example.org"}});
        let mut a = Account {
            id: "1".into(),
            label: "different@example.org · abc123".into(),
            selected: true,
            model: None,
            signed_in: true,
            plan_enabled: true,
            welcome: false,
        };
        assert!(check_identity(&cli, Some(&a)).is_err());
        a.label = "maker@example.org · abc123".into();
        assert_eq!(check_identity(&cli, Some(&a)).unwrap(), "m…@example.org");
        assert!(check_identity(&json!({"account":{"type":"apiKey"}}), None).is_err());
    }

    #[tokio::test(flavor = "current_thread")]
    async fn local_usage_reads_only_account_and_rate_limits() -> Result<()> {
        let data = [
            json!({"id":0,"result":{}}),
            json!({"method":"some/notification"}),
            json!({"id":1,"result":{"account":{"type":"chatgpt","email":"maker@example.org"}}}),
            json!({"id":2,"result":{"rateLimits":{"secondary":{"usedPercent":34,"windowDurationMins":10080}}}}),
        ].map(|v| v.to_string()).join("\n");
        let mut writer = Vec::new();
        let reading = exchange(data.as_bytes(), &mut writer, None).await?;
        assert_eq!(reading.used_percent, 34.);
        assert_eq!(reading.account_hint, "m…@example.org");
        let raw = String::from_utf8(writer)?;
        let calls = raw
            .lines()
            .map(serde_json::from_str::<Value>)
            .collect::<Result<Vec<_>, _>>()?;
        assert_eq!(
            calls.iter().map(|c| &c["method"]).collect::<Vec<_>>(),
            [
                "initialize",
                "initialized",
                "account/read",
                "account/rateLimits/read"
            ]
        );
        assert_eq!(calls[2]["params"], json!({"refreshToken":false}));
        assert!(!raw.contains("maker@example.org"));
        let mut writer = Vec::new();
        let other = Account {
            id: "2".into(),
            label: "other@example.org · 42".into(),
            selected: true,
            model: None,
            signed_in: true,
            plan_enabled: true,
            welcome: false,
        };
        assert!(exchange(data.as_bytes(), &mut writer, Some(&other))
            .await
            .is_err());
        assert!(!String::from_utf8(writer)?.contains("account/rateLimits/read"));
        Ok(())
    }

    #[test]
    #[ignore = "reads the signed-in Codex account's usage with explicit user approval"]
    fn live_weekly_usage() -> Result<()> {
        let report = weekly_usage(None, &AtomicBool::new(false))?;
        ensure!(report.current(unix_now()), "Stale report");
        println!("Received a current seven-day window. Percentage and account withheld.");
        Ok(())
    }
}
