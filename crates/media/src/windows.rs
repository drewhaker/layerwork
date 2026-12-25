//! Guard Windows paths before asking the OS for metadata. A DOS device
//! remains special even when it has a regular-looking filename extension.

fn reserved(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    name.contains(':') // NTFS alternate stream
        || matches!(stem.as_str(), "AUX" | "CON" | "CONIN$" | "CONOUT$" | "NUL" | "PRN")
        || stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT")).is_some_and(|n| {
            matches!(n, "¹" | "²" | "³") || (n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
        })
}

#[cfg(windows)]
pub(super) fn check_path(path: &std::path::Path) -> anyhow::Result<()> {
    use std::path::{Component, Prefix};
    let local = path.components().all(|part| match part {
        Component::Prefix(prefix) => {
            matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        }
        Component::Normal(name) => !reserved(&name.to_string_lossy()),
        _ => true,
    });
    anyhow::ensure!(local, "Choose a local image on this computer");
    Ok(())
}

#[cfg(windows)]
pub(super) fn check_attributes(meta: &std::fs::Metadata) -> anyhow::Result<()> {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
    anyhow::ensure!(
        meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "Choose a regular local file"
    );
    Ok(())
}

#[cfg(windows)]
pub(super) fn configure(options: &mut std::fs::OpenOptions) {
    use std::os::windows::fs::OpenOptionsExt;
    // Open the final reparse point itself so the handle check can reject it.
    // Also prevent server impersonation if a named pipe is substituted.
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const SECURITY_ANONYMOUS: u32 = 0;
    options
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .security_qos_flags(SECURITY_ANONYMOUS);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserved_devices_and_alternate_streams_are_not_local_image_names() {
        for name in [
            "NUL",
            "con.JPG",
            "conout$",
            "com1.png",
            "aux .jpg",
            "lpT².webp",
            "photo:stream",
        ] {
            assert!(reserved(name), "{name}");
        }
        for name in ["photo.webp", "comet.png", "立体.jpg", "LPT12.png"] {
            assert!(!reserved(name), "{name}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn device_and_unc_prefixes_are_rejected_before_any_lookup() {
        use std::path::Path;
        for path in [
            r"\\server\share\photo.jpg",
            r"\\?\UNC\server\share\photo.jpg",
            r"\\.\pipe\photo",
            r"C:\images\nul.jpg",
        ] {
            assert!(check_path(Path::new(path)).is_err());
        }
        for path in [
            r"C:\images\photo.jpg",
            r"\\?\C:\images\photo.jpg",
            r"images\photo.jpg",
        ] {
            assert!(check_path(Path::new(path)).is_ok());
        }
    }
}
