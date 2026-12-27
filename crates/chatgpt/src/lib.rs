//! ChatGPT plan access for the native desktop. Call these blocking entry points
//! from a worker. ChatGPT uses plan sign-in only. The separate credential
//! helpers store third-party provider secrets in the platform vault.
use anyhow::{ensure, Context, Result};
use std::{
    future::Future,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use store::{Keyring, Store};
use tokio::time::sleep;

mod auth;
mod usage;
pub use usage::{unix_now, weekly_usage, WeeklyUsage};
mod callback;
mod http;
pub mod provider_keys;
mod store;

pub const USAGE_URL: &str = "https://chatgpt.com/settings/usage";

#[derive(Clone, Debug)]
pub struct Account {
    /// Local selector. The OAuth client ID, subject and tokens stay in the adapter.
    pub id: String,
    pub label: String,
    pub signed_in: bool,
    pub plan_enabled: bool,
    /// The saved selection can be restored locally without contacting ChatGPT.
    pub selected: bool,
    pub model: Option<Model>,
    /// Display the first-use plan notice after this successful sign-in.
    pub welcome: bool,
}

fn run<T>(cancel: &AtomicBool, operation: impl Future<Output = Result<T>>) -> Result<T> {
    ensure!(!cancel.load(Ordering::Relaxed), "Canceled");
    // Hold through every read / rotate / save and request so two desktop
    // processes cannot exchange a rotating token or disconnect concurrently.
    let _lock = store::lock()?;
    run_worker(operation)
}

// Read-only Codex queries do not touch the keyring or the OAuth session.
// Avoid holding the account lock while another process retrieves the limit.
fn run_worker<T>(operation: impl Future<Output = Result<T>>) -> Result<T> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("Cannot start the ChatGPT worker")?;
    let result = runtime.block_on(operation);
    runtime.shutdown_timeout(Duration::from_millis(150));
    result
}

async fn interruptible<T>(
    cancel: &AtomicBool,
    operation: impl Future<Output = Result<T>>,
) -> Result<T> {
    tokio::pin!(operation);
    loop {
        ensure!(!cancel.load(Ordering::Relaxed), "Canceled");
        tokio::select! {
            value = &mut operation => return value,
            _ = sleep(Duration::from_millis(40)) => {}
        }
    }
}

/// Local-only lookup. The desktop can stay offline until the user chooses a request.
pub fn accounts(cancel: &AtomicBool) -> Result<Vec<Account>> {
    run(cancel, async {
        let vault = interruptible(cancel, Keyring.load()).await?;
        Ok((0..vault.entries.len())
            .map(|i| vault.account(i, false))
            .collect())
    })
}

/// Keep account and model choices in the same protected record as the session.
/// Read it under the normal account lock so a stale window cannot replace a
/// rotated token or revive a session another window signed out of.
pub fn select_account(account_id: &str, cancel: &AtomicBool) -> Result<Account> {
    run(cancel, async {
        let mut vault = interruptible(cancel, Keyring.load()).await?;
        let index = vault.index(account_id)?;
        ensure!(
            vault.account(index, false).signed_in,
            "Sign in to ChatGPT again"
        );
        vault.selected = Some(account_id.to_owned());
        Keyring.save(&vault).await?;
        Ok(vault.account(index, false))
    })
}

pub fn remember_model(account_id: &str, model: &Model, cancel: &AtomicBool) -> Result<()> {
    run(cancel, async {
        let mut vault = interruptible(cancel, Keyring.load()).await?;
        let index = vault.index(account_id)?;
        ensure!(
            vault.account(index, false).plan_enabled,
            "Check the saved ChatGPT account"
        );
        vault.entries[index].model = Some(model.clone());
        Keyring.save(&vault).await
    })
}

pub fn sign_in(previous: Option<&str>, cancel: &AtomicBool) -> Result<Account> {
    run(cancel, async {
        auth::sign_in(&http::Provider::new()?, &Keyring, previous, cancel).await
    })
}

/// False means local credentials were removed but remote revocation could not
/// be confirmed. In that case, offer the ChatGPT settings link.
pub fn sign_out(account_id: &str, cancel: &AtomicBool) -> Result<bool> {
    run(cancel, async {
        auth::sign_out(&http::Provider::new()?, &Keyring, account_id, cancel).await
    })
}

mod response;
pub use response::{Image, Model};

pub fn models(account_id: &str, cancel: &AtomicBool) -> Result<Vec<Model>> {
    run(cancel, async {
        let provider = http::Provider::new()?;
        let token = auth::access(&provider, &Keyring, account_id, cancel).await?;
        response::models(&provider, &token, cancel).await
    })
}

pub fn complete(
    account_id: &str,
    model_slug: &str,
    instructions: &str,
    prompt_and_context: &str,
    images: &[Image],
    cancel: &AtomicBool,
) -> Result<String> {
    complete_with_usage(
        account_id,
        model_slug,
        instructions,
        prompt_and_context,
        images,
        cancel,
    )
    .map(|(text, _)| text)
}

pub fn complete_with_usage(
    account_id: &str,
    model_slug: &str,
    instructions: &str,
    prompt_and_context: &str,
    images: &[Image],
    cancel: &AtomicBool,
) -> Result<(String, Option<WeeklyUsage>)> {
    run(cancel, async {
        let provider = http::Provider::new()?;
        let token = auth::access(&provider, &Keyring, account_id, cancel).await?;
        response::complete(
            &provider,
            &token,
            model_slug,
            instructions,
            prompt_and_context,
            images,
            cancel,
        )
        .await
    })
}
