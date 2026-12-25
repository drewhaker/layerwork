use crate::{
    callback::{authorize, Grant},
    http::{self, Failure, Provider, ISSUER, JWKS, RESOURCE, REVOKE, TOKEN},
    interruptible,
    store::{Registration, Session, Store, Vault},
    Account,
};
use anyhow::{bail, ensure, Context, Result};
use jsonwebtoken::{
    decode, decode_header,
    jwk::{JwkSet, KeyAlgorithm, KeyOperations, PublicKeyUse},
    Algorithm, DecodingKey, Validation,
};
use reqwest::Method;
use serde::Deserialize;
use std::{
    sync::atomic::AtomicBool,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

fn now() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

#[derive(Deserialize)]
struct Identity {
    sub: String,
    email: Option<String>,
    nonce: Option<String>,
    azp: Option<String>,
    aud: serde_json::Value,
}

const ID_ERROR: &str = "ChatGPT could not verify this identity. Start a fresh sign-in.";

fn verify(
    token: &str,
    keys: &JwkSet,
    client: &str,
    nonce: &str,
    refresh: bool,
) -> Result<Identity> {
    let header = decode_header(token).map_err(|_| anyhow::anyhow!(ID_ERROR))?;
    ensure!(header.alg == Algorithm::RS256, ID_ERROR);
    let jwk = keys
        .find(header.kid.as_deref().context(ID_ERROR)?)
        .context(ID_ERROR)?;
    ensure!(
        matches!(jwk.common.key_algorithm, None | Some(KeyAlgorithm::RS256))
            && matches!(
                jwk.common.public_key_use,
                None | Some(PublicKeyUse::Signature)
            )
            && jwk
                .common
                .key_operations
                .as_ref()
                .is_none_or(|ops| ops.contains(&KeyOperations::Verify)),
        ID_ERROR
    );
    let key = DecodingKey::from_jwk(jwk).map_err(|_| anyhow::anyhow!(ID_ERROR))?;
    let mut validation = Validation::new(Algorithm::RS256);
    validation.set_issuer(&[ISSUER]);
    validation.set_audience(&[client]);
    validation.set_required_spec_claims(&["iss", "aud", "sub", "exp"]);
    validation.validate_nbf = true;
    validation.leeway = 0;
    let claims = decode::<Identity>(token, &key, &validation)
        .map_err(|_| anyhow::anyhow!(ID_ERROR))?
        .claims;
    let multiple = claims.aud.as_array().is_some_and(|a| a.len() > 1);
    if multiple || claims.azp.is_some() {
        ensure!(claims.azp.as_deref() == Some(client), ID_ERROR);
    }
    ensure!(
        !claims.sub.is_empty()
            && (claims.nonce.as_deref() == Some(nonce) || (refresh && claims.nonce.is_none())),
        ID_ERROR
    );
    Ok(claims)
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
    id_token: Option<String>,
    token_type: String,
    expires_in: u64,
    scope: Option<String>,
}

impl Tokens {
    fn session(self, nonce: String, previous_scope: Option<String>) -> Result<Session> {
        ensure!(
            self.token_type.eq_ignore_ascii_case("Bearer")
                && !self.access_token.is_empty()
                && self.expires_in > 0,
            "Invalid ChatGPT grant. Sign in again."
        );
        let scope = self
            .scope
            .or(previous_scope)
            .context("No granted scopes returned by ChatGPT")?;
        Ok(Session {
            access: self.access_token,
            refresh: self.refresh_token.filter(|s| !s.is_empty()),
            expires_at: now()?
                .checked_add(self.expires_in)
                .context("Invalid ChatGPT token lifetime")?,
            scope,
            nonce,
        })
    }
}

pub async fn sign_in(
    service: &Provider,
    store: &impl Store,
    previous: Option<&str>,
    cancel: &AtomicBool,
) -> Result<Account> {
    let vault = interruptible(cancel, store.load()).await?;
    // A host must already be durable before initial dynamic registration.
    store.save(&vault).await?;
    let selected = previous.map(|id| vault.index(id)).transpose()?;
    interruptible(cancel, service.discover()).await?;
    let grant = interruptible(
        cancel,
        authorize(&vault.host, selected.map(|i| &vault.entries[i])),
    )
    .await?;
    exchange(service, store, vault, grant, selected, cancel).await
}

async fn exchange(
    service: &Provider,
    store: &impl Store,
    mut vault: Vault,
    grant: Grant,
    selected: Option<usize>,
    cancel: &AtomicBool,
) -> Result<Account> {
    let index = if let Some(i) = selected {
        ensure!(vault.entries[i].client_id == grant.client_id, ID_ERROR);
        i
    } else {
        ensure!(
            !vault.entries.iter().any(|r| r.client_id == grant.client_id),
            "Choose the existing ChatGPT registration and sign in again"
        );
        // Retain the issued client ID now, so a canceled or expired code can
        // be retried without registering another client for this workspace.
        vault.entries.push(Registration {
            id: Uuid::new_v4().to_string(),
            client_id: grant.client_id.clone(),
            subject: None,
            email: None,
            session: None,
            model: None,
        });
        store.save(&vault).await?;
        vault.entries.len() - 1
    };
    let form = [
        ("grant_type", "authorization_code"),
        ("client_id", &grant.client_id),
        ("code", &grant.code),
        ("code_verifier", &grant.verifier),
        ("redirect_uri", &grant.redirect),
        ("resource", RESOURCE),
    ];
    let tokens: Tokens = interruptible(
        cancel,
        http::json(service.request(Method::POST, TOKEN).form(&form)),
    )
    .await?;
    let keys = interruptible(cancel, http::json(service.request(Method::GET, JWKS))).await?;
    let identity = verify(
        tokens.id_token.as_deref().context(ID_ERROR)?,
        &keys,
        &grant.client_id,
        &grant.nonce,
        false,
    )?;
    let entry = &mut vault.entries[index];
    ensure!(
        entry
            .subject
            .as_ref()
            .is_none_or(|sub| *sub == identity.sub),
        "The selected ChatGPT registration belongs to another account"
    );
    entry.subject = Some(identity.sub);
    entry.email = identity
        .email
        .filter(|email| email.len() <= 320 && !email.chars().any(char::is_control));
    let session = tokens.session(grant.nonce, None)?;
    let welcome = session.permitted() && !vault.welcomed;
    vault.welcomed |= welcome;
    entry.session = Some(session);
    vault.selected = Some(entry.id.clone());
    let account = vault.account(index, welcome);
    store.save(&vault).await?;
    Ok(account)
}

pub async fn access(
    service: &Provider,
    store: &impl Store,
    account_id: &str,
    cancel: &AtomicBool,
) -> Result<String> {
    let mut vault = interruptible(cancel, store.load()).await?;
    let index = vault.index(account_id)?;
    let entry = &mut vault.entries[index];
    let session = entry.session.as_ref().context("Sign in to ChatGPT first")?;
    let disabled = "ChatGPT plan usage is disabled. Continue with ChatGPT to review permissions.";
    ensure!(session.permitted(), disabled);
    if session.current(now()?) {
        return Ok(session.access.clone());
    }
    let refresh = session
        .refresh
        .as_ref()
        .context("The ChatGPT session expired. Sign in again.")?;
    let form = [
        ("grant_type", "refresh_token"),
        ("client_id", &entry.client_id),
        ("refresh_token", refresh),
        ("resource", RESOURCE),
    ];
    interruptible(cancel, service.discover()).await?;
    // Retrieve keys before spending the one-time refresh grant. A failed
    // discovery or key fetch must leave the existing session recoverable.
    let keys = interruptible(cancel, http::json(service.request(Method::GET, JWKS))).await?;
    // Once the exchange starts, finish the bounded rotation and persist the
    // replacement before accepting cancellation. Never retry a consumed grant.
    let exchange = http::json::<Tokens>(service.request(Method::POST, TOKEN).form(&form)).await;
    let tokens = match exchange {
        Ok(tokens) => tokens,
        Err(error) => {
            if error
                .downcast_ref::<Failure>()
                .is_some_and(Failure::terminal_refresh)
            {
                entry.session = None;
                store.save(&vault).await?;
            }
            return Err(error);
        }
    };
    // A successful exchange has spent the previous refresh token. If the
    // replacement fails validation, discard the old token as well.
    let replacement = (|| {
        if let Some(id_token) = &tokens.id_token {
            let identity = verify(id_token, &keys, &entry.client_id, &session.nonce, true)?;
            ensure!(entry.subject.as_ref() == Some(&identity.sub), ID_ERROR);
        }
        tokens.session(session.nonce.clone(), Some(session.scope.clone()))
    })();
    let replacement = match replacement {
        Ok(replacement) => replacement,
        Err(error) => {
            entry.session = None;
            store.save(&vault).await?;
            return Err(error);
        }
    };
    let access = replacement.access.clone();
    let allowed = replacement.permitted();
    entry.session = Some(replacement);
    store.save(&vault).await?;
    ensure!(allowed, disabled);
    Ok(access)
}

pub async fn sign_out(
    service: &Provider,
    store: &impl Store,
    account_id: &str,
    cancel: &AtomicBool,
) -> Result<bool> {
    let mut vault = store.load().await?;
    let index = vault.index(account_id)?;
    let entry = &mut vault.entries[index];
    let refresh = entry.session.take().and_then(|s| s.refresh);
    if vault.selected.as_deref() == Some(account_id) {
        vault.selected = None;
    }
    let confirmed = match refresh {
        Some(token) => interruptible(cancel, revoke(service, &entry.client_id, &token))
            .await
            .is_ok(),
        None => true,
    };
    store.save(&vault).await?;
    Ok(confirmed)
}

async fn revoke(service: &Provider, client: &str, token: &str) -> Result<()> {
    let form = [
        ("token", token),
        ("token_type_hint", "refresh_token"),
        ("client_id", client),
    ];
    for attempt in 0..2 {
        if attempt > 0 {
            sleep(Duration::from_millis(500)).await;
        }
        let request = async {
            service.discover().await?;
            http::send(service.request(Method::POST, REVOKE).form(&form)).await?;
            Ok::<_, anyhow::Error>(())
        };
        match timeout(Duration::from_secs(6), request).await {
            Ok(Ok(())) => return Ok(()),
            Ok(Err(e)) if e.downcast_ref::<Failure>().is_some_and(|f| f.status < 500) => {
                return Err(e)
            }
            _ => {}
        }
    }
    bail!("Remote revocation unconfirmed")
}

#[cfg(test)]
mod tests;
