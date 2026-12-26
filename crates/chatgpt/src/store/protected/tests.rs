use super::{envelope::Envelope, *};
use crate::store::lock_in;
use std::cell::Cell;

// Only a temporary directory and synthetic material. In particular, never
// request the user's default Keychain or active ChatGPT profile in tests.
fn key(_create: bool) -> Result<Envelope> {
    Envelope::new(&[19; 32])
}

fn record() -> Result<Vec<u8>> {
    Ok(serde_json::to_vec(&serde_json::json!({
        "host": "urn:uuid:local-fixture",
        "entries": [{
            "id":"synthetic", "client_id":"client", "subject":null, "email":"private@example.invalid",
            "model": { "slug":"fixture", "display_name":"Sandbox" },
            "session": {
                "access":"private-access".repeat(2048), "refresh":"private-refresh".repeat(2048),
                "expires_at":4102444800_u64, "scope":"resource.invoke chatgpt.tokens.use.direct",
                "nonce":"synthetic"
            }
        }],
        "welcomed": true,
        "selected": "synthetic"
    }))?)
}

fn lifecycle<P: Protector>(provider: impl Fn(bool) -> Result<P>) -> Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = prepare(temp.path())?;
    let path = dir.join(RECORD);
    let lock = lock_in(&dir)?;
    assert!(lock_in(&dir).is_err());
    assert!(load_from(&path, |_create| -> Result<P> {
        panic!("lookup before first save")
    })?
    .entries
    .is_empty());
    let bytes = record()?;
    assert!(bytes.len() > 25 * 1024);
    save_to(&path, &bytes, &provider)?;
    let sealed = fs::read(&path)?;
    assert!(!sealed.windows(7).any(|s| s == b"private"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(dir.metadata()?.mode() & 0o777, 0o700);
        assert_eq!(path.metadata()?.mode() & 0o777, 0o600);
    }
    drop(lock);

    let _lock = lock_in(&dir)?;
    let mut restored = load_from(&path, &provider)?;
    assert!(
        serde_json::to_value(&restored)? == serde_json::from_slice::<serde_json::Value>(&bytes)?
    );
    let account = restored.account(0, false);
    assert!(account.selected && account.plan_enabled);
    assert!(account.model.is_some_and(|model| model.slug == "fixture"));
    restored.entries[0].session = None;
    save_to(&path, &serde_json::to_vec(&restored)?, &provider)?;
    let signed_out = load_from(&path, &provider)?;
    assert!(!signed_out.account(0, false).signed_in);
    assert_eq!(signed_out.entries[0].client_id, "client");
    let mut damaged = fs::read(&path)?;
    damaged.truncate(damaged.len() / 2);
    fs::write(&path, &damaged)?;
    assert!(load_from(&path, &provider).is_err());
    assert!(save_to(&path, &bytes, &provider).is_err());
    assert!(fs::read(path)? == damaged);
    Ok(())
}

#[test]
fn large_record_lock_restore_and_sign_out() -> Result<()> {
    lifecycle(key)
}

#[cfg(windows)]
#[test]
fn current_user_dpapi_roundtrip() -> Result<()> {
    lifecycle(windows::protector)
}

#[test]
fn missing_or_replaced_key_never_overwrites_existing_accounts() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = prepare(temp.path())?.join(RECORD);
    let bytes = record()?;
    let created = Cell::new(false);
    save_to(&path, &bytes, |create| {
        if create {
            assert!(!created.replace(true));
        }
        key(create)
    })?;
    assert!(created.get());
    let original = fs::read(&path)?;
    let update = serde_json::to_vec(&Vault::empty())?;
    let missing = |create: bool| -> Result<Envelope> {
        assert!(!create);
        Err(anyhow!(KEYRING_ERROR))
    };
    assert!(load_from(&path, missing).is_err());
    assert!(save_to(&path, &update, missing).is_err());
    assert!(save_to(&path, &update, |_| Envelope::new(&[20; 32])).is_err());
    assert!(fs::read(&path)? == original);

    // Lose access only when re-opening the newly staged data.
    let read = Cell::new(false);
    assert!(save_to(&path, &update, |create| {
        assert!(!create);
        if read.replace(true) {
            missing(create)
        } else {
            key(create)
        }
    })
    .is_err());
    assert!(fs::read(&path)? == original);
    assert_eq!(fs::read_dir(path.parent().unwrap())?.count(), 1);
    assert!(load_from(&path, key)?.account(0, false).signed_in);
    Ok(())
}

#[test]
fn intervening_writes_survive_verification() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = prepare(temp.path())?.join(RECORD);
    let bytes = record()?;
    let replacement = key(false)?.seal(&serde_json::to_vec(&Vault::empty())?)?;
    for existing in [false, true] {
        if existing {
            save_to(&path, &bytes, key)?;
        }
        let read = Cell::new(false);
        assert!(save_to(&path, &bytes, |create| {
            if read.replace(true) {
                fs::write(&path, &replacement)?;
            }
            key(create)
        })
        .is_err());
        assert!(fs::read(&path)? == replacement);
    }
    Ok(())
}

#[test]
fn refuses_invalid_oversized_or_modified_data_without_falling_back_to_plaintext() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = prepare(temp.path())?.join(RECORD);
    let bytes = record()?;
    let mut modified = key(false)?.seal(&bytes)?;
    assert!(modified != key(false)?.seal(&bytes)?);
    modified[0] ^= 1;
    let bad_record = key(false)?.seal(b"private invalid data")?;
    for bad in [
        modified,
        bad_record,
        bytes.clone(),
        vec![],
        vec![42; MAX_SEALED + 1],
    ] {
        fs::write(&path, &bad)?;
        assert!(load_from(&path, key).is_err_and(|e| !format!("{e:#}").contains("private")));
        assert!(save_to(&path, &bytes, key).is_err());
        assert!(fs::read(&path)? == bad);
    }
    fs::remove_file(&path)?;
    assert!(save_to(&path, &vec![0; MAX_RECORD + 1], key).is_err());
    assert!(!path.exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn rejects_symlinks_in_account_storage() -> Result<()> {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir()?;
    let other = tempfile::tempdir()?;
    let redirected = temp.path().join("Layerwork");
    symlink(other.path(), &redirected)?;
    assert!(prepare(temp.path()).is_err());
    fs::remove_file(&redirected)?;
    let path = prepare(temp.path())?.join(RECORD);
    let existing = other.path().join(RECORD);
    fs::write(&existing, b"unrelated")?;
    symlink(&existing, &path)?;
    assert!(load_from(&path, key).is_err());
    assert!(save_to(&path, &record()?, key).is_err());
    assert_eq!(fs::read(existing)?, b"unrelated");
    Ok(())
}

#[cfg(unix)]
#[test]
fn session_lock_releases_with_duplicate_descriptor_open() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let lock = lock_in(temp.path())?;
    let duplicate = lock.0.try_clone()?;
    assert!(lock_in(temp.path()).is_err());
    drop(lock);
    let next = lock_in(temp.path())?;
    drop(next);
    drop(duplicate);
    Ok(())
}
