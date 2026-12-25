//! One protected record holds separate profiles and a stable installation ID.
//! Only the process lock lives on disk. Neither command arguments nor error
//! reports contain credentials, callback codes or model inputs.
use crate::Account;
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    env,
    fs::{self, File, OpenOptions},
    os::unix::fs::OpenOptionsExt,
    path::PathBuf,
    time::Duration,
};
use tokio::time::timeout;
use uuid::Uuid;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(test)]
mod tests;
#[cfg(target_os = "linux")]
use linux as platform;

const KEYRING_ERROR: &str =
    "Unlock the desktop keyring or start a Secret Service session and retry.";
const MAX_RECORD: usize = 1024 * 1024;

#[derive(Serialize, Deserialize)]
pub struct Vault {
    pub host: String,
    pub entries: Vec<Registration>,
    pub welcomed: bool,
    // A second slot is used only if an older writer damaged the first.
    // It is a property of the keyring lookup, never of the JSON itself.
    #[serde(skip)]
    recovery: bool,
}

impl Vault {
    pub fn empty() -> Self {
        Self {
            host: Uuid::new_v4().urn().to_string(),
            entries: vec![],
            welcomed: false,
            recovery: false,
        }
    }
    pub fn index(&self, id: &str) -> Result<usize> {
        self.entries
            .iter()
            .position(|r| r.id == id)
            .context("Choose an existing ChatGPT account")
    }
}

#[derive(Serialize, Deserialize)]
pub struct Registration {
    pub id: String,
    pub client_id: String,
    pub subject: Option<String>,
    pub email: Option<String>,
    pub session: Option<Session>,
}

impl Registration {
    pub fn account(&self, welcome: bool) -> Account {
        let label = self.email.as_deref().unwrap_or("ChatGPT");
        Account {
            id: self.id.clone(),
            label: format!("{label} · {}", self.id.chars().take(8).collect::<String>()),
            signed_in: self.session.is_some(),
            plan_enabled: self.session.as_ref().is_some_and(Session::permitted),
            welcome,
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct Session {
    pub access: String,
    pub refresh: Option<String>,
    pub expires_at: u64,
    pub scope: String,
    pub nonce: String,
}
impl Session {
    pub fn permitted(&self) -> bool {
        ["resource.invoke", "chatgpt.tokens.use.direct"]
            .iter()
            .all(|name| self.scope.split_ascii_whitespace().any(|v| v == *name))
    }
}

pub trait Store {
    async fn load(&self) -> Result<Vault>;
    async fn save(&self, vault: &Vault) -> Result<()>;
}

pub struct Keyring;

pub fn lock() -> Result<File> {
    let root = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|v| PathBuf::from(v).join(".cache")))
        .context("A local desktop session is required for ChatGPT")?;
    let dir = root.join("layerwork");
    fs::create_dir_all(&dir).context("Cannot prepare the ChatGPT session lock")?;
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(dir.join("chatgpt.lock"))
        .context("Cannot open the ChatGPT session lock")?;
    fs2::FileExt::try_lock_exclusive(&file)
        .context("A ChatGPT request is in progress. Wait for it to finish or cancel it.")?;
    Ok(file)
}

fn decode(record: &[u8], recovery: bool) -> Result<Vault> {
    ensure!(
        record.len() <= MAX_RECORD,
        "The saved ChatGPT record exceeds the supported size."
    );
    match serde_json::from_slice::<Vault>(record) {
        Ok(mut vault) => {
            vault.recovery = recovery;
            Ok(vault)
        }
        // Ubuntu 24.04 secret-tool may exit successfully after writing only
        // the first 8192 bytes. Do not use partial tokens, replace that entry
        // or make the user delete it just to start a new sign-in.
        Err(_) if !recovery => Ok(Vault { recovery: true, ..Vault::empty() }),
        Err(_) => anyhow::bail!("The recovery entry for Layerwork ChatGPT accounts is damaged. No records were changed."),
    }
}

impl Store for Keyring {
    async fn load(&self) -> Result<Vault> {
        timeout(Duration::from_secs(25), platform::load())
            .await
            .context(KEYRING_ERROR)?
    }

    async fn save(&self, vault: &Vault) -> Result<()> {
        let record = serde_json::to_vec(vault)?;
        ensure!(
            record.len() <= MAX_RECORD,
            "The ChatGPT keyring record is full. Sign out unused accounts."
        );
        timeout(
            Duration::from_secs(25),
            platform::save(&record, vault.recovery),
        )
        .await
        .context(KEYRING_ERROR)?
    }
}
