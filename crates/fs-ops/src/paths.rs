//! Persist a path locally without losing non-Unicode file names. The existing
//! Unix representation is preserved byte-for-byte. Windows uses UTF-8 when
//! possible and explicit tagged UTF-16 for unpaired surrogates. This is local
//! state. Portable backups rebuild paths on the destination computer.
use std::{
    ffi::OsString,
    io,
    path::{Path, PathBuf},
};

#[cfg(unix)]
pub fn encode_path(path: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    path.as_os_str().as_bytes().to_vec()
}

#[cfg(windows)]
const WIDE: &[u8] = b"\xffLW\x01";

#[cfg(windows)]
pub fn encode_path(path: &Path) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    if let Some(path) = path.to_str() {
        return path.as_bytes().to_vec();
    }
    let mut bytes = WIDE.to_vec();
    bytes.extend(path.as_os_str().encode_wide().flat_map(u16::to_le_bytes));
    bytes
}

pub fn decode_path(bytes: Vec<u8>) -> io::Result<PathBuf> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Invalid saved local path");
    #[cfg(windows)]
    if let Some(raw) = bytes.strip_prefix(WIDE) {
        use std::os::windows::ffi::OsStringExt;
        let (words, trailing) = raw.as_chunks::<2>();
        let words: Vec<u16> = words.iter().copied().map(u16::from_le_bytes).collect();
        let name = OsString::from_wide(&words);
        if !trailing.is_empty() || words.contains(&0) || name.to_str().is_some() {
            return Err(invalid());
        }
        return Ok(name.into());
    }
    if bytes.is_empty() || bytes.contains(&0) {
        return Err(invalid());
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        Ok(OsString::from_vec(bytes).into())
    }
    #[cfg(windows)]
    {
        Ok(String::from_utf8(bytes).map_err(|_| invalid())?.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_utf8_blobs_survive_reindexing_and_malformed_paths_are_rejected() {
        let name = "Räck/Prints/模型.3mf";
        let old = name.as_bytes().to_vec();
        assert_eq!(decode_path(old.clone()).unwrap(), Path::new(name));
        assert_eq!(encode_path(Path::new(name)), old);
        assert!(decode_path(vec![]).is_err());
        assert!(decode_path(b"one\0two".to_vec()).is_err());
    }

    #[test]
    fn distinct_native_filenames_do_not_collapse_to_replacement_characters() {
        #[cfg(unix)]
        let name = {
            use std::os::unix::ffi::OsStringExt;
            OsString::from_vec(b"part-\xff.3mf".to_vec())
        };
        #[cfg(windows)]
        let name = {
            use std::os::windows::ffi::OsStringExt;
            assert!(decode_path([WIDE, &[1]].concat()).is_err());
            assert!(decode_path([WIDE, &[0x61, 0]].concat()).is_err());
            assert!(decode_path(vec![0xfe]).is_err());
            OsString::from_wide(&[0x61, 0xd800, 0x62])
        };
        let path = Path::new(&name);
        let encoded = encode_path(path);
        assert_ne!(encoded, path.to_string_lossy().as_bytes());
        assert_eq!(decode_path(encoded).unwrap(), path);
    }
}
