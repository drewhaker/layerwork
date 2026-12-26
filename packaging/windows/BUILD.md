# Windows x64 packaging

Use Python 3.10 or newer and [NSIS 3](https://nsis.sourceforge.io/Docs/Chapter3.html). Put `makensis` on PATH or install NSIS under the usual Windows Program Files directory. The build also works from Linux with the NSIS compiler and prebuilt Windows binaries.

Create a dedicated staging directory, such as `stage`. Put the Windows x64 `layerwork.exe` there. For STEP support, put `layerwork-step.exe` and its x64 runtime DLLs beside it. Copy the corresponding third-party license files into `stage/licenses/`, preserving package subdirectories. The builder also includes the repository license, any top-level notice, font and icon licenses, and the dependency list.

```powershell
python packaging/windows/build.py --input stage --version 0.20.0 --output-dir dist
```

The resulting `dist/Layerwork-0.20.0-windows-x86_64-setup.exe` is **unsigned**. No signing certificate is included. NSIS uses a 32-bit setup launcher for the 64-bit application.

Setup installs for the current user under `%LOCALAPPDATA%\Programs\Layerwork`. It adds a Start menu shortcut and an Installed Apps entry. Install Git for Windows to create and edit projects. Close Layerwork before upgrading. Setup invokes the previous release’s registered uninstall routine from the fixed application folder. Removal targets the packaged files and empty folders. It leaves projects, the library, desktop files and unrelated content alone.

## Test on a disposable Windows runner

Use a fresh 64-bit Windows CI account with PowerShell 7.2+, Git on PATH and `CI=true`. The test refuses an existing installation. Run it from the checkout so the STEP fixture is available.

```powershell
pwsh -File packaging/windows/smoke.ps1 -Installer dist/Layerwork-0.20.0-windows-x86_64-setup.exe -Version 0.20.0 -RequireStep
```

The test installs silently, checks registration and the shortcut target, creates a project in a temporary profile, upgrades, exports a 3MF, checks STEP import if supplied, uninstalls and verifies data retention. Omit `-RequireStep` for a build without the optional helper. Pass `-PreviousInstaller` to start from an earlier Windows package. With one installer, the test reinstalls it to exercise the upgrade path.
