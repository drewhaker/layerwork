use super::*;

fn fixture() -> Vault {
    serde_json::from_value(serde_json::json!({
        "host": "urn:uuid:67eae324-9ac1-400f-92d3-cb4ae30104b7",
        "entries": [{
            "id":"profile",
            "client_id":"registration",
            "subject":"test",
            "email":"maker@example.invalid",
            "session":{
                "access":"a".repeat(16384), "refresh":"r".repeat(9000),
                "expires_at":4102444800_u64, "scope":"resource.invoke chatgpt.tokens.use.direct",
                "nonce":"fixture"
            }
        }],
        "welcomed":true
    }))
    .unwrap()
}

#[test]
fn intact_legacy_profiles_stay_in_the_original_slot() -> Result<()> {
    let bytes = serde_json::to_vec(&fixture())?;
    let vault = decode(&bytes, false)?;
    assert!(!vault.recovery && vault.welcomed);
    assert_eq!(vault.entries[0].id, "profile");
    assert_eq!(serde_json::to_vec(&vault)?, bytes);
    Ok(())
}

#[test]
fn never_use_partial_credentials_or_treat_a_recovery_error_as_a_new_profile() -> Result<()> {
    let bytes = serde_json::to_vec(&fixture())?;
    for invalid in [&bytes[..8192], b"", b"null", b"bad private data"] {
        let vault = decode(invalid, false)?;
        assert!(vault.recovery && vault.entries.is_empty() && !vault.welcomed);
        assert!(!String::from_utf8(serde_json::to_vec(&vault)?)?.contains("recovery"));
        assert!(decode(invalid, true).is_err_and(|e| !e.to_string().contains("private data")));
    }
    assert!(decode(&vec![b'a'; MAX_RECORD + 1], false).is_err());
    Ok(())
}

#[cfg(target_os = "linux")]
#[tokio::test]
#[ignore = "run scripts/check-keyring.sh with a disposable D-Bus session"]
async fn isolated_secret_service() -> Result<()> {
    // Never run this against an interactive user's Secret Service.
    let base = env::var("LAYERWORK_ISOLATED_KEYRING")?;
    ensure!(env::var("HOME")? == format!("{base}/home"));
    ensure!(env::var("XDG_RUNTIME_DIR")? == format!("{base}/run"));
    ensure!(env::var("DBUS_SESSION_BUS_ADDRESS")?.starts_with("unix:"));
    let first = Keyring.load().await?;
    ensure!(first.entries.is_empty() && !first.recovery);
    let mut vault = fixture();
    // Check the exact attribute schema created by the previous CLI.
    let mut child = std::process::Command::new("/usr/bin/secret-tool")
        .args([
            "store",
            "--label=Layerwork ChatGPT accounts",
            "application",
            "layerwork",
            "service",
            "chatgpt",
            "version",
            "1",
        ])
        .stdin(std::process::Stdio::piped())
        .spawn()?;
    serde_json::to_writer(child.stdin.take().unwrap(), &first)?;
    ensure!(child.wait()?.success());
    ensure!(Keyring.load().await?.host == first.host);
    let bytes = serde_json::to_vec(&vault)?;
    ensure!(bytes.len() > 8192);
    Keyring.save(&vault).await?;
    let mut restored = Keyring.load().await?;
    ensure!(serde_json::to_vec(&restored)? == bytes);
    restored.entries[0].session = None;
    Keyring.save(&restored).await?;
    let signed_out = Keyring.load().await?;
    ensure!(signed_out.entries[0].session.is_none());
    ensure!(signed_out.entries[0].client_id == "registration");

    // Reproduce the data left by secret-tool on Ubuntu 24.04.
    let damaged = &bytes[..8192];
    linux::save(damaged, false).await?;
    let mut next = Keyring.load().await?;
    ensure!(next.entries.is_empty() && next.recovery);
    next.entries.append(&mut vault.entries);
    next.selected = Some("profile".into());
    next.entries[0].model = Some(crate::Model {
        slug: "fixture".into(),
        display_name: "Sandbox".into(),
    });
    Keyring.save(&next).await?;
    let reopened = Keyring.load().await?;
    ensure!(reopened.recovery && serde_json::to_vec(&reopened)? == serde_json::to_vec(&next)?);
    let account = reopened.account(0, false);
    ensure!(account.selected && account.plan_enabled);
    ensure!(account.model.is_some_and(|model| model.slug == "fixture"));
    let original = std::process::Command::new("/usr/bin/secret-tool")
        .args([
            "lookup",
            "application",
            "layerwork",
            "service",
            "chatgpt",
            "version",
            "1",
        ])
        .output()?;
    ensure!(original.status.success() && original.stdout == damaged);
    Ok(())
}
