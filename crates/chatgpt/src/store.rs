//! One protected record holds separate profiles and a stable installation ID.
//! Only the process lock lives on disk. Neither command arguments nor error
//! reports contain credentials, callback codes or model inputs.
use crate::Account;
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    env,
    fs::{self, File, OpenOptions},
    os::unix::fs::OpenOptionsExt,
    path::PathBuf,
    process::Stdio,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
    time::timeout,
};
use uuid::Uuid;

const ATTRIBUTES: &[&str] = &[
    "application",
    "layerwork",
    "service",
    "chatgpt",
    "version",
    "1",
];
const KEYRING_ERROR: &str =
    "Unlock the desktop keyring or start a Secret Service session and retry.";
const MAX_RECORD: usize = 1024 * 1024;

#[derive(Serialize, Deserialize)]
pub struct Vault {
    pub host: String,
    pub entries: Vec<Registration>,
    pub welcomed: bool,
}

impl Vault {
    pub fn empty() -> Self {
        Self {
            host: Uuid::new_v4().urn().to_string(),
            entries: vec![],
            welcomed: false,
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

async fn keyring(program: &str, record: Option<&[u8]>) -> Result<Option<Vec<u8>>> {
    let mut cmd = Command::new(program);
    if record.is_some() {
        cmd.args(["store", "--label=Layerwork ChatGPT accounts"]);
    } else {
        cmd.arg("lookup");
    }
    let mut child = cmd
        .args(ATTRIBUTES)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .context("Install libsecret-tools for ChatGPT sign-in")?;
    let mut input = child.stdin.take().context(KEYRING_ERROR)?;
    let mut output = child
        .stdout
        .take()
        .context(KEYRING_ERROR)?
        .take(MAX_RECORD as u64 + 1);
    let mut errors = child.stderr.take().context(KEYRING_ERROR)?.take(4096);
    let mut bytes = vec![];
    let mut diagnostics = vec![];
    let send = async move {
        if let Some(data) = record {
            input.write_all(data).await?;
        }
        input.shutdown().await
    };
    let (_, _, _, status) = tokio::try_join!(
        send,
        output.read_to_end(&mut bytes),
        errors.read_to_end(&mut diagnostics),
        child.wait()
    )
    .context(KEYRING_ERROR)?;
    if record.is_none() && status.code() == Some(1) && diagnostics.is_empty() && bytes.is_empty() {
        return Ok(None);
    }
    ensure!(status.success() && bytes.len() <= MAX_RECORD, KEYRING_ERROR);
    Ok(Some(bytes))
}

impl Store for Keyring {
    async fn load(&self) -> Result<Vault> {
        let bytes = timeout(
            Duration::from_secs(25),
            keyring("/usr/bin/secret-tool", None),
        )
        .await
        .context(KEYRING_ERROR)??;
        match bytes {
            None => Ok(Vault::empty()),
            Some(bytes) => serde_json::from_slice(&bytes).map_err(|_| {
                anyhow::anyhow!(
                    "The Layerwork keyring record is unreadable. Check the saved keyring entry."
                )
            }),
        }
    }
    async fn save(&self, vault: &Vault) -> Result<()> {
        let record = serde_json::to_vec(vault)?;
        if record.len() >= MAX_RECORD {
            bail!("The ChatGPT keyring record is full. Sign out unused accounts.");
        }
        timeout(
            Duration::from_secs(25),
            keyring("/usr/bin/secret-tool", Some(&record)),
        )
        .await
        .context(KEYRING_ERROR)??;
        Ok(())
    }
}
