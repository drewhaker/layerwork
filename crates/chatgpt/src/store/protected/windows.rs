//! DPAPI with the default current-user scope covers the complete record,
//! including installation ID, account metadata and rotating OAuth tokens.
use super::{Protector, KEYRING_ERROR};
use anyhow::{ensure, Context, Result};
use std::{
    env,
    path::{Component, PathBuf, Prefix},
    ptr::{null, null_mut},
    slice,
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    },
};
use zeroize::{Zeroize, Zeroizing};

pub(super) fn root() -> Result<PathBuf> {
    // Keep the protected record in the local profile, never in a project,
    // network share, or roaming app data directory.
    let path = PathBuf::from(env::var_os("LOCALAPPDATA").context(KEYRING_ERROR)?);
    ensure!(
        matches!(path.components().next(), Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))),
        KEYRING_ERROR
    );
    Ok(path)
}

pub(super) struct Dpapi;

pub(super) fn protector(_create: bool) -> Result<Dpapi> {
    Ok(Dpapi)
}

impl Protector for Dpapi {
    fn seal(&self, record: &[u8]) -> Result<Vec<u8>> {
        transform(record, true)
    }

    fn open(&self, sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        transform(sealed, false).map(Zeroizing::new)
    }
}

fn transform(bytes: &[u8], protect: bool) -> Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into()?,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: DPAPI reads the input for this call only. The reserved,
    // optional entropy, description and prompt pointers are all null.
    let success = unsafe {
        if protect {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    ensure!(success != 0 && !output.pbData.is_null(), KEYRING_ERROR);
    // SAFETY: On success DPAPI grants ownership of cbData bytes. Clear its
    // allocation before releasing it with LocalFree, including on decrypt.
    unsafe {
        let owned = slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let result = owned.to_vec();
        owned.zeroize();
        LocalFree(output.pbData.cast());
        Ok(result)
    }
}
