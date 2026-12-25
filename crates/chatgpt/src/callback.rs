//! One listener, state, nonce and PKCE verifier per browser attempt.
use crate::{
    http::{AUTHORIZE, RESOURCE},
    store::Registration,
};
use anyhow::{bail, ensure, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use reqwest::Url;
use sha2::{Digest, Sha256};
use std::{collections::HashMap, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};

const DYNAMIC: &str = "dynamic_agent_client";
const SCOPE: &str = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";

pub struct Grant {
    pub code: String,
    pub client_id: String,
    pub redirect: String,
    pub verifier: String,
    pub nonce: String,
}

struct Attempt {
    authority: String,
    redirect: String,
    state: String,
    nonce: String,
    verifier: String,
    previous: Option<String>,
}

fn random() -> Result<String> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("Cannot start secure sign-in"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

impl Attempt {
    fn new(authority: String, previous: Option<&Registration>) -> Result<Self> {
        Ok(Self {
            redirect: format!("http://{authority}/auth/callback"),
            authority,
            state: random()?,
            nonce: random()?,
            verifier: random()?,
            previous: previous.map(|entry| entry.client_id.clone()),
        })
    }

    fn url(&self, host: &str, reconsent: bool) -> Result<Url> {
        let mut url = Url::parse(AUTHORIZE)?;
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(self.verifier.as_bytes()));
        url.query_pairs_mut()
            .append_pair("client_id", self.previous.as_deref().unwrap_or(DYNAMIC))
            .append_pair("ext_agent_host_id", host)
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", &self.redirect)
            .append_pair("scope", SCOPE)
            .append_pair("resource", RESOURCE)
            .append_pair("state", &self.state)
            .append_pair("nonce", &self.nonce)
            .append_pair("code_challenge_method", "S256")
            .append_pair("code_challenge", &challenge);
        // Keep tokens out of process arguments and let OpenAI handle account selection.
        if self.previous.is_none() {
            url.query_pairs_mut()
                .append_pair("agent_name_hint", "Layerwork");
        } else if reconsent {
            url.query_pairs_mut().append_pair("prompt", "consent");
        }
        Ok(url)
    }

    fn validate(&self, request: &str) -> Result<Option<Grant>> {
        let mut lines = request.split("\r\n");
        let Some(path) = lines
            .next()
            .and_then(|line| line.strip_prefix("GET "))
            .and_then(|line| line.strip_suffix(" HTTP/1.1"))
        else {
            return Ok(None);
        };
        if !path.starts_with("/auth/callback?") || path.contains('#') {
            return Ok(None);
        }
        let mut host = lines
            .filter_map(|line| line.split_once(':'))
            .filter(|(k, _)| k.eq_ignore_ascii_case("host"));
        if host.next().map(|(_, v)| v.trim()) != Some(&self.authority) || host.next().is_some() {
            return Ok(None);
        }
        let url = Url::parse(&format!("http://{}{path}", self.authority))?;
        let mut values = HashMap::new();
        for (k, v) in url.query_pairs() {
            if values.insert(k, v).is_some() {
                return Ok(None);
            }
        }
        if values.get("state").map(|v| v.as_ref()) != Some(&self.state) {
            return Ok(None);
        }
        if values.contains_key("error") {
            bail!("ChatGPT sign-in was declined or canceled. Continue manually or sign in again.");
        }
        let returned = values.get("client_id").map(|v| v.as_ref());
        let client_id = match (&self.previous, returned) {
            (Some(issued), Some(other)) if issued != other => {
                bail!("ChatGPT returned a different client registration")
            }
            (Some(issued), _) => issued,
            (None, Some(new)) => new,
            _ => bail!("ChatGPT did not issue a client registration"),
        };
        ensure!(
            !client_id.is_empty()
                && client_id != DYNAMIC
                && client_id.len() <= 512
                && client_id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
            "Invalid ChatGPT client registration"
        );
        let code = values
            .get("code")
            .filter(|v| !v.is_empty())
            .context("ChatGPT did not return an authorization code")?;
        Ok(Some(Grant {
            code: code.to_string(),
            client_id: client_id.to_string(),
            redirect: self.redirect.clone(),
            verifier: self.verifier.clone(),
            nonce: self.nonce.clone(),
        }))
    }

    async fn listen(&self, listener: TcpListener) -> Result<Grant> {
        loop {
            let (mut socket, _) = listener.accept().await?;
            let Ok(Ok(request)) = timeout(Duration::from_secs(2), headers(&mut socket)).await
            else {
                continue;
            };
            let result = self.validate(&request);
            let status = match &result {
                Ok(Some(_)) => "200 OK",
                _ => "400 Bad Request",
            };
            // Do not reflect a single byte of the callback into the browser.
            let reply = format!(
                "HTTP/1.1 {status}\r\n\
                 Content-Type: text/plain; charset=utf-8\r\n\
                 Cache-Control: no-store\r\n\
                 Referrer-Policy: no-referrer\r\n\
                 Content-Security-Policy: default-src 'none'\r\n\
                 Connection: close\r\n\r\n\
                 Return to Layerwork to check your ChatGPT sign-in."
            );
            let _ = timeout(Duration::from_secs(1), socket.write_all(reply.as_bytes())).await;
            if let Some(grant) = result? {
                return Ok(grant);
            }
        }
    }
}

async fn headers(socket: &mut TcpStream) -> Result<String> {
    let mut buffer = [0u8; 16 * 1024];
    let mut count = 0;
    while count < buffer.len() {
        let n = socket.read(&mut buffer[count..]).await?;
        if n == 0 {
            break;
        }
        let start = count.saturating_sub(3);
        count += n;
        if buffer[start..count].windows(4).any(|w| w == b"\r\n\r\n") {
            let text = std::str::from_utf8(&buffer[..count])?;
            return Ok(text.split("\r\n\r\n").next().unwrap_or_default().into());
        }
    }
    bail!("Invalid callback headers")
}

pub async fn authorize(host: &str, previous: Option<&Registration>) -> Result<Grant> {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .context("Cannot bind the ChatGPT loopback callback")?;
    let attempt = Attempt::new(listener.local_addr()?.to_string(), previous)?;
    let reconsent = previous
        .and_then(|entry| entry.session.as_ref())
        .is_some_and(|s| !s.permitted());
    let url = attempt.url(host, reconsent)?;
    let opened = timeout(Duration::from_secs(10), open_browser(url))
        .await
        .context("System browser timed out")??;
    ensure!(opened, "Set up a default web browser for ChatGPT sign-in");
    timeout(Duration::from_secs(300), attempt.listen(listener))
        .await
        .context("ChatGPT sign-in timed out. Start a new attempt.")?
}

#[cfg(unix)]
async fn open_browser(url: Url) -> Result<bool> {
    use std::process::Stdio;
    use tokio::process::Command;

    #[cfg(target_os = "macos")]
    let mut browser = Command::new("/usr/bin/open");
    #[cfg(target_os = "linux")]
    let mut browser = {
        let mut gio = Command::new("/usr/bin/gio");
        gio.arg("open");
        gio
    };
    Ok(browser
        .arg(url.as_str())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .status()
        .await
        .context("Cannot open your system browser")?
        .success())
}

#[cfg(windows)]
async fn open_browser(url: Url) -> Result<bool> {
    use std::ptr::{null, null_mut};
    use windows_sys::{
        core::w,
        Win32::{
            System::Com::{
                CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
            },
            UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
        },
    };

    tokio::task::spawn_blocking(move || {
        let target: Vec<_> = url.as_str().encode_utf16().chain([0]).collect();
        // SAFETY: Both strings are NUL-terminated and live throughout the call.
        // Pass the HTTPS URL directly to its registered handler, with no shell
        // arguments. Balance every successful COM initialization on this thread.
        unsafe {
            let mode = (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32;
            if CoInitializeEx(null(), mode) < 0 {
                return false;
            }
            let result = ShellExecuteW(
                null_mut(),
                w!("open"),
                target.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            );
            CoUninitialize();
            result as isize > 32
        }
    })
    .await
    .map_err(|_| anyhow::anyhow!("Cannot open your system browser"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;

    #[test]
    fn dynamic_registration_binds_pkce_state_and_client() -> Result<()> {
        let mut a = Attempt::new("127.0.0.1:45555".into(), None)?;
        let url = a.url("urn:uuid:host", false)?;
        let query = url.query_pairs().collect::<HashMap<_, _>>();
        assert_eq!(query["client_id"], DYNAMIC);
        assert_eq!(query["agent_name_hint"], "Layerwork");
        assert_eq!(query["code_challenge_method"], "S256");
        assert_eq!(
            query["code_challenge"],
            URL_SAFE_NO_PAD.encode(Sha256::digest(a.verifier.as_bytes()))
        );
        assert!(!url.as_str().contains(&a.verifier));
        assert_ne!(a.nonce, a.state);
        let request = format!(
            "GET /auth/callback?state={}&code=approved HTTP/1.1\r\nHost: {}",
            a.state, a.authority
        );
        assert!(a.validate(&request).is_err());
        let issued = request.replace("code=approved", "code=approved&client_id=issued");
        let grant = a.validate(&issued)?.unwrap();
        assert_eq!(grant.client_id, "issued");
        assert_eq!(grant.redirect, query["redirect_uri"]);
        assert!(a.validate(&issued.replace(&a.state, "wrong"))?.is_none());
        assert!(a
            .validate(&issued.replace("code=", "state=x&code="))?
            .is_none());
        assert!(a
            .validate(&issued.replace(&a.authority, "wrong"))?
            .is_none());
        assert!(a
            .validate(&issued.replace("code=", "error=access_denied&code="))
            .is_err());
        a.previous = Some("saved".into());
        assert!(a.validate(&issued).is_err());
        assert_eq!(a.validate(&request)?.unwrap().client_id, "saved");
        let again = a.url("urn:uuid:host", true)?;
        assert!(!again.as_str().contains("agent_name_hint"));
        assert!(again.as_str().contains("prompt=consent"));
        Ok(())
    }

    #[tokio::test(flavor = "current_thread")]
    async fn loopback_waits_past_stray_requests_and_never_reflects_the_code() -> Result<()> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let authority = listener.local_addr()?.to_string();
        let a = Attempt::new(authority.clone(), None)?;
        let state = a.state.clone();
        let receiver = tokio::spawn(async move { a.listen(listener).await });
        for candidate in ["stray", &state] {
            let mut socket = TcpStream::connect(&authority).await?;
            let request = format!(
                "GET /auth/callback?state={candidate}&code=private-code&client_id=issued HTTP/1.1\r\n\
                 Host: {authority}\r\n\r\n"
            );
            socket.write_all(request.as_bytes()).await?;
            let mut reply = String::new();
            socket.read_to_string(&mut reply).await?;
            assert!(!reply.contains("private-code"));
            assert!(reply.contains("no-store"));
            assert_eq!(reply.contains("200 OK"), candidate == state);
        }
        let received = timeout(Duration::from_secs(2), receiver).await??;
        assert_eq!(received?.code, "private-code");
        Ok(())
    }
}
