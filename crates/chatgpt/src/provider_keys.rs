//! Protected credentials for non-ChatGPT providers. Bind each key to the
//! selected account and endpoint so a stale window cannot redirect it.
use super::*;
use zeroize::Zeroizing;

fn unavailable(_: anyhow::Error) -> anyhow::Error {
    anyhow::anyhow!("Cannot access the desktop credential manager. Unlock it and try again.")
}

async fn update(
    store: &impl Store,
    provider: &str,
    binding: &str,
    key: Option<Zeroizing<String>>,
) -> Result<()> {
    ensure!(
        matches!(provider, "Grok" | "AWS Bedrock" | "OpenAI-compatible"),
        "Choose a key-based provider."
    );
    let mut vault = store.load().await.map_err(unavailable)?;
    if let Some(mut value) = key {
        ensure!(
            !value.is_empty() && value.len() <= 8192 && value.bytes().all(|b| b.is_ascii_graphic()),
            "Enter a valid API key without spaces."
        );
        vault.provider_keys.insert(
            provider.to_owned(),
            store::ProviderKey {
                binding: binding.into(),
                secret: std::mem::take(&mut value),
            },
        );
    } else {
        if let Some(old) = vault.provider_keys.get(provider) {
            ensure!(
                old.binding == binding,
                "The credential changed in another window. Reopen settings."
            );
        }
        vault.provider_keys.remove(provider);
    }
    store.save(&vault).await.map_err(unavailable)?;
    let check = store.load().await.map_err(unavailable)?;
    let confirmed = match (
        vault.provider_keys.get(provider),
        check.provider_keys.get(provider),
    ) {
        (Some(a), Some(b)) => a.binding == b.binding && a.secret == b.secret,
        (None, None) => true,
        _ => false,
    };
    ensure!(confirmed, "Credential update could not be verified.");
    Ok(())
}

pub fn change(provider: &str, binding: &str, key: Option<Zeroizing<String>>) -> Result<()> {
    run(
        &AtomicBool::new(false),
        update(&Keyring, provider, binding, key),
    )
}

pub fn read(provider: &str, binding: &str, cancel: &AtomicBool) -> Result<Zeroizing<String>> {
    run(cancel, async {
        let mut vault = interruptible(cancel, Keyring.load())
            .await
            .map_err(unavailable)?;
        let mut key = vault
            .provider_keys
            .remove(provider)
            .filter(|v| v.binding == binding && !v.secret.is_empty())
            .context("The saved credential is missing or changed. Reconnect this provider.")?;
        Ok(Zeroizing::new(std::mem::take(&mut key.secret)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Missing;
    impl Store for Missing {
        async fn load(&self) -> Result<store::Vault> {
            anyhow::bail!("private detail")
        }
        async fn save(&self, _: &store::Vault) -> Result<()> {
            panic!("unavailable vault must not write")
        }
    }
    #[tokio::test]
    async fn missing_keyring_does_not_fall_back_or_report_secret_details() {
        let error = update(
            &Missing,
            "Grok",
            "binding",
            Some(Zeroizing::new("fixture".to_string())),
        )
        .await
        .unwrap_err();
        assert!(!format!("{error:#}").contains("private"));
    }

    struct Memory(std::cell::RefCell<store::Vault>);
    impl Store for Memory {
        async fn load(&self) -> Result<store::Vault> {
            Ok(serde_json::from_slice(&serde_json::to_vec(
                &*self.0.borrow(),
            )?)?)
        }
        async fn save(&self, vault: &store::Vault) -> Result<()> {
            *self.0.borrow_mut() = serde_json::from_slice(&serde_json::to_vec(vault)?)?;
            Ok(())
        }
    }
    #[tokio::test]
    async fn credential_replacement_and_disconnect_preserve_the_other_slots() -> Result<()> {
        let memory = Memory(std::cell::RefCell::new(store::Vault::empty()));
        let name = "Grok";
        update(&memory, name, "first", Some(Zeroizing::new("one".into()))).await?;
        update(
            &memory,
            "AWS Bedrock",
            "other",
            Some(Zeroizing::new("two".into())),
        )
        .await?;
        update(
            &memory,
            name,
            "replacement",
            Some(Zeroizing::new("three".into())),
        )
        .await?;
        assert!(update(&memory, name, "first", None).await.is_err());
        let vault = memory.load().await?;
        assert_eq!(vault.provider_keys[name].secret, "three");
        update(&memory, name, "replacement", None).await?;
        let remaining = memory.load().await?;
        assert!(!remaining.provider_keys.contains_key(name));
        assert_eq!(remaining.provider_keys["AWS Bedrock"].secret, "two");
        Ok(())
    }
}
