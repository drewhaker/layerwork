//! Local provider fixtures. Never launch the browser, contact a real provider
//! or use the desktop's keyring.
use super::*;
use crate::{
    http::AUTHORIZE,
    response::{complete, models, Image},
};
use jsonwebtoken::{encode, jwk::Jwk, EncodingKey, Header};
use serde_json::{json, Value};
use std::{cell::RefCell, process::Command, sync::atomic::Ordering};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    task::JoinHandle,
};

const ACTIVE: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
const IDENTITY: &str = "openid profile email";
const ISSUED: &str = "issued";
const NONCE: &str = "test-nonce";
const EMAIL: &str = "demo@example.invalid";

#[test]
fn legacy_accounts_resume_only_an_unambiguous_usable_session() -> Result<()> {
    // 0.4.0–0.7.1 saved neither an active selector nor a model.
    let legacy = json!({
        "host":"urn:uuid:fixture", "welcomed":true,
        "entries":[{"id":"first","client_id":ISSUED,"subject":"fixture","email":EMAIL,
            "session":{"access":"old","refresh":"refreshable","expires_at":0,
                       "scope":ACTIVE,"nonce":NONCE}}]
    });
    let mut vault: Vault = serde_json::from_value(legacy.clone())?;
    let first = vault.account(0, false);
    assert!(first.selected && first.signed_in && first.plan_enabled);
    assert!(!first.welcome && first.model.is_none());
    assert_eq!(serde_json::to_value(&vault)?, legacy);

    vault.entries[0].session.as_mut().unwrap().refresh = None;
    let expired = vault.account(0, false);
    assert!(!expired.selected && !expired.signed_in && !expired.plan_enabled);
    let mut second = serde_json::from_value::<Registration>(legacy["entries"][0].clone())?;
    second.id = "second".into();
    vault.entries.push(second);
    assert!(!vault.account(1, false).selected);
    vault.selected = Some("first".into());
    assert!(!vault.account(0, false).selected && !vault.account(1, false).selected);
    vault.selected = Some("second".into());
    assert!(vault.account(1, false).selected);
    vault.entries[1].session.as_mut().unwrap().scope = IDENTITY.into();
    let limited = vault.account(1, false);
    assert!(limited.signed_in && !limited.plan_enabled);
    Ok(())
}

struct Memory(RefCell<Vec<u8>>);
impl Memory {
    fn new(vault: Vault) -> Self {
        Self(RefCell::new(serde_json::to_vec(&vault).unwrap()))
    }
    fn expired(scope: &str) -> Self {
        let mut vault = Vault::empty();
        vault.entries.push(Registration {
            id: "profile".into(),
            client_id: ISSUED.into(),
            subject: Some("fixture".into()),
            email: Some(EMAIL.into()),
            model: None,
            session: Some(Session {
                access: "expired".into(),
                refresh: Some("previous".into()),
                nonce: NONCE.into(),
                scope: scope.into(),
                expires_at: 0,
            }),
        });
        Self::new(vault)
    }
}
impl Store for Memory {
    async fn load(&self) -> Result<Vault> {
        Ok(serde_json::from_slice(&self.0.borrow())?)
    }
    async fn save(&self, vault: &Vault) -> Result<()> {
        self.0.replace(serde_json::to_vec(vault)?);
        Ok(())
    }
}

struct Signer {
    key: EncodingKey,
    keys: JwkSet,
}
impl Signer {
    fn new() -> Result<Self> {
        // Create only an in-memory throwaway test identity, without including
        // a key in the source tree or relying on a user's OpenSSL config.
        let generated = Command::new("openssl")
            .env(
                "OPENSSL_CONF",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            )
            .args([
                "genpkey",
                "-algorithm",
                "RSA",
                "-pkeyopt",
                "rsa_keygen_bits:2048",
                "-outform",
                "DER",
            ])
            .output()
            .context("Install openssl to run the OIDC fixtures")?;
        ensure!(
            generated.status.success(),
            "Cannot create the throwaway OIDC fixture"
        );
        // Depending on the OpenSSL version, genpkey emits either PKCS#1 or
        // a PKCS#8 wrapper. Give the local signing fixture the same PKCS#1
        // input on every runner, including Git for Windows with OpenSSL 4.
        let generated = zeroize::Zeroizing::new(generated.stdout);
        let der = pkcs8::PrivateKeyInfoRef::try_from(generated.as_slice())
            .map(|info| info.private_key.as_bytes())
            .unwrap_or(&generated);
        let key = EncodingKey::from_rsa_der(der);
        let mut jwk = Jwk::from_encoding_key(&key, Algorithm::RS256)?;
        jwk.common.key_id = Some("test".into());
        Ok(Self {
            key,
            keys: JwkSet { keys: vec![jwk] },
        })
    }
    fn token(&self, changes: Value) -> Result<String> {
        let mut header = Header::new(Algorithm::RS256);
        header.kid = Some("test".into());
        let mut claims = json!({"iss":ISSUER, "aud":ISSUED, "sub":"fixture", "nonce":NONCE,
            "email":EMAIL, "exp":now()?+300});
        for (key, value) in changes.as_object().unwrap() {
            claims[key] = value.clone();
        }
        Ok(encode(&header, &claims, &self.key)?)
    }
}

#[test]
fn only_verifies_the_signature_issuer_client_subject_nonce_and_lifetime_together() -> Result<()> {
    let signer = Signer::new()?;
    let valid = signer.token(json!({}))?;
    assert_eq!(
        verify(&valid, &signer.keys, ISSUED, NONCE, false)?.sub,
        "fixture"
    );
    assert!(verify(&valid, &Signer::new()?.keys, ISSUED, NONCE, false).is_err());
    for change in [
        json!({"iss":"other"}),
        json!({"aud":"other"}),
        json!({"azp":"other"}),
        json!({"aud":[ISSUED, "second"]}),
        json!({"sub":""}),
        json!({"exp":1}),
        json!({"nbf":now()?+1000}),
        json!({"nonce":"other"}),
        json!({"nonce":null}),
    ] {
        let token = signer.token(change)?;
        assert!(verify(&token, &signer.keys, ISSUED, NONCE, false).is_err());
    }
    assert!(verify(
        &signer.token(json!({"nonce":null}))?,
        &signer.keys,
        ISSUED,
        NONCE,
        true
    )
    .is_ok());
    Ok(())
}

fn discovery() -> Value {
    json!({"issuer":ISSUER, "authorization_endpoint":AUTHORIZE, "token_endpoint":TOKEN,
           "revocation_endpoint":REVOKE,"jwks_uri":JWKS})
}
fn catalog() -> Value {
    json!({"models":[
        {"visibility":"hide","slug":"hidden"},
        {"visibility":"list","slug":"eligible","display_name":"Visible","input_modalities":["image","text"]},
        {"visibility":"list","slug":"text","input_modalities":["text"]}
    ]})
}
fn credentials(identity: Option<String>, scope: &str) -> Value {
    json!({"access_token":"current","refresh_token":"rotated","token_type":"Bearer",
           "expires_in":3600,"id_token":identity,"scope":scope})
}
fn grant() -> Grant {
    Grant {
        code: "redeem".into(),
        client_id: ISSUED.into(),
        nonce: NONCE.into(),
        redirect: "http://127.0.0.1:10001/auth/callback".into(),
        verifier: "test-verifier".into(),
    }
}

struct Request {
    route: String,
    auth: Option<String>,
    body: String,
}
type Reply = (u16, String);
fn ok(json: Value) -> Reply {
    (200, json.to_string())
}
async fn script(replies: Vec<Reply>) -> Result<(Provider, JoinHandle<Result<Vec<Request>>>)> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let mut provider = Provider::new()?;
    provider.fixture = Some(format!("http://{}", listener.local_addr()?));
    let responses = tokio::spawn(async move {
        let mut requests = Vec::new();
        for (status, body) in replies {
            let (socket, _) = timeout(Duration::from_secs(5), listener.accept()).await??;
            let mut socket = BufReader::new(socket);
            let mut header = String::new();
            socket.read_line(&mut header).await?;
            let route = header.trim().to_string();
            let mut auth = None;
            let mut length = 0;
            loop {
                header.clear();
                let count = socket.read_line(&mut header).await?;
                ensure!(count > 0, "unexpected end of fixture request");
                if header == "\r\n" {
                    break;
                }
                let (name, value) = header.split_once(':').unwrap();
                if name.eq_ignore_ascii_case("content-length") {
                    length = value.trim().parse()?
                }
                if name.eq_ignore_ascii_case("authorization") {
                    auth = Some(value.trim().to_owned())
                }
            }
            let mut bytes = vec![0; length];
            socket.read_exact(&mut bytes).await?;
            requests.push(Request {
                route,
                auth,
                body: String::from_utf8(bytes)?,
            });
            let message=format!("HTTP/1.1 {status} Fixture\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len());
            socket.get_mut().write_all(message.as_bytes()).await?;
        }
        Ok(requests)
    });
    Ok((provider, responses))
}

#[tokio::test(flavor = "current_thread")]
async fn first_login_to_stream_and_signout_uses_only_the_selected_profile() -> Result<()> {
    let signer = Signer::new()?;
    let store = Memory::new(Vault::empty());
    let cancel = AtomicBool::new(false);
    let answer = json!({"request_id":"test","source_sha256":"example","rationale":"Finished",
        "assumptions":[],"affected_ids":[],"operations":[]})
    .to_string();
    let event = json!({"type":"response.completed","response":{"status":"completed","output":[
        {"type":"message","phase":"commentary","content":[{"type":"output_text","text":"Checking the photo"}]},
        {"type":"reasoning"},{"type":"message","phase":"final_answer","content":[{"type":"output_text","text":answer}]}
    ]}});
    let (service, seen) = script(vec![
        ok(credentials(Some(signer.token(json!({}))?), ACTIVE)),
        ok(json!(signer.keys)),
        ok(catalog()),
        ok(catalog()),
        (200, format!("data: {event}\n\n")),
        ok(discovery()),
        (200, String::new()),
    ])
    .await?;
    let vault = store.load().await?;
    let host = vault.host.clone();
    let account = exchange(&service, &store, vault, grant(), None, &cancel).await?;
    assert!(account.label.contains(EMAIL));
    assert!(account.signed_in && account.plan_enabled && account.welcome);
    assert!(account.selected);
    let reopened = store.load().await?;
    assert_eq!(reopened.selected.as_ref(), Some(&account.id));
    assert!(reopened.account(0, false).selected);
    let token = access(&service, &store, &account.id, &cancel).await?;
    let choices = models(&service, &token, &cancel).await?;
    assert_eq!(choices.len(), 2);
    assert_eq!(choices[0].display_name, "Visible");
    let image = Image {
        mime: "image/jpeg".into(),
        bytes: vec![255, 216, 255, 1],
    };
    let text = complete(
        &service,
        &token,
        &choices[0].slug,
        "Return one JSON object",
        r#"{"request":"Example","reply_format":"Return one JSON object"}"#,
        &[image],
        &cancel,
    )
    .await?;
    assert_eq!(text.0, answer);
    assert!(text.1.is_none());
    assert!(sign_out(&service, &store, &account.id, &cancel).await?);
    let saved = store.load().await?;
    assert_eq!(saved.host, host);
    assert!(saved.entries[0].session.is_none());
    assert_eq!(saved.entries[0].client_id, ISSUED);
    assert!(saved.welcomed);
    assert!(saved.selected.is_none());
    assert!(!saved.account(0, false).selected);
    let requests = seen.await??;
    assert!(requests[0]
        .route
        .starts_with("POST /api/accounts/oauth/token "));
    for field in [
        "grant_type=authorization_code",
        "code_verifier=test-verifier",
        "client_id=issued",
        "resource=https%3A%2F%2Fapi.openai.com%2Fv1",
        "redirect_uri=http%3A%2F%2F127.0.0.1%3A10001%2Fauth%2Fcallback",
    ] {
        assert!(requests[0].body.contains(field));
    }
    assert!(requests[2].route.starts_with("GET /v1/models "));
    assert!(requests[4].route.starts_with("POST /v1/responses "));
    for (i, request) in requests.iter().enumerate() {
        assert_eq!(
            request.auth.as_deref(),
            (2..=4).contains(&i).then_some("Bearer current")
        );
    }
    let payload: Value = serde_json::from_str(&requests[4].body)?;
    assert_eq!(payload["model"], "eligible");
    assert_eq!(payload["text"]["format"]["type"], "json_object");
    assert!(payload["instructions"].as_str().unwrap().contains("JSON"));
    let prompt = &payload["input"][0]["content"][1];
    assert_eq!(prompt["type"], "input_text");
    assert!(prompt["text"].as_str().unwrap().contains("JSON"));
    assert_eq!(payload["store"], false);
    assert_eq!(payload["stream"], true);
    assert!(requests[6]
        .route
        .starts_with("POST /api/accounts/oauth/revoke "));
    assert!(requests[6]
        .body
        .contains("token=rotated&token_type_hint=refresh_token&client_id=issued"));
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn identity_only_consent_and_mismatched_identities_cannot_start_inference() -> Result<()> {
    let signer = Signer::new()?;
    let store = Memory::new(Vault::empty());
    let cancel = AtomicBool::new(false);
    let (service, seen) = script(vec![
        ok(credentials(Some(signer.token(json!({}))?), IDENTITY)),
        ok(json!(signer.keys)),
        ok(credentials(
            Some(signer.token(json!({"sub":"someone_else"}))?),
            ACTIVE,
        )),
        ok(json!(signer.keys)),
        ok(credentials(Some(signer.token(json!({}))?), ACTIVE)),
        ok(json!(signer.keys)),
        ok(credentials(Some(signer.token(json!({}))?), ACTIVE)),
        ok(json!(signer.keys)),
    ])
    .await?;
    let account = exchange(
        &service,
        &store,
        store.load().await?,
        grant(),
        None,
        &cancel,
    )
    .await?;
    assert!(account.signed_in && !account.plan_enabled && !account.welcome);
    assert!(access(&service, &store, &account.id, &cancel)
        .await
        .is_err());
    assert!(exchange(
        &service,
        &store,
        store.load().await?,
        grant(),
        Some(0),
        &cancel
    )
    .await
    .is_err());
    for first in [true, false] {
        let next = exchange(
            &service,
            &store,
            store.load().await?,
            grant(),
            Some(0),
            &cancel,
        )
        .await?;
        assert_eq!(next.id, account.id);
        assert_eq!(next.welcome, first);
        assert!(next.plan_enabled);
    }
    assert_eq!(seen.await??.len(), 8);
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn refresh_rotates_credentials_and_clears_only_invalid_sessions() -> Result<()> {
    let cancel = AtomicBool::new(false);
    for status in [200, 400, 503] {
        let store = Memory::expired(ACTIVE);
        let mut vault = store.load().await?;
        vault.selected = Some("profile".into());
        vault.entries[0].model = Some(crate::Model {
            slug: "eligible".into(),
            display_name: "Visible".into(),
        });
        store.save(&vault).await?;
        let body = if status == 200 {
            credentials(None, ACTIVE)
        } else {
            json!({"error":"invalid_grant","message":"private"})
        };
        let (service, seen) = script(vec![
            ok(discovery()),
            ok(json!({"keys":[]})),
            (status, body.to_string()),
        ])
        .await?;
        let result = access(&service, &store, "profile", &cancel).await;
        let requests = seen.await??;
        let form = &requests[2].body;
        assert!(form.contains("grant_type=refresh_token&client_id=issued&refresh_token=previous"));
        assert!(!form.contains("scope"));
        let saved = store.load().await?;
        assert_eq!(saved.account(0, false).selected, status != 400);
        assert_eq!(saved.entries[0].model, vault.entries[0].model);
        let refresh = saved.entries[0]
            .session
            .as_ref()
            .and_then(|s| s.refresh.as_deref());
        if status == 200 {
            assert_eq!(result?, "current");
            assert_eq!(refresh, Some("rotated"));
            assert_eq!(
                access(&service, &store, "profile", &cancel).await?,
                "current"
            );
        } else {
            assert!(!result.unwrap_err().to_string().contains("private"));
            assert_eq!(refresh, (status == 503).then_some("previous"));
        }
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn hidden_models_unsupported_media_and_quota_errors_stop_without_retry() -> Result<()> {
    let cancel = AtomicBool::new(false);
    let (service, seen) = script(vec![
        ok(catalog()),
        ok(catalog()),
        ok(catalog()),
        (
            429,
            json!({"error":{"message":"private response"}}).to_string(),
        ),
    ])
    .await?;
    let image = Image {
        mime: "image/jpeg".into(),
        bytes: vec![255, 216, 255],
    };
    let token = "fixture";
    assert!(
        complete(&service, token, "hidden", "Rules", "Example", &[], &cancel)
            .await
            .is_err()
    );
    assert!(complete(
        &service,
        token,
        "text",
        "Rules",
        "Example",
        &[image],
        &cancel
    )
    .await
    .is_err());
    let error = complete(&service, token, "text", "Rules", "Example", &[], &cancel)
        .await
        .unwrap_err()
        .to_string();
    assert!(error.contains("429") && error.contains("Manage usage") && !error.contains("private"));
    assert_eq!(seen.await??.len(), 4);
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn canceled_remote_signout_still_clears_local_credentials() -> Result<()> {
    let store = Memory::expired(ACTIVE);
    let (service, seen) = script(vec![]).await?;
    let cancel = AtomicBool::new(false);
    let stop = async {
        sleep(Duration::from_millis(5)).await;
        cancel.store(true, Ordering::Relaxed);
    };
    let (result, _) = tokio::join!(interruptible::<()>(&cancel, std::future::pending()), stop);
    assert_eq!(result.unwrap_err().to_string(), "Canceled");
    assert!(!sign_out(&service, &store, "profile", &cancel).await?);
    assert!(store.load().await?.entries[0].session.is_none());
    assert!(seen.await??.is_empty());
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn changed_discovery_and_expired_codes_never_redirect_or_lose_the_registration() -> Result<()>
{
    let store = Memory::new(Vault::empty());
    let cancel = AtomicBool::new(false);
    let mut metadata = discovery();
    metadata["token_endpoint"] = json!("https://invalid.example/token");
    let (service, seen) = script(vec![
        ok(metadata),
        (
            400,
            json!({"error":"invalid_grant","error_description":"private"}).to_string(),
        ),
    ])
    .await?;
    assert!(service.discover().await.is_err());
    let result = exchange(
        &service,
        &store,
        store.load().await?,
        grant(),
        None,
        &cancel,
    )
    .await;
    assert!(!result.unwrap_err().to_string().contains("private"));
    let saved = store.load().await?;
    assert_eq!(saved.entries.len(), 1);
    assert_eq!(saved.entries[0].client_id, ISSUED);
    assert!(saved.entries[0].session.is_none());
    assert_eq!(seen.await??.len(), 2);
    Ok(())
}
