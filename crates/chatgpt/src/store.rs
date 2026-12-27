//! One protected record holds separate profiles and a stable installation ID.
//! Linux uses Secret Service directly. Other platforms persist only encrypted
//! credentials. No tokens, callback codes or model inputs in args or errors.
use crate::{Account, Model};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
#[cfg(target_os = "linux")]
use std::{env, fs, path::PathBuf, time::Duration};
use std::{
    fs::{File, OpenOptions},
    path::Path,
};
#[cfg(target_os = "linux")]
use tokio::time::timeout;
use uuid::Uuid;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(windows, target_os = "macos", test))]
mod protected;
#[cfg(test)]
mod tests;
#[cfg(target_os = "linux")]
use linux as platform;

#[cfg(target_os = "macos")]
const KEYRING_ERROR: &str =
    "Unlock your login keychain and check access to the stored Layerwork ChatGPT account data.";
#[cfg(windows)]
const KEYRING_ERROR: &str = "Sign in with the same Windows user and check access to the stored Layerwork ChatGPT account data.";
#[cfg(target_os = "linux")]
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
    #[cfg(any(target_os = "linux", test))]
    #[serde(skip)]
    recovery: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(crate) provider_keys: std::collections::BTreeMap<String, ProviderKey>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct ProviderKey {
    pub binding: String,
    pub secret: String,
}

impl Drop for ProviderKey {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.secret);
    }
}

impl Vault {
    pub fn empty() -> Self {
        Self {
            host: Uuid::new_v4().urn().to_string(),
            entries: vec![],
            welcomed: false,
            #[cfg(any(target_os = "linux", test))]
            recovery: false,
            selected: None,
            provider_keys: Default::default(),
        }
    }
    pub fn index(&self, id: &str) -> Result<usize> {
        self.entries
            .iter()
            .position(|r| r.id == id)
            .context("Choose an existing ChatGPT account")
    }

    pub fn account(&self, index: usize, welcome: bool) -> Account {
        let entry = &self.entries[index];
        let label = entry.email.as_deref().unwrap_or("ChatGPT");
        let session = entry.session.as_ref().filter(|s| {
            s.current(crate::unix_now()) || s.refresh.as_ref().is_some_and(|r| !r.is_empty())
        });
        // Older releases kept the registrations but no active selector.
        // Never guess between accounts, including after an explicit sign-out.
        let selected = self
            .selected
            .as_ref()
            .map_or(self.entries.len() == 1, |id| id == &entry.id);
        Account {
            id: entry.id.clone(),
            label: format!("{label} · {}", entry.id.chars().take(8).collect::<String>()),
            signed_in: session.is_some(),
            plan_enabled: session.is_some_and(Session::permitted),
            selected: selected && session.is_some(),
            model: entry.model.clone(),
            welcome,
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct Registration {
    pub id: String,
    pub client_id: String,
    pub subject: Option<String>,
    pub email: Option<String>,
    pub session: Option<Session>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<Model>,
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
    // Use the same refresh margin for local restoration and online use.
    pub fn current(&self, now: u64) -> bool {
        !self.access.is_empty() && now.saturating_add(60) < self.expires_at
    }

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

#[cfg(target_os = "linux")]
fn directory() -> Result<PathBuf> {
    let root = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|v| PathBuf::from(v).join(".cache")))
        .context("A local desktop session is required for ChatGPT")?;
    let dir = root.join("layerwork");
    fs::create_dir_all(&dir).context("Cannot prepare the ChatGPT session lock")?;
    Ok(dir)
}

#[cfg(any(windows, target_os = "macos"))]
use protected::directory;

pub(super) struct SessionLock(File);

impl Drop for SessionLock {
    fn drop(&mut self) {
        // Explicitly release the advisory lock even if a duplicated handle
        // remains open in a child process or another file description.
        let _ = fs2::FileExt::unlock(&self.0);
    }
}

pub(super) fn lock() -> Result<SessionLock> {
    lock_in(&directory()?)
}

fn lock_in(dir: &Path) -> Result<SessionLock> {
    let path = dir.join("chatgpt.lock");
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    options.mode(0o600);
    #[cfg(any(windows, target_os = "macos"))]
    protected::no_follow(&mut options);
    let file = options
        .open(path)
        .map_err(|_| anyhow::anyhow!("Cannot open the ChatGPT session lock"))?;
    #[cfg(any(windows, target_os = "macos"))]
    protected::check_file(&file).map_err(|_| anyhow::anyhow!(KEYRING_ERROR))?;
    fs2::FileExt::try_lock_exclusive(&file)
        .context("A ChatGPT request is in progress. Wait for it to finish or cancel it.")?;
    Ok(SessionLock(file))
}

#[cfg(any(target_os = "linux", test))]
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
        #[cfg(target_os = "linux")]
        {
            timeout(Duration::from_secs(25), platform::load())
                .await
                .context(KEYRING_ERROR)?
        }
        #[cfg(any(windows, target_os = "macos"))]
        protected::load()
    }

    async fn save(&self, vault: &Vault) -> Result<()> {
        let record = zeroize::Zeroizing::new(serde_json::to_vec(vault)?);
        ensure!(
            record.len() <= MAX_RECORD,
            "The ChatGPT keyring record is full. Sign out unused accounts."
        );
        #[cfg(target_os = "linux")]
        {
            timeout(
                Duration::from_secs(25),
                platform::save(&record, vault.recovery),
            )
            .await
            .context(KEYRING_ERROR)?
        }
        #[cfg(any(windows, target_os = "macos"))]
        protected::save(&record)
    }
}
