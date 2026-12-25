use anyhow::{ensure, Context, Result};
use reqwest::{Client, Method, RequestBuilder, Response};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::Value;
use std::{fmt, time::Duration};

pub const ISSUER: &str = "https://auth.openai.com";
pub const RESOURCE: &str = "https://api.openai.com/v1";
pub const AUTHORIZE: &str = "https://auth.openai.com/api/accounts/authorize";
pub const TOKEN: &str = "https://auth.openai.com/api/accounts/oauth/token";
pub const REVOKE: &str = "https://auth.openai.com/api/accounts/oauth/revoke";
pub const JWKS: &str = "https://auth.openai.com/.well-known/jwks.json";
const DISCOVERY: &str = "https://auth.openai.com/.well-known/openid-configuration";

pub struct Provider {
    http: Client,
    #[cfg(test)]
    pub fixture: Option<String>,
}

impl Provider {
    pub fn new() -> Result<Self> {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .user_agent("Layerwork")
            .build()
            .context("Cannot start the ChatGPT network client")?;
        Ok(Self {
            http,
            #[cfg(test)]
            fixture: None,
        })
    }

    pub fn request(&self, method: Method, url: &str) -> RequestBuilder {
        #[cfg(test)]
        {
            let fixture = self
                .fixture
                .as_ref()
                .expect("Tests require a local provider");
            assert!(fixture.starts_with("http://127.0.0.1:"));
            let path = reqwest::Url::parse(url).unwrap().path().to_owned();
            self.http.request(method, format!("{fixture}{path}"))
        }
        #[cfg(not(test))]
        self.http.request(method, url)
    }

    /// Fail closed if discovery changes the issuer or the approved destinations.
    pub async fn discover(&self) -> Result<()> {
        #[derive(Deserialize)]
        struct Discovery {
            issuer: String,
            authorization_endpoint: String,
            token_endpoint: String,
            jwks_uri: String,
            revocation_endpoint: String,
        }
        let d: Discovery = json(self.request(Method::GET, DISCOVERY)).await?;
        ensure!(
            d.issuer == ISSUER
                && d.authorization_endpoint == AUTHORIZE
                && d.token_endpoint == TOKEN
                && d.jwks_uri == JWKS
                && d.revocation_endpoint == REVOKE,
            "OpenAI changed its sign-in endpoints. Update Layerwork before signing in."
        );
        Ok(())
    }
}

async fn body(mut response: Response) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| anyhow::anyhow!("ChatGPT connection interrupted"))?
    {
        ensure!(
            bytes.len() + chunk.len() <= 2 * 1024 * 1024,
            "ChatGPT service response too large"
        );
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

pub async fn send(request: RequestBuilder) -> Result<Response> {
    let response = request.send().await.map_err(|e| {
        if e.is_timeout() {
            anyhow::anyhow!("ChatGPT timed out. Check connectivity and retry.")
        } else {
            anyhow::anyhow!("Cannot connect to ChatGPT. Check connectivity and retry.")
        }
    })?;
    if response.status() == 200 {
        return Ok(response);
    }
    let status = response.status().as_u16();
    let id = response
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .and_then(identifier);
    let data: Value = serde_json::from_slice(&body(response).await?).unwrap_or_default();
    Err(Failure::parse(status, &data, id).into())
}

pub async fn json<T: DeserializeOwned>(request: RequestBuilder) -> Result<T> {
    let bytes = body(send(request).await?).await?;
    serde_json::from_slice(&bytes)
        .map_err(|_| anyhow::anyhow!("Unexpected response format from ChatGPT"))
}

// Preserve short diagnostic identifiers only. Never surface response bodies,
// raw login URLs, tokens or uploaded content, even on transport failure.
fn identifier(value: &str) -> Option<String> {
    (!value.is_empty()
        && value.len() <= 96
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.-[]".contains(&byte)))
    .then(|| value.to_owned())
}

#[derive(Debug)]
pub struct Failure {
    pub status: u16,
    code: String,
    param: Option<String>,
    request_id: Option<String>,
}
impl Failure {
    pub fn parse(status: u16, data: &Value, request_id: Option<String>) -> Self {
        let error = data.get("error").unwrap_or(data);
        let code = error
            .as_str()
            .or_else(|| error["code"].as_str())
            .and_then(identifier)
            .unwrap_or_default();
        let param = error["param"].as_str().and_then(identifier);
        Self {
            status,
            code,
            param,
            request_id,
        }
    }
    pub fn terminal_refresh(&self) -> bool {
        matches!(self.status, 400 | 401 | 403)
            && matches!(
                self.code.as_str(),
                "invalid_grant"
                    | "invalid_refresh_token"
                    | "token_expired"
                    | "refresh_token_expired"
                    | "refresh_token_invalidated"
                    | "refresh_token_reused"
            )
    }
}
impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match (self.code.as_str(), self.status) {
            ("subscription_sharing_usage_limit_exceeded", _) | (_, 429) => {
                "ChatGPT usage limit reached. Open Manage usage to review your plan or app limit."
            }
            ("subscription_sharing_user_not_eligible", _) => {
                "This account or workspace is ineligible for ChatGPT plan usage."
            }
            ("subscription_sharing_unsupported_capability", _) => {
                "The selected model or input is unsupported. Review your model and attachments."
            }
            (
                "subscription_sharing_usage_unavailable" | "subscription_sharing_user_unavailable",
                _,
            )
            | (_, 500..=599) => "ChatGPT is temporarily unavailable. Retry later.",
            ("invalid_client", _) => {
                "OpenAI rejected the client registration. Check for a Layerwork update."
            }
            (_, _) if self.terminal_refresh() => {
                "The ChatGPT grant expired or was revoked. Sign in again."
            }
            (_, 401) => {
                "ChatGPT did not accept the current grant. Check the account or sign in again."
            }
            (_, 403) => {
                "OpenAI denied access. Check permissions, region and workspace eligibility."
            }
            _ => "ChatGPT could not complete the request.",
        };
        write!(f, "{message}")?;
        if self.status > 0 {
            write!(f, " HTTP {}", self.status)?;
        }
        if !self.code.is_empty() {
            write!(f, " · {}", self.code)?;
        }
        if let Some(param) = &self.param {
            write!(f, " · {param}")?;
        }
        if let Some(id) = &self.request_id {
            write!(f, " · {id}")?;
        }
        Ok(())
    }
}
impl std::error::Error for Failure {}
