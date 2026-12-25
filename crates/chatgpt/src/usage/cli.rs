//! Resolve the optional CLI explicitly. Never launch a relative program from
//! an opened project or pass an npm batch script to a command interpreter.
use std::{
    env,
    path::{Path, PathBuf},
};

pub(super) fn find() -> Option<PathBuf> {
    let mut dirs = Vec::new();
    let mut add = |variable: &str, suffix: &str| {
        if let Some(root) = env::var_os(variable) {
            dirs.push(PathBuf::from(root).join(suffix));
        }
    };
    #[cfg(unix)]
    add("HOME", ".local/bin");
    #[cfg(windows)]
    {
        add("LOCALAPPDATA", "Programs/OpenAI/Codex/bin");
        add("USERPROFILE", ".local/bin");
        add("APPDATA", "npm");
    }
    if let Some(path) = env::var_os("PATH") {
        dirs.extend(env::split_paths(&path));
    }
    #[cfg(target_os = "macos")]
    dirs.extend([
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/Applications/Codex.app/Contents/Resources"),
    ]);
    dirs.iter().find_map(|dir| in_directory(dir))
}

fn in_directory(dir: &Path) -> Option<PathBuf> {
    if !dir.is_absolute() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let bin = dir.join("codex");
        let meta = bin.metadata().ok()?;
        (meta.is_file() && meta.permissions().mode() & 0o111 != 0).then_some(bin)
    }
    #[cfg(windows)]
    {
        let bin = dir.join("codex.exe");
        if bin.is_file() {
            return Some(bin);
        }
        // npm may install the native package nested or hoisted, or keep
        // the executable directly in the main package on older releases.
        let scope = dir.join("node_modules/@openai");
        let package = scope.join("codex");
        let (platform, triple) = if cfg!(target_arch = "aarch64") {
            ("codex-win32-arm64", "aarch64-pc-windows-msvc")
        } else {
            ("codex-win32-x64", "x86_64-pc-windows-msvc")
        };
        let packages = [
            package.join("node_modules/@openai").join(platform),
            scope.join(platform),
            package,
        ];
        packages.into_iter().find_map(|package| {
            let vendor = package.join("vendor").join(triple);
            [vendor.join("bin/codex.exe"), vendor.join("codex/codex.exe")]
                .into_iter()
                .find(|bin| bin.is_file())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn ignores_relative_paths_and_shell_wrappers() -> std::io::Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path().join("cli directory");
        fs::create_dir(&dir)?;
        fs::write(dir.join("codex.cmd"), b"")?;
        assert!(in_directory(Path::new(".")).is_none());
        assert!(in_directory(&dir).is_none());
        let bin = dir.join(if cfg!(windows) { "codex.exe" } else { "codex" });
        fs::write(&bin, b"")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert!(in_directory(&dir).is_none());
            fs::set_permissions(&bin, fs::Permissions::from_mode(0o700))?;
        }
        assert_eq!(in_directory(&dir), Some(bin));
        Ok(())
    }

    #[cfg(all(windows, target_arch = "x86_64"))]
    #[test]
    fn locates_native_binary_in_npm_installs() -> std::io::Result<()> {
        let root = tempfile::tempdir()?;
        let scope = root.path().join("node_modules/@openai");
        for suffix in [
            "codex/node_modules/@openai/codex-win32-x64/vendor/x86_64-pc-windows-msvc/bin",
            "codex-win32-x64/vendor/x86_64-pc-windows-msvc/codex",
            "codex/vendor/x86_64-pc-windows-msvc/codex",
        ] {
            let dir = scope.join(suffix);
            fs::create_dir_all(&dir)?;
            let bin = dir.join("codex.exe");
            fs::write(&bin, b"")?;
            assert_eq!(in_directory(root.path()).as_ref(), Some(&bin));
            fs::remove_file(bin)?;
        }
        Ok(())
    }
}
