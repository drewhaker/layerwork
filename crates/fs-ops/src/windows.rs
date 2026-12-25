use super::*;
use std::{
    os::windows::{ffi::OsStrExt, io::AsRawHandle},
    path::{Component, PathBuf, Prefix},
};
use windows_sys::Win32::Storage::FileSystem::{
    FileIdInfo, GetFileInformationByHandleEx, MoveFileExW, FILE_ID_INFO, MOVEFILE_WRITE_THROUGH,
};

fn wide(path: &Path) -> io::Result<Vec<u16>> {
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    if name.to_str().is_some_and(|s| !valid_windows_filename(s)) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let absolute = std::path::absolute(path)?;
    let mut path: Vec<u16> = absolute.as_os_str().encode_wide().collect();
    if path.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    path.push(0);
    Ok(path)
}

pub(super) fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    let source = wide(from)?;
    let destination = wide(to)?;
    // SAFETY: Both NUL-terminated native paths outlive the system call.
    // Deliberately omit REPLACE_EXISTING and COPY_ALLOWED. Publication is
    // one move within a volume or an error, even if a competitor just won.
    if unsafe {
        MoveFileExW(
            source.as_ptr(),
            destination.as_ptr(),
            MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

pub(super) fn identity(file: &File) -> io::Result<(u64, [u8; 16])> {
    let mut info = FILE_ID_INFO::default();
    // SAFETY: The borrowed handle stays open, and info is the exact output
    // buffer for FileIdInfo. Keep the full identifier on ReFS as well as NTFS.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            (&raw mut info).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.FileId.Identifier == [0; 16] {
        return Err(io::ErrorKind::Unsupported.into());
    }
    Ok((info.VolumeSerialNumber, info.FileId.Identifier))
}

pub(super) fn command_path(path: &Path) -> Cow<'_, Path> {
    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return Cow::Borrowed(path);
    };
    let mut normal = match prefix.kind() {
        Prefix::VerbatimDisk(letter) => PathBuf::from(format!("{}:\\", char::from(letter))),
        Prefix::VerbatimUNC(server, share) => {
            let mut root = std::ffi::OsString::from(r"\\");
            root.push(server);
            root.push("\\");
            root.push(share);
            PathBuf::from(root)
        }
        _ => return Cow::Borrowed(path),
    };
    for part in components {
        match part {
            Component::RootDir => {}
            Component::Normal(name) if name.to_str().is_some_and(valid_windows_filename) => {
                normal.push(name)
            }
            _ => return Cow::Borrowed(path),
        }
    }
    Cow::Owned(normal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_program_paths_preserve_shares_and_unusual_verbatim_names() {
        for (source, expected) in [
            (r"\\?\C:\User area\私\Pin", r"C:\User area\私\Pin"),
            (r"\\?\UNC\host\share\One", r"\\host\share\One"),
            (r"\\?\C:\Odd.", r"\\?\C:\Odd."),
            (r"\\.\PhysicalDrive0", r"\\.\PhysicalDrive0"),
        ] {
            assert_eq!(
                command_path(Path::new(source)).as_ref(),
                Path::new(expected)
            );
        }
    }
}
