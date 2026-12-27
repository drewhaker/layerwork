//! Discover local slicers. The desktop checks each environment override and
//! saved path before falling back to these conventional installations.
use super::Slicer;
use std::path::{Path, PathBuf};

/// Return a usable program name or a conventional installation path. Avoid
/// shell commands, registry writes and launching a process just to probe.
pub fn default_executable() -> PathBuf {
    detect(Slicer::BambuStudio)
}

pub(super) fn detect(slicer: Slicer) -> PathBuf {
    #[cfg(windows)]
    {
        let known = |key| {
            std::env::var_os(key)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
        };
        let system = ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"]
            .into_iter()
            .filter_map(known);
        let local = known("LOCALAPPDATA");
        let per_user = local
            .iter()
            .map(|p| p.join("Programs"))
            .chain(local.clone());
        if slicer.portable() {
            let (folder, exe) = match slicer {
                Slicer::OrcaSlicer => ("OrcaSlicer", "orca-slicer.exe"),
                Slicer::Cura => ("UltiMaker Cura", "UltiMaker-Cura.exe"),
                _ => ("Creality Print", "CrealityPrint.exe"),
            };
            return system
                .chain(per_user)
                .flat_map(|dir| {
                    let direct = dir.join(folder).join(exe);
                    let versions = std::fs::read_dir(dir)
                        .into_iter()
                        .flatten()
                        .flatten()
                        .map(|e| e.path())
                        .filter(move |p| {
                            p.file_name()
                                .is_some_and(|s| s.to_string_lossy().starts_with(folder))
                        })
                        .map(move |p| p.join(exe));
                    std::iter::once(direct).chain(versions)
                })
                .find(|path| layerwork_fs::is_plain_file(path))
                .unwrap_or_else(|| PathBuf::from(r"C:\Program Files").join(folder).join(exe));
        }
        if slicer == Slicer::PrusaSlicer {
            return system
                .chain(per_user)
                .map(|dir| {
                    dir.join("Prusa3D")
                        .join("PrusaSlicer")
                        .join("prusa-slicer.exe")
                })
                .find(|p| layerwork_fs::is_plain_file(p))
                .unwrap_or_else(|| {
                    PathBuf::from(r"C:\Program Files\Prusa3D\PrusaSlicer\prusa-slicer.exe")
                });
        }
        windows_installation(system.chain(per_user))
    }
    #[cfg(target_os = "macos")]
    {
        let user = std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Applications"));
        let roots = std::iter::once(PathBuf::from("/Applications")).chain(user);
        if slicer.portable() {
            let bundle = format!("{}.app", slicer.name());
            return roots
                .filter(|root| root.is_absolute())
                .find_map(|root| bundle_binary(&root.join(&bundle)))
                .unwrap_or_else(|| PathBuf::from("/Applications").join(bundle));
        }
        if slicer == Slicer::PrusaSlicer {
            return roots
                .filter(|p| p.is_absolute())
                .find_map(|r| bundle_binary(&r.join("PrusaSlicer.app")))
                .unwrap_or_else(|| {
                    PathBuf::from("/Applications/PrusaSlicer.app/Contents/MacOS/PrusaSlicer")
                });
        }
        mac_installation(roots)
    }
    #[cfg(target_os = "linux")]
    {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let data = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share")));
        let roots = data.into_iter().chain([PathBuf::from("/var/lib")]);
        linux_installation(std::env::split_paths(&path), roots, slicer)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        PathBuf::from(match slicer {
            Slicer::BambuStudio => "bambu-studio",
            Slicer::PrusaSlicer => "prusa-slicer",
            Slicer::OrcaSlicer => "orca-slicer",
            Slicer::Cura => "cura",
            Slicer::CrealityPrint => "CrealityPrint",
        })
    }
}

#[cfg(target_os = "linux")]
fn linux_installation(
    search: impl IntoIterator<Item = PathBuf>,
    data_roots: impl IntoIterator<Item = PathBuf>,
    slicer: Slicer,
) -> PathBuf {
    let (command, flatpak) = match slicer {
        Slicer::BambuStudio => ("bambu-studio", "com.bambulab.BambuStudio"),
        Slicer::PrusaSlicer => ("prusa-slicer", "com.prusa3d.PrusaSlicer"),
        Slicer::OrcaSlicer => ("orca-slicer", "io.github.softfever.OrcaSlicer"),
        Slicer::Cura => ("cura", "com.ultimaker.cura"),
        Slicer::CrealityPrint => ("CrealityPrint", "CrealityPrint"),
    };
    search
        .into_iter()
        .filter(|p| p.is_absolute())
        .map(|p| p.join(command))
        .chain(
            data_roots
                .into_iter()
                .filter(|p| p.is_absolute())
                .map(|dir| dir.join("flatpak/exports/bin").join(flatpak)),
        )
        .find(|p| runnable(p))
        .unwrap_or_else(|| PathBuf::from(command))
}

#[cfg(any(windows, test))]
fn windows_installation(roots: impl IntoIterator<Item = PathBuf>) -> PathBuf {
    let mut roots = roots.into_iter().filter(|p| p.is_absolute()).peekable();
    // If it isn't installed, fail with a conventional absolute path. Never
    // search the open project's working directory for a Windows executable.
    let fallback = roots
        .peek()
        .cloned()
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"))
        .join("Bambu Studio")
        .join("bambu-studio.exe");
    for root in roots {
        for dir in ["Bambu Studio", "BambuStudio"] {
            for exe in ["bambu-studio.exe", "BambuStudio.exe"] {
                let candidate = root.join(dir).join(exe);
                if layerwork_fs::is_plain_file(&candidate) {
                    return candidate;
                }
            }
        }
    }
    fallback
}

fn runnable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

#[cfg(any(target_os = "macos", test))]
fn bundle_binary(bundle: &Path) -> Option<PathBuf> {
    let contents = bundle.join("Contents");
    let bin = contents.join("MacOS");
    if ![bundle, &contents, &bin]
        .into_iter()
        .all(layerwork_fs::is_plain_dir)
    {
        return None;
    }
    [
        "BambuStudio",
        "bambu-studio",
        "Bambu Studio",
        "PrusaSlicer",
        "prusa-slicer",
        "OrcaSlicer",
        "orca-slicer",
        "UltiMaker-Cura",
        "UltiMaker Cura",
        "Cura",
        "CrealityPrint",
        "Creality Print",
    ]
    .into_iter()
    .map(|name| bin.join(name))
    .find(|p| layerwork_fs::is_plain_file(p) && runnable(p))
}

#[cfg(any(target_os = "macos", test))]
fn mac_installation(roots: impl IntoIterator<Item = PathBuf>) -> PathBuf {
    for root in roots.into_iter().filter(|p| p.is_absolute()) {
        for name in ["BambuStudio.app", "Bambu Studio.app"] {
            if let Some(binary) = bundle_binary(&root.join(name)) {
                return binary;
            }
        }
    }
    PathBuf::from("/Applications/BambuStudio.app/Contents/MacOS/BambuStudio")
}

/// Validate a *new* manual preference without starting a process. Do not
/// search the project folder or accept an invocation with extra arguments.
pub fn validate_executable(value: &Path) -> anyhow::Result<()> {
    let path = launch_path(value)?;
    if path.is_absolute() {
        anyhow::ensure!(
            runnable(&path),
            "Choose a slicer executable with permission to run"
        );
        return Ok(());
    }
    #[cfg(unix)]
    if path.file_name().is_some_and(|file| path == Path::new(file)) {
        let search = std::env::var_os("PATH").unwrap_or_default();
        if std::env::split_paths(&search)
            .filter(|dir| dir.is_absolute())
            .any(|dir| runnable(&dir.join(&path)))
        {
            return Ok(());
        }
    }
    anyhow::bail!("Choose the full path to the slicer or use automatic detection")
}

// A previous installation may have saved the historical Linux default.
pub(super) fn launch_path(executable: &Path) -> anyhow::Result<PathBuf> {
    #[cfg(any(target_os = "macos", windows))]
    if executable == Path::new("bambu-studio") {
        return Ok(default_executable());
    }
    #[cfg(target_os = "macos")]
    if executable
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("app"))
    {
        return bundle_binary(executable).ok_or_else(|| {
            anyhow::anyhow!("Choose a supported slicer app or the executable inside the app")
        });
    }
    #[cfg(windows)]
    anyhow::ensure!(
        executable
            .extension()
            .is_none_or(|s| s.eq_ignore_ascii_case("exe")),
        "Choose the slicer .exe file"
    );
    Ok(layerwork_fs::command_path(executable).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io};

    fn install(path: &Path) -> io::Result<()> {
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, b"fixture")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
        }
        Ok(())
    }

    #[test]
    fn prusa_bundle_uses_its_own_binary() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let bundle = tmp.path().join("PrusaSlicer.app");
        let binary = bundle.join("Contents/MacOS/PrusaSlicer");
        install(&binary)?;
        assert_eq!(bundle_binary(&bundle), Some(binary));
        Ok(())
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn prusa_discovery_ignores_bambu_and_prefers_path_over_flatpak() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let bin = tmp.path().join("bin");
        let data = tmp.path().join("User share");
        let search = || linux_installation([bin.clone()], [data.clone()], Slicer::PrusaSlicer);
        install(&bin.join("bambu-studio"))?;
        assert_eq!(search(), Path::new("prusa-slicer"));
        let flatpak = data.join("flatpak/exports/bin/com.prusa3d.PrusaSlicer");
        install(&flatpak)?;
        assert_eq!(search(), flatpak);
        let path = bin.join("prusa-slicer");
        install(&path)?;
        assert_eq!(search(), path);
        Ok(())
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_prefers_the_command_on_path_then_an_executable_flatpak_export() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let bin = tmp.path().join("bin");
        let data = tmp.path().join("User share");
        let command = bin.join("bambu-studio");
        let flatpak = data.join("flatpak/exports/bin/com.bambulab.BambuStudio");
        let search = || linux_installation([bin.clone()], [data.clone()], Slicer::BambuStudio);
        assert_eq!(search(), Path::new("bambu-studio"));
        fs::create_dir_all(flatpak.parent().unwrap())?;
        fs::write(&flatpak, b"no executable bit")?;
        assert_eq!(search(), Path::new("bambu-studio"));
        install(&flatpak)?;
        assert_eq!(search(), flatpak);
        install(&command)?;
        assert_eq!(search(), command);
        Ok(())
    }

    #[test]
    fn windows_prefers_system_studio_and_skips_missing_or_relative_candidates() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let system = tmp.path().join("Program Files");
        let user = tmp.path().join("User Programs");
        let search =
            || windows_installation([PathBuf::from("relative"), system.clone(), user.clone()]);
        let first = system.join("Bambu Studio/bambu-studio.exe");
        let second = user.join("BambuStudio/BambuStudio.exe");
        assert_eq!(search(), first);
        install(&second)?;
        assert_eq!(search(), second);
        install(&first)?;
        assert_eq!(search(), first);
        Ok(())
    }

    #[test]
    fn mac_finds_both_bundle_spellings_and_resolves_a_manually_located_bundle() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let system = tmp.path().join("Applications");
        let user = tmp.path().join("User Applications");
        let search = || mac_installation([system.clone(), user.clone()]);
        let first = system.join("BambuStudio.app/Contents/MacOS/BambuStudio");
        let second = user.join("Bambu Studio.app/Contents/MacOS/bambu-studio");
        install(&second)?;
        assert_eq!(search(), second);
        install(&first)?;
        assert_eq!(search(), first);
        let custom = tmp.path().join("My Studio.app");
        let binary = custom.join("Contents/MacOS/BambuStudio");
        install(&binary)?;
        assert_eq!(bundle_binary(&custom), Some(binary));
        Ok(())
    }

    #[test]
    fn explicitly_configured_executable_is_never_replaced_with_a_detected_candidate() {
        let custom = Path::new("My Studio/Releases/Studio tool.exe");
        assert_eq!(launch_path(custom).unwrap(), custom);
    }

    #[test]
    fn launch_preserves_one_literal_absolute_argument() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("Räck & clips (模型).3mf");
        fs::write(&path, b"fixture")?;
        let path = path.canonicalize()?;
        let executable = Path::new("Custom location/Studio tool.exe");
        let command = super::super::launch_command(executable, &path).unwrap();
        assert_eq!(command.get_program(), executable);
        let args = command.get_args().collect::<Vec<_>>();
        assert_eq!(args, [layerwork_fs::command_path(&path).as_os_str()]);
        assert!(Path::new(args[0]).is_absolute());
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn a_windows_script_cannot_start_a_command_shell() {
        for script in ["Studio.cmd", "Studio.BAT", "studio.ps1"] {
            assert!(launch_path(Path::new(script)).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_redirected_bundle_cannot_substitute_another_executable() -> io::Result<()> {
        let tmp = tempfile::tempdir()?;
        let custom = tmp.path().join("My Studio.app");
        let other = tmp.path().join("another program");
        install(&other.join("MacOS/BambuStudio"))?;
        fs::create_dir(&custom)?;
        std::os::unix::fs::symlink(other, custom.join("Contents"))?;
        assert!(bundle_binary(&custom).is_none());
        Ok(())
    }
}
