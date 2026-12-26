# Build and release Layerwork

**Under construction.** Only Ubuntu 24.04 on x86-64 has been tested on a desktop. Windows and macOS need hands-on testing. For installation, see the [installation guide](../installation.md) or [Homebrew instructions](homebrew.md).

## Packages and checks

| Target | Download | What the packaging job verifies |
| --- | --- | --- |
| Ubuntu 24.04 x86-64 | `layerwork_0.21.0_amd64.deb` | Native launcher, STEP import, offline installation, recovery, exports and data retention after uninstall |
| Apple Silicon, macOS 15 or newer | `Layerwork-0.21.0-macos-arm64.dmg` and `.tar.gz` | Launchable bundle structure, bundled libraries, ad hoc signatures, app CLI, STEP and exports from the archives |
| Windows x64 | `Layerwork-0.21.0-windows-x86_64-setup.exe` | User installation, Start shortcut, installed CLI, STEP, exports, reinstall and removal with data retained |
| Homebrew on Linux x64 and macOS 15 arm64 | Two `.bottle.tar.gz` files | Install the exact commit through a disposable tap, check launcher assets, import a STEP assembly and reopen its checkpoint |

The Windows installer uses the current user's profile. Install Git for Windows first. macOS needs Git, available from the Xcode command line tools. The app does not ship Bambu Studio. Webcam capture and video frame selection require Linux. Live ChatGPT verification and a physical phone trial are separate [manual checks](testing.md).

## Recommended release process

| GitHub event | Work performed |
| --- | --- |
| Push to any branch, including `main` | [Scan for secrets](https://github.com/drewhaker/layerwork/actions/workflows/secrets.yml) in Git history. No application builds. |
| Pull request against any branch | [Verify Layerwork](https://github.com/drewhaker/layerwork/actions/workflows/ci.yml) on Ubuntu, macOS and Windows. Run secret, hook, packaging script and source checks with read-only permissions. No package uploads or releases. |
| Run **Verify Layerwork** manually on `main` | Check the three platforms on demand with `gh workflow run ci.yml --ref main`. This branch run creates no packages or releases. |
| Push an annotated `X.Y.Z` tag on a commit from `main` | [Draft Layerwork release](https://github.com/drewhaker/layerwork/actions/workflows/release.yml) runs those checks and builds and tests the native packages and both Homebrew bottles for that tag. |

1. **Review the change.** Use small commits and a pull request. [Enable the staged secret check](secrets.md) in every clone. Protect `main`, restrict numeric tag creation to maintainers and require review for workflow changes. Keep credentials out of build jobs.
2. **Prepare one commit.** Match the app manifest, lockfile, formula tag, package examples and the newest [changelog](../CHANGELOG.md) entry. Keep the release heading in the form `## 0.21.0 · 2026-12-26`. Run `python3 scripts/update-licenses.py` and review new dependencies and licenses. Verify the guide and upgrade from the prior package.
3. **Check the pull request.** Wait for the three platform checks to pass before merging. After merging, confirm the secret scan on the target commit passed.
4. **Tag the tested commit.** Use a clean, up-to-date `main` checkout. For example, use `git tag -a 0.21.0 -m "Layerwork 0.21.0"` and `git push origin refs/tags/0.21.0` for version 0.21.0. Keep existing tags fixed. If a build needs a code change after tagging, choose a new patch version.
5. **Inspect the draft.** The tag run checks the release metadata before building. It collects five groups of artifacts from that same run, checks both Homebrew hashes and revisions, then prepares six files and `SHA256SUMS`. Only the final job can create the draft. Windows caches vcpkg binaries, so a cold STEP build takes longer. For a transient failure, rerun the failed jobs from the tag run in Actions. An existing release is never replaced.
6. **Test before publishing.** Download all six packages and run `sha256sum -c SHA256SUMS` on Linux or `shasum -a 256 -c SHA256SUMS` on macOS. On Windows compare `Get-FileHash -Algorithm SHA256 .\Layerwork-0.21.0-windows-x86_64-setup.exe` with its line in the manifest. Try installation, a restart, the [first-part walkthrough](../quickstart.md), upgrade, import, browser sign-in, Studio handoff and uninstall on actual desktops. Publish manually once the checks and notices are satisfactory.

Dependabot checks Cargo and GitHub Actions on Mondays. It groups minor and patch updates by ecosystem and proposes major updates separately. Review dependency changes before merging. When Rust packages change, refresh the license inventory with `python3 scripts/update-licenses.py` and commit any resulting changes with the update.

Before wider distribution, sign the Windows app and installer with Authenticode. On macOS, sign nested code and the app with Developer ID, notarize and staple the distribution. Perform signing on a protected release runner, then test and checksum the final signed files. Checksums alone cannot authenticate the publisher.

The [dedicated Homebrew tap](https://github.com/drewhaker/homebrew-layerwork) publishes the formula through GitHub Actions. Follow the [tap publication guide](https://github.com/drewhaker/homebrew-layerwork/blob/main/docs/publishing.md) with the approved release tag. The published formula uses verified prebuilt GitHub release bottles on supported Linux x64 and macOS 15+ Apple Silicon systems, with the exact pinned source as a fallback. Publish bottle hashes and stable release download URLs to the tap after validating the draft. Keep the previous release available for rollback. On Windows start with [WinGet](https://learn.microsoft.com/en-us/windows/package-manager/winget/) after stable installers are available. [Scoop](https://scoop.sh/) is another option for a separate portable archive. The workflow does not submit to either catalog.

## Matrix notifications

[Notify Matrix](https://github.com/drewhaker/layerwork/actions/workflows/matrix.yml) shares the number, short title, status and public link when an issue or pull request opens, reopens, closes or merges. It excludes descriptions, comments and attachments. The workflow runs without checking out code and has no GitHub token permissions.

Delivery stays off until a maintainer saves an HTTPS incoming webhook for the Layerwork room. Use a webhook that accepts a JSON `text` field. Paste its private URL at the hidden prompt.

```sh
gh secret set MATRIX_WEBHOOK_URL --repo drewhaker/layerwork
```

New events start posting automatically. Earlier events are skipped. To share an existing public issue or pull request, select **Notify Matrix → Run workflow** on `main` and enter its number. To pause delivery, remove the repository secret. A configured webhook that rejects a request produces a failed run.

## Build for a single platform

Use the pinned Rust toolchain and Git. [Ubuntu build and smoke tests](testing.md#build-from-source) include the Debian package and sample projects. For the offline packaging tests, use Python 3.11 or later.

```sh
python3 -B -m unittest discover -s crates/import/step
python3 -B -m unittest discover -s packaging/macos
python3 -B -m unittest discover -s packaging/release
```

### Apple Silicon

Use a macOS 15 or newer build machine with Xcode tools and Homebrew. The packaging script uses the app icon, stages the STEP helper with its dynamic libraries and notices, ad hoc signs the bundle and tests the staged and mounted copies.

```sh
brew install cmake opencascade
export MACOSX_DEPLOYMENT_TARGET=15.0
cargo test --locked --workspace
python3 packaging/build-release.py
python3 -B packaging/macos/build.py
```

### Windows x64

Use PowerShell 7.2 or later with Visual Studio C++ tools, the MSVC Rust toolchain, CMake, vcpkg, NSIS 3, Git, OpenSSL and Python 3.11 or later. Use [CMake 4.2 or newer with Visual Studio 2026](https://cmake.org/cmake/help/latest/generator/Visual%20Studio%2018%202026.html) or CMake 3.21 or newer with Visual Studio 2022. Let CMake use its default Visual Studio generator.

Start with an empty `stage` directory. The first command builds and tests the STEP reader, then stages its runtime DLLs and license files. Set `VCPKG_INSTALLATION_ROOT` to the SDK checkout if vcpkg is outside PATH.

```powershell
./packaging/windows/step.ps1 -Stage stage -DebugDir target/debug
cargo test --workspace --locked
cargo test --locked -p layerwork-import -- --include-ignored
python packaging/build-release.py
Copy-Item target/release/layerwork.exe stage/
python packaging/windows/build.py --input stage --version 0.21.0 --output-dir dist
```

Run `packaging/windows/smoke.ps1` only on a disposable Windows CI account. It really installs and removes the application. Supply `-Installer`, `-Version` and `-RequireStep`. Supply `-PreviousInstaller` as well to exercise a particular earlier installer.
