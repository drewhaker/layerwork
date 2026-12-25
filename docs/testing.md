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
cargo build --locked
cargo test --workspace --locked
cargo test -p layerwork-import --locked -- --include-ignored
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
./scripts/smoke-test.sh
./scripts/check-link.sh
./scripts/check-plates.sh
./scripts/check-colors.sh
cargo run --locked
```

The first build downloads dependencies. Once cached, use `cargo test --workspace --locked --offline`. Running the installed application requires no Cargo or Rust installation.

## Build an installable package

```sh
./packaging/build-deb.sh
./scripts/check-deb.sh
```

The build puts the Debian package in `dist/`. Release builds remap home, dependency and source paths in Rust diagnostics. Package timestamps use the newest changelog date at midnight UTC unless you set `SOURCE_DATE_EPOCH`. The installed guide and release notes are under `/usr/share/doc/layerwork/`. Follow the [Ubuntu installation steps](../README.md#install-on-ubuntu-2404), then run `gtk-launch layerwork` to test the desktop entry.

For a personal source install, run `./packaging/install.sh` instead. It installs the executable in `~/.local/bin` and a launcher and logo in your XDG applications and icons directories.

## Joint test and upgrades

Use `layerwork joint-demo /tmp/my-new-pin /tmp/my-output` with a fresh project path to create an example pair, save the two-plate project and export the second plate. This adds two test profiles and a process to the active library. To isolate them, set `XDG_DATA_HOME` to a temporary directory. The [Studio checks](studio.md) explain how to compare the result with a desktop save.

Run `./scripts/check-upgrade.sh /absolute/path/to/previous/layerwork` after building the debug binary to exercise a migration and compare both original and restored files. The script uses disposable library and project directories.

## Try three build plates

With Layerwork installed, run the following commands in one terminal. The example library, output and project use their own temporary folder. The first export contains a pin, a body with an inlay, and a clip on separate plates. The second exports only the clip and the plain pin, in that order.

```sh
(
  set -e
  demo=$(mktemp -d)
  export XDG_DATA_HOME="$demo/data"
  echo "Demo folder is $demo"
  layerwork plates-demo "$demo/My project" "$demo/full"
  layerwork export-plates "$demo/My project" HEAD "$demo/reordered" 3,1
  layerwork gui "$demo/My project"
)
```

In **History**, create a new branch from HEAD and inspect plates 1–3 in **Models**. Move the clip on the new branch, commit, then switch back. The other branch should keep all three plates and the original placement. Use **Alt+S → Review checkpoint → All nonempty plates** and inspect the A1 and A3 assignments. Uncheck plate 2 and save. Reopen the review and select all three plates. The same tray assignments should return. Open one file at a time in Studio and check the plate order. Never assume the suggested trays match your printer.

The desktop selects plates in project order. For a different order use `export-plates PROJECT REVISION OUTPUT_DIR 3,1`. The CLI accepts `all` when every plate is populated. An explicitly selected empty plate, duplicate number or invalid plate blocks the entire export. One file supports 1–36 plates with a shared printer, process, both bed temperatures and up to four filament revisions. With a single preloaded material, the external spool is also available. The regression check in `scripts/check-plates.sh` inspects the resulting archive and reproduces each file byte for byte after backup and restore.

## Try inventory and multicolor parts

Start the [isolated pencil cup example](../README.md#try-the-four-color-pencil-cup) and keep the temporary data directory active for the whole test. Running `color-demo` directly in your everyday library would add four example profiles and save new A1 assignments.

1. Open **Filaments → Inventory → AMS Lite trays**. The A1 plan should show Cobalt, Lagoon, Honey and Coral. Give the A1 mini a single Honey spool in tray 1 and select **Confirm trays**. Switch back to the A1 and verify its four entries. Return to A1 mini and choose **Empty all trays → Clear saved plan**.
2. In **Models**, select the cup, choose a single swatch and discard its preview. The cup should still have four stripes. In **Edit color bands**, try a two-color X split at 40 mm. Apply it and undo it. The [blue tray and four stripes](evidence/studio-color-prepare.png) should still be on their original plates.
3. In **AI assistant → Model**, enable color sharing and ask for a Honey rim 22 mm high with a Cobalt base. Choose **Review request**. Inspect the four offered swatches and the selected part. Press **Escape** to keep editing. This check needs no account or sent message. [Using ChatGPT](chatgpt.md#ask-for-a-color-change)
4. Mark Coral out of stock and select **Save stock**. It should disappear from new choices. The old checkpoint should still show a Coral rim. Under **Open in Studio → Export history**, reproduce the original export.

In a source checkout, `./scripts/check-colors.sh` checks each mesh, common boundaries, the open center of the cup, material positions and both plates. It changes stock, restores a backup and compares the new 3MF byte for byte. Pass the path to an installed binary to test it, for example `./scripts/check-colors.sh /usr/bin/layerwork`.

## Verify the Ubuntu package

With a local amd64 Docker engine and an available `ubuntu:24.04` image, run `./scripts/check-ubuntu.sh dist/layerwork_0.6.0_amd64.deb`. Pass an older package first to check an upgrade. The script downloads signed Ubuntu dependencies, disconnects the disposable container from its network, then tests APT installation, an unprivileged launch through the desktop menu, removal and retention of your project files. It does not modify the host installation.

## Assistant and media checks

Run `cargo test -p layerwork-chatgpt -p layerwork-media --locked` for offline provider and local image and video fixtures. Use `cargo test -p layerwork --locked assistant` for proposal scope, stale edits and explicit approval. See [ChatGPT setup and usage](chatgpt.md) for optional account checks. You can inspect [the outgoing request](evidence/assistant-review.png) before connecting an account.

To check the weekly display, open **AI assistant → Check via Codex** with a signed-in Codex CLI. Look for a percentage used and left, plus reset information when supplied. Scroll down until the reading leaves the pane. The header should show the percentage used if there is room. Return to the top and choose **Stop**. Both readings should disappear. Without a seven-day limit the app should explain why the reading is unavailable. [Weekly usage examples](chatgpt.md#weekly-usage)

## Desktop checks

Follow the spice-rack walkthrough in the README. On a narrow window, switch between Models, Filaments and History and scroll to the controls. At full width, inspect the selected part alongside the plate. Dismiss a preview and check that the checkpoint remains current. Try a missing Studio path, select the correct executable, and use **Retry launch** on the saved export. Use the [Studio round-trip check](studio.md) to inspect machine, material and process values in a real Studio build.

For keyboard and scaling checks, run `WINIT_X11_SCALE_FACTOR=1.5 layerwork` in an X11 session and repeat at `1`. Resize to 1280 × 800 and to 440 × 800. Switch workspaces with Alt+1 through Alt+6. Open the Studio review with Alt+S. Press Escape, then Enter to reopen the review from the focused button. In AI assistant, type a prompt and choose Review request. Escape should let you continue typing directly in the original prompt. On a physical touchscreen, tap to select, drag to orbit, then pan and pinch with two fingers. Lift and replace one finger and switch away mid-gesture. Check that the view resumes without a jump and that no draft is created.

### Native Wayland

In a Wayland session, open the [sample cup](../README.md#try-the-four-color-pencil-cup) with `env -u DISPLAY layerwork gui "$demo/Pencil cup"` in place of the last command inside the example. In the display settings, try 100%, 150% and 200% scaling. Under **Edit color bands** choose **X → Equal → Preview colors**. Four vertical bands should replace the horizontal stripes in the preview. Discard the preview and check that the stripes return.

The packaged app ran under Sway 1.9 with Xwayland disabled, no `DISPLAY` and a 1,280 × 860 logical display. Native Wayland buffers followed the three scales at 1,280 × 860, 1,920 × 1,290 and 2,560 × 1,720 pixels. The compositor reported `app_id=layerwork`. [Color preview at 150%](evidence/wayland-bands.png)

## Troubleshooting

- **APT reports “Download is performed unsandboxed as root.”** The `_apt` account could not read the local package through a private folder, so APT used root to read the file. Run `dpkg-query -W -f='${Status} ${Version}\n' layerwork`. If you see `install ok installed 0.6.0`, the installation succeeded. Keep your home folder permissions as they are. The temporary copy in the installation steps avoids this notice.
- **Project is open in another editor.** Close the other Layerwork window before opening the same folder or running a project CLI command.
- **No 3MF appeared.** Check the fit errors and material assignments. Each used material needs its own AMS slot, or use one material on the external spool.
- **Studio did not launch.** The export history shows the saved file. Browse to the Studio executable or executable AppImage and retry. The same file can also be opened from Studio’s File menu.
- **Graphics initialization failed.** Run from a terminal to see the driver error. Try `LIBGL_ALWAYS_SOFTWARE=1 layerwork` on a Mesa system. The CLI supports inspect, compare, export and backup without a display.
- **The command reports an unsupported Rust edition or lockfile.** Check that `cargo --version` and `rustc --version` use the pinned rustup toolchain from the project directory.
