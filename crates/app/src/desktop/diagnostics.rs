//! Optional local action history. Logging failures must never fail an edit.
//! Free text enters only through the two explicit chat methods. Do not record
//! UI status strings, backend responses, file paths or entire error chains.
mod reasons;
mod store;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use store::Store;
use uuid::Uuid;

struct Session {
    store: Store,
    id: Uuid,
    enabled: AtomicBool,
    missed: AtomicBool,
}

#[derive(Clone, Default)]
pub(super) struct Log(Option<Arc<Session>>);

impl Log {
    pub(super) fn new(folder: PathBuf) -> Self {
        let log = Self(Some(Arc::new(Session {
            store: Store::new(folder),
            id: Uuid::new_v4(),
            enabled: AtomicBool::new(false),
            missed: AtomicBool::new(false),
        })));
        log.refresh();
        log
    }

    fn session(&self) -> Result<&Session> {
        self.0
            .as_deref()
            .context("The local data folder is unavailable")
    }

    pub(super) fn folder(&self) -> Option<&Path> {
        self.0.as_ref().map(|s| s.store.folder())
    }

    pub(super) fn is_enabled(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|s| s.enabled.load(Ordering::Relaxed))
    }

    pub(super) fn missed_events(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|s| s.missed.load(Ordering::Relaxed))
    }

    // The UI caches the indicator. Consult the on-disk setting at each action
    // boundary and recheck the ticket under the store lock for every append.
    pub(super) fn refresh(&self) -> Option<Uuid> {
        let session = self.0.as_ref()?;
        let ticket = session.store.enabled().unwrap_or_else(|_| {
            session.missed.store(true, Ordering::Relaxed);
            None
        });
        session.enabled.store(ticket.is_some(), Ordering::Relaxed);
        ticket
    }

    pub(super) fn set_enabled(&self, enabled: bool) -> Result<()> {
        let session = self.session()?;
        session.store.set_enabled(enabled)?;
        session.enabled.store(enabled, Ordering::Relaxed);
        session.missed.store(false, Ordering::Relaxed);
        Ok(())
    }

    pub(super) fn read(&self) -> Result<String> {
        self.session()?.store.read()
    }

    pub(super) fn has_logs(&self) -> bool {
        self.0.as_ref().is_some_and(|s| s.store.has_logs())
    }

    pub(super) fn clear(&self) -> Result<()> {
        let session = self.session()?;
        session.store.clear()?;
        session.missed.store(false, Ordering::Relaxed);
        self.refresh();
        Ok(())
    }

    pub(super) fn start(&self, action: &'static str) -> Trace {
        self.user_action(action, None)
    }

    // An explicit click is a new action if logging started or restarted
    // while a preview was open. Never revive earlier text or worker replies.
    // Automatic continuations must use Trace::step and the original ticket.
    pub(super) fn user_action(&self, action: &'static str, parent: Option<&Trace>) -> Trace {
        let (Some(session), Some(ticket)) = (&self.0, self.refresh()) else {
            return Trace::default();
        };
        let id = parent
            .and_then(|trace| trace.0.as_ref())
            .filter(|span| span.ticket == ticket && Arc::ptr_eq(session, &span.session))
            .map_or_else(Uuid::new_v4, |span| span.id);
        Trace::begin(session, ticket, id, action)
    }

    pub(super) fn begin(&self, action: impl Into<Action>) -> Trace {
        match action.into() {
            Action::Name(name) => self.start(name),
            Action::Started(trace) => trace,
        }
    }
}

pub(super) enum Action {
    Name(&'static str),
    Started(Trace),
}

impl From<&'static str> for Action {
    fn from(value: &'static str) -> Self {
        Self::Name(value)
    }
}

impl From<Trace> for Action {
    fn from(value: Trace) -> Self {
        Self::Started(value)
    }
}

struct Span {
    session: Arc<Session>,
    ticket: Uuid,
    id: Uuid,
    action: &'static str,
    start: Instant,
}

/// A step can cross threads and frames. Related steps share an action ID.
/// A trace that began with logging off stays inert even if enabled later.
#[derive(Clone, Default)]
pub(super) struct Trace(Option<Arc<Span>>);

#[derive(Serialize, Deserialize)]
pub(super) struct Record {
    pub time: String,
    pub version: String,
    pub os: String,
    pub session: String,
    pub id: String,
    pub action: String,
    pub status: String,
    pub elapsed_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chat: Option<Message>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Message {
    pub role: String,
    pub text: String,
}

impl Trace {
    fn begin(session: &Arc<Session>, ticket: Uuid, id: Uuid, action: &'static str) -> Self {
        let trace = Self(Some(Arc::new(Span {
            session: session.clone(),
            ticket,
            id,
            action,
            start: Instant::now(),
        })));
        trace.record("started", None, None, None);
        trace
    }

    pub(super) fn step(&self, action: &'static str) -> Self {
        self.0.as_ref().map_or_else(Self::default, |span| {
            Self::begin(&span.session, span.ticket, span.id, action)
        })
    }

    pub(super) fn progress(&self, detail: &'static str) {
        self.record("progress", Some(detail), None, None);
    }

    pub(super) fn succeed(&self, detail: &'static str) {
        self.record("succeeded", Some(detail), None, None);
    }

    pub(super) fn blocked(&self, reason: &'static str) {
        self.record("blocked", None, Some(reason), None);
    }

    pub(super) fn cancel(&self, reason: &'static str) {
        self.record("canceled", None, Some(reason), None);
    }

    pub(super) fn failed(&self, error: &anyhow::Error) {
        if self.0.is_some() {
            let reason = reasons::explain(error);
            if reason == reasons::CANCELED {
                self.cancel(reason);
            } else {
                self.record("failed", None, Some(reason), None);
            }
        }
    }

    pub(super) fn user_message(&self, text: &str) {
        self.record("message", None, None, Some(("user", text)));
    }

    pub(super) fn assistant_message(&self, text: &str) {
        self.record("message", None, None, Some(("assistant", text)));
    }

    fn record(
        &self,
        status: &'static str,
        detail: Option<&'static str>,
        reason: Option<&'static str>,
        chat: Option<(&'static str, &str)>,
    ) {
        let Some(span) = &self.0 else { return };
        let session = &span.session;
        if !session.enabled.load(Ordering::Relaxed) {
            return;
        }
        let time = SystemTime::now();
        // httpdate accepts dates between the Unix epoch and the year 9999.
        let time = match time.duration_since(UNIX_EPOCH) {
            Ok(d) if d.as_secs() < 253_402_300_800 => httpdate::fmt_http_date(time),
            _ => "Clock unavailable".to_owned(),
        };
        let event = Record {
            time,
            version: env!("CARGO_PKG_VERSION").to_owned(),
            os: std::env::consts::OS.to_owned(),
            session: session.id.to_string(),
            id: span.id.to_string(),
            action: span.action.to_owned(),
            status: status.to_owned(),
            elapsed_ms: span.start.elapsed().as_millis() as u64,
            detail: detail.map(str::to_owned),
            reason: reason.map(str::to_owned),
            chat: chat.map(|(role, text)| Message {
                role: role.to_owned(),
                text: chat_text(text),
            }),
        };
        let write = || {
            session
                .store
                .append(span.ticket, &serde_json::to_string(&event)?)
        };
        if write().is_err() {
            session.missed.store(true, Ordering::Relaxed);
        }
    }
}

// Keep ordinary conversation intact. Mask common pasted credential lines as
// a precaution. Arbitrary prose can still be sensitive, so the UI always
// warns that the log contains chat text and offers a copy without messages.
fn chat_text(text: &str) -> String {
    let mut output = String::new();
    let mut key_end: Option<String> = None;
    for line in text.split_inclusive('\n') {
        let lower = line.to_ascii_lowercase();
        // Replace a whole private key with one marker. If the paste ends
        // without the matching footer, keep hiding through this message.
        let inside_key = key_end.is_some();
        let mut starts_key = false;
        for boundary in lower.split("-----").skip(1) {
            if key_end.as_deref() == Some(boundary) {
                key_end = None;
            } else if key_end.is_none()
                && boundary.starts_with("begin ")
                && boundary.contains("private key")
            {
                starts_key = true;
                key_end = Some(boundary.trim().replacen("begin ", "end ", 1));
            }
        }
        if inside_key {
            continue;
        }
        if [
            "authorization:",
            "bearer ",
            "access_token",
            "refresh_token",
            "id_token",
            "api_key",
            "api-key:",
            "password=",
            "password:",
            "sk-proj-",
            "github_pat_",
        ]
        .iter()
        .any(|key| lower.contains(key))
            || starts_key
            || line
                .split(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_'))
                .any(|word| {
                    word.len() >= 20 && (word.starts_with("sk-") || word.starts_with("ghp_"))
                })
        {
            output.push_str("[Possible credential hidden]");
            if line.ends_with('\n') {
                output.push('\n');
            }
        } else {
            output.push_str(line);
        }
    }
    // Leave space for JSON escaping in the bounded record.
    const LIMIT: usize = 80 * 1024;
    if output.len() > LIMIT {
        output.truncate(output.floor_char_boundary(LIMIT));
        output.push_str("… [message shortened]");
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io;

    fn events(log: &Log) -> Result<Vec<Record>> {
        Ok(log
            .read()?
            .lines()
            .map(serde_json::from_str)
            .collect::<serde_json::Result<_>>()?)
    }

    #[test]
    fn explicit_review_clicks_obey_the_current_setting_without_reviving_prior_chats() -> Result<()>
    {
        let home = tempfile::tempdir()?;
        let log = Log::new(home.path().join("logs"));
        let before = log.start("Preview");
        log.set_enabled(true)?;
        log.user_action("Apply preview", Some(&before))
            .succeed("Applied");
        assert_eq!(events(&log)?.len(), 2);
        let original = log.start("Propose edit");
        original.user_message("Earlier request");
        log.user_action("Approve", Some(&original))
            .succeed("Accepted");
        let previous = events(&log)?;
        assert_eq!(previous[2].id, previous[5].id);
        log.clear()?;
        original
            .step("Automatic reply")
            .assistant_message("Late reply");
        log.user_action("Discard preview", Some(&original))
            .succeed("No changes applied");
        let rows = events(&log)?;
        assert_eq!(rows.len(), 2);
        assert_ne!(rows[0].id, previous[2].id);
        assert!(rows
            .iter()
            .all(|r| r.action == "Discard preview" && r.chat.is_none()));
        log.set_enabled(false)?;
        log.user_action("Apply preview", Some(&original))
            .succeed("Applied");
        assert_eq!(events(&log)?.len(), 2);
        Ok(())
    }

    #[test]
    fn pattern_failure_records_only_the_allowlisted_position_and_headline() -> Result<()> {
        let home = tempfile::tempdir()?;
        let log = Log::new(home.path().join("debug-logs"));
        log.set_enabled(true)?;
        let error = anyhow::anyhow!(
            "Pattern position 12 · Solid operation exceeds the detail budget. Simplify one of the inputs. Private mesh"
        ).context("/private/model.stl");
        log.start("Interpret assistant response").failed(&error);
        let rows = events(&log)?;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].status, "failed");
        assert_eq!(
            rows[1].reason.as_deref(),
            Some("Pattern position 12 · Solid operation exceeds the detail budget.")
        );
        assert!(rows[1].chat.is_none() && rows[1].detail.is_none());
        let text = log.read()?;
        for omitted in ["Simplify", "Private mesh", "/private/model.stl"] {
            assert!(!text.contains(omitted));
        }
        Ok(())
    }

    #[test]
    fn actions_have_outcomes_and_only_chat_contributes_dynamic_text() -> Result<()> {
        let home = tempfile::tempdir()?;
        let log = Log::new(home.path().join("debug-logs"));
        let old = log.start("Earlier send");
        old.user_message("unsent draft");
        assert!(!log.is_enabled());
        assert!(!log.folder().unwrap().exists());
        log.set_enabled(true)?;
        old.assistant_message("previous reply");
        let trace = log.start("Model request");
        trace.user_message("Resize it\nby 2 mm 🧰");
        trace.progress("Checking the reply");
        trace.assistant_message("Proposed an edit.\n{\"action\":\"Fake\"}");
        trace.succeed("Preview ready");
        let apply = log.begin(trace.step("Apply preview"));
        apply.failed(
            &anyhow::Error::new(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "PRIVATE OUTPUT",
            ))
            .context("/sensitive/path"),
        );
        log.begin("Export").blocked("Open a project first");
        let rows = events(&log)?;
        assert_eq!(rows.len(), 9);
        assert!(rows[..7].iter().all(|r| r.id == rows[0].id));
        assert_ne!(rows[0].id, rows[7].id);
        assert_eq!(rows[1].chat.as_ref().unwrap().text, "Resize it\nby 2 mm 🧰");
        assert_eq!(rows[3].chat.as_ref().unwrap().role, "assistant");
        assert_eq!(rows[6].status, "failed");
        assert!(rows[6].reason.is_some());
        assert_eq!(rows[8].status, "blocked");
        let data = log.read()?;
        for secret in [
            "earlier",
            "previous reply",
            "unsent draft",
            "PRIVATE OUTPUT",
            "/sensitive",
        ] {
            assert!(!data.contains(secret));
        }
        Ok(())
    }

    #[test]
    fn clear_and_stop_retire_every_in_flight_message() -> Result<()> {
        let home = tempfile::tempdir()?;
        let first = Log::new(home.path().join("debug-logs"));
        first.set_enabled(true)?;
        let second = Log::new(first.folder().unwrap().to_owned());
        assert!(second.is_enabled());
        let old = first.start("Send chat");
        old.user_message("First message");
        second.clear()?;
        old.step("Receive").assistant_message("Late reply");
        assert!(first.read()?.is_empty());
        let next = first.start("Next request");
        next.user_message("Keep this");
        second.set_enabled(false)?;
        next.assistant_message("Another late reply");
        second.set_enabled(true)?;
        next.assistant_message("After new opt-in");
        assert_eq!(events(&first)?.len(), 2);
        assert!(second.read()?.contains("Keep this"));
        second.set_enabled(false)?;
        second.clear()?;
        assert!(!second.is_enabled());
        assert!(second.read()?.is_empty());
        Ok(())
    }

    #[test]
    fn damaged_destination_is_reported_without_panicking_or_truncating_it() -> Result<()> {
        let home = tempfile::tempdir()?;
        let path = home.path().join("blocked");
        std::fs::write(&path, b"preserve")?;
        let log = Log::new(path.clone());
        assert!(log.set_enabled(true).is_err());
        log.start("Save checkpoint").succeed("Saved");
        assert!(log.missed_events());
        assert_eq!(std::fs::read(&path)?, b"preserve");
        Ok(())
    }

    #[test]
    fn common_credentials_are_masked_and_long_unicode_is_bounded() {
        let message = "Can you fix this?\nAuthorization: Bearer private-text\nKeep this line";
        assert_eq!(
            chat_text(message),
            "Can you fix this?\n[Possible credential hidden]\nKeep this line"
        );
        assert!(chat_text(&"界".repeat(100_000)).ends_with("[message shortened]"));
    }

    #[test]
    fn private_key_blocks_are_hidden_through_the_matching_footer() {
        for label in [
            "PRIVATE KEY",
            "RSA PRIVATE KEY",
            "EC PRIVATE KEY",
            "ENCRYPTED PRIVATE KEY",
            "OPENSSH PRIVATE KEY",
            "PGP PRIVATE KEY BLOCK",
        ] {
            let block = format!(
                "  -----BEGIN {label}-----\r\nsynthetic body\r\nsecond line\r\n-----END {label}-----"
            );
            assert_eq!(
                chat_text(&format!("Before\n{block}{block}\nAfter")),
                "Before\n[Possible credential hidden]\nAfter"
            );
        }
    }

    #[test]
    fn incomplete_keys_stay_out_of_both_sides_of_a_saved_exchange() -> Result<()> {
        let home = tempfile::tempdir()?;
        let log = Log::new(home.path().join("debug-logs"));
        log.set_enabled(true)?;
        let trace = log.start("Test chat");
        let label = "RSA PRIVATE KEY";
        let text = format!(
            "Visible\n-----BEGIN {label}-----\nsynthetic body\n-----END CERTIFICATE-----\nmore private text"
        );
        trace.user_message(&text);
        trace.assistant_message(&text);
        let raw = log.read()?;
        assert_eq!(raw.matches("Visible").count(), 2);
        assert_eq!(raw.matches("[Possible credential hidden]").count(), 2);
        assert!(!raw.contains("synthetic body") && !raw.contains("more private text"));
        Ok(())
    }
}
