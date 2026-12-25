use super::{envelope::Envelope, KEYRING_ERROR};
use anyhow::{anyhow, Context, Result};
use security_framework::os::macos::keychain::SecKeychain;
use security_framework_sys::base::errSecItemNotFound;
use std::{env, path::PathBuf};
use zeroize::Zeroizing;

const SERVICE: &str = "Layerwork ChatGPT accounts";
const ACCOUNT: &str = "session-v1";

pub(super) fn root() -> Result<PathBuf> {
    let home = env::var_os("HOME").context(KEYRING_ERROR)?;
    Ok(PathBuf::from(home).join("Library/Application Support"))
}

pub(super) fn protector(create: bool) -> Result<Envelope> {
    from_keychain(&SecKeychain::default()?, create)
}

fn from_keychain(keychain: &SecKeychain, create: bool) -> Result<Envelope> {
    match keychain.find_generic_password(SERVICE, ACCOUNT) {
        Ok((key, _)) => Envelope::new(&key),
        Err(err) if create && err.code() == errSecItemNotFound => {
            let mut key = Zeroizing::new([0_u8; 32]);
            getrandom::fill(&mut *key).map_err(|_| anyhow!(KEYRING_ERROR))?;
            // Add only. A locked item, denied prompt or competing install must
            // never trigger replacement of a key protecting existing accounts.
            keychain.add_generic_password(SERVICE, ACCOUNT, &*key)?;
            Envelope::new(&*key)
        }
        Err(_) => Err(anyhow!(KEYRING_ERROR)),
    }
}
