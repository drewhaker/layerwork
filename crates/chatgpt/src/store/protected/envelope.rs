//! The macOS keychain holds only a random AES key. A full multi-account
//! record can be much larger than a generic password.
use super::{Protector, KEYRING_ERROR};
use anyhow::{anyhow, Context, Result};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
use zeroize::Zeroizing;

const DOMAIN: &[u8] = b"Layerwork ChatGPT accounts v1";

pub(super) struct Envelope(LessSafeKey);

impl Envelope {
    pub(super) fn new(key: &[u8]) -> Result<Self> {
        let key = UnboundKey::new(&AES_256_GCM, key).map_err(|_| anyhow!(KEYRING_ERROR))?;
        Ok(Self(LessSafeKey::new(key)))
    }
}

impl Protector for Envelope {
    fn seal(&self, record: &[u8]) -> Result<Vec<u8>> {
        let mut nonce = [0; NONCE_LEN];
        getrandom::fill(&mut nonce).map_err(|_| anyhow!(KEYRING_ERROR))?;
        let mut body = Zeroizing::new(Vec::with_capacity(record.len() + AES_256_GCM.tag_len()));
        body.extend_from_slice(record);
        self.0
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(DOMAIN),
                &mut *body,
            )
            .map_err(|_| anyhow!(KEYRING_ERROR))?;
        Ok([nonce.as_slice(), &body].concat())
    }

    fn open(&self, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        let (nonce, body) = sealed.split_at_checked(NONCE_LEN).context(KEYRING_ERROR)?;
        let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| anyhow!(KEYRING_ERROR))?;
        let mut body = Zeroizing::new(body.to_vec());
        let len = self
            .0
            .open_in_place(nonce, Aad::from(DOMAIN), &mut body)
            .map_err(|_| anyhow!(KEYRING_ERROR))?
            .len();
        body.truncate(len);
        Ok(body)
    }
}
