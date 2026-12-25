# Build and test on Ubuntu 24.04

The packaged application runs on x86-64 Ubuntu 24.04. Building from source requires Git, a linker, Python 3, and Rust 1.92.0. Install the system tools and use rustup so the repository’s toolchain file takes effect.

```sh
sudo apt update
sudo apt install build-essential libocct-data-exchange-dev pkg-config git python3 dpkg-dev libgl1 libegl1 libgl1-mesa-dri libxkbcommon-x11-0 libwayland-cursor0 zenity ca-certificates libglib2.0-bin libsecret-tools gnome-keyring ffmpeg util-linux openssl
```

Install rustup using its official installer if you do not have it, then start a new terminal in the repository. [Rustup installation](https://rustup.rs/)

```sh
rustup show active-toolchain
./crates/import/step/build.sh "${CARGO_TARGET_DIR:-target}/debug"
cargo test --workspace --locked
cargo test -p layerwork-import --locked -- --include-ignored
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
./scripts/smoke-test.sh
./scripts/check-link.sh
cargo run --locked
```

The first build downloads dependencies. Once cached, use `cargo test --workspace --locked --offline`. Running the installed application requires no Cargo or Rust installation.

## Build an installable package

```sh
./packaging/build-deb.sh
```

The build puts the Debian package in `dist/`. Follow the [Ubuntu installation steps](../README.md#install-on-ubuntu-2404), then run `gtk-launch layerwork` to test the desktop entry.

For a personal source install, run `./packaging/install.sh` instead. It installs the executable in `~/.local/bin` and a launcher and logo in your XDG applications and icons directories.

## Joint test and upgrades

Use `layerwork joint-demo /tmp/my-new-pin /tmp/my-output` with a fresh project path to create an example pair, save the two-plate project and export the second plate. This adds two test profiles and a process to the active library. To isolate them, set `XDG_DATA_HOME` to a temporary directory. The [Studio checks](studio.md) explain how to compare the result with a desktop save.

Run `./scripts/check-upgrade.sh /absolute/path/to/previous/layerwork` after building the debug binary to exercise a migration and compare both original and restored files. The script uses disposable library and project directories.

## Assistant and media checks

Run `cargo test -p layerwork-chatgpt -p layerwork-media --locked` for offline provider and local image and video fixtures. Use `cargo test -p layerwork --locked assistant` for proposal scope, stale edits and explicit approval. See [ChatGPT setup and usage](chatgpt.md) for optional account checks. You can inspect [the outgoing request](evidence/assistant-review.png) before connecting an account.

## Desktop checks

Follow the spice-rack walkthrough in the README. On a narrow window, switch between Models, Filaments and History and scroll to the controls. At full width, inspect the selected part alongside the plate. Dismiss a preview and check that the checkpoint remains current. Try a missing Studio path, select the correct executable, and use **Retry launch** on the saved export. Use the [Studio round-trip check](studio.md) to inspect machine, material and process values in a real Studio build.

## Troubleshooting

- **APT reports “Download is performed unsandboxed as root.”** The `_apt` account could not read the local package through a private folder, so APT used root to read the file. Run `dpkg-query -W -f='${Status} ${Version}\n' layerwork`. If you see `install ok installed 0.4.0`, the installation succeeded. Keep your home folder permissions as they are. The temporary copy in the installation steps avoids this notice.
- **Project is open in another editor.** Close the other Layerwork window before opening the same folder or running a project CLI command.
- **No 3MF appeared.** Check the fit errors and material assignments. Each used material needs its own AMS slot, or use one material on the external spool.
- **Studio did not launch.** The export history shows the saved file. Browse to the Studio executable or executable AppImage and retry. The same file can also be opened from Studio’s File menu.
- **Graphics initialization failed.** Run from a terminal to see the driver error. Try `LIBGL_ALWAYS_SOFTWARE=1 layerwork` on a Mesa system. The CLI supports inspect, compare, export and backup without a display.
- **The command reports an unsupported Rust edition or lockfile.** Check that `cargo --version` and `rustc --version` use the pinned rustup toolchain from the project directory.
