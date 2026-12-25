//! Talk to Secret Service directly. The Ubuntu 24.04 secret-tool CLI can
//! truncate long passwords on stdin even when the process exits successfully.
use super::{decode, Vault, KEYRING_ERROR};
use anyhow::{ensure, Result};
use secret_service::{EncryptionType, Item, SecretService};
use std::collections::HashMap;

fn attributes(recovery: bool) -> HashMap<&'static str, &'static str> {
    HashMap::from([
        ("application", "layerwork"),
        ("service", "chatgpt"),
        ("version", if recovery { "2" } else { "1" }),
    ])
}

// Never attach D-Bus errors or secret contents to diagnostics.
fn unavailable(_: secret_service::Error) -> anyhow::Error {
    anyhow::anyhow!(KEYRING_ERROR)
}

async fn find<'a>(service: &'a SecretService<'_>, recovery: bool) -> Result<Option<Item<'a>>> {
    let mut items = service
        .search_items(attributes(recovery))
        .await
        .map_err(unavailable)?;
    ensure!(
        items.unlocked.len() + items.locked.len() <= 1,
        "Multiple Layerwork ChatGPT entries match. Check your desktop keyring before connecting."
    );
    if let Some(item) = items.locked.pop() {
        item.unlock().await.map_err(unavailable)?;
        return Ok(Some(item));
    }
    Ok(items.unlocked.pop())
}

pub(super) async fn load() -> Result<Vault> {
    let service = SecretService::connect(EncryptionType::Dh)
        .await
        .map_err(unavailable)?;
    for recovery in [true, false] {
        if let Some(item) = find(&service, recovery).await? {
            let record = item.get_secret().await.map_err(unavailable)?;
            return decode(&record, recovery);
        }
    }
    Ok(Vault::empty())
}

pub(super) async fn save(record: &[u8], recovery: bool) -> Result<()> {
    let service = SecretService::connect(EncryptionType::Dh)
        .await
        .map_err(unavailable)?;
    const TYPE: &str = "text/plain; charset=utf8";
    if let Some(item) = find(&service, recovery).await? {
        item.set_secret(record, TYPE).await.map_err(unavailable)?;
    } else {
        let collection = service
            .get_default_collection()
            .await
            .map_err(unavailable)?;
        if collection.is_locked().await.map_err(unavailable)? {
            collection.unlock().await.map_err(unavailable)?;
        }
        let label = if recovery {
            "Layerwork ChatGPT accounts (reconnected)"
        } else {
            "Layerwork ChatGPT accounts"
        };
        collection
            .create_item(label, attributes(recovery), record, false, TYPE)
            .await
            .map_err(unavailable)?;
    }
    let item = find(&service, recovery)
        .await?
        .ok_or_else(|| anyhow::anyhow!(KEYRING_ERROR))?;
    ensure!(
        item.get_secret().await.map_err(unavailable)? == record,
        "The desktop keyring did not save the complete ChatGPT record. Sign in again."
    );
    Ok(())
}
