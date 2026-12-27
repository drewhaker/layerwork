# Build and test on Ubuntu 24.04

For a new checkout, [enable secret checks](secrets.md) before committing. See [release checks](releases.md) for the Windows, macOS, Homebrew and GitHub workflows.

## Check the desktop in five minutes

Start Layerwork from the app menu. You can run these checks offline with no printer or account. To isolate this exercise from your usual projects and settings, run the following in a terminal instead. Keep the terminal open so you can repeat the last command to test a restart.

```sh
demo=$(mktemp -d)
echo "Test data is in $demo"
start_layerwork_demo() {
  XAUTHORITY="${XAUTHORITY:-$HOME/.Xauthority}" HOME="$demo" XDG_CONFIG_HOME="$demo/config" XDG_DATA_HOME="$demo/data" XDG_CACHE_HOME="$demo/cache" DBUS_SESSION_BUS_ADDRESS=unix:path=/dev/null layerwork
}
start_layerwork_demo
```

1. In **Settings**, change **Default project location** to `~/My projects` and save. Create a blank project named `Tray / base`. Press **Alt+6** and rename it `Kitchen tray`. The app should manage its folder without asking you to pick one. Try creating a second project with the same name. Both should be available separately.
2. On plate 1, leave **Block** selected under **Create a part**. Choose **Preview new part → Apply preview**. Use **+** by the plate selector to create plate 2. Choose **Pin** in place of Block, preview it and apply. Press **Alt+2** and verify [the shelf remains empty](evidence/kiln-empty.png) in a fresh installation.
3. Return to Models with **Alt+1**. Click **+** beside Branches and name the branch `fit-options`. The [checkpoint prompt](evidence/branch-from-draft.png) should name main. Choose **Save checkpoint and create branch**. Switch between main and `fit-options` and check the block and pin on both branches.
4. Press **Alt+S**. Check both plates and the external spool. Choose **Save 3MF only** and look for a single file for plates 1 and 2. Close the history and the review. [Check the file in Studio](studio.md#review-a-project-in-studio) if installed.
5. In **Projects**, choose **Duplicate a checkpoint** and create an independent copy of the latest checkpoint. Reopen the copy by name. Check both plates, change one dimension and apply the preview. **Back up project and library**, then restore the dated entry. Check that the recovered copy has your draft. The original should be unchanged.
6. Restart Layerwork. **Projects** should show the original and the independent copy, with the recovery listed separately. Open the original by name. In **Alt+S → Export history**, choose **Reproduce 3MF**.

From a source checkout, `cargo test --locked -p layerwork desktop::workflow::managed_workspace` exercises the desktop widgets with a private home. The [project guide](recovery.md#manage-projects-by-name) explains location changes and which names follow folder changes.

## Check global preferences

Open **Settings → General** in two windows. Change the project location and choose **Cancel**. The old location should return. Repeat and save. Change the default units in the other window and save. Both preferences should survive a restart. Select an older project and inspect a dimension. Changing units should leave the model and export scale unchanged.

Enable **Restore last project**, close both windows and launch Layerwork. If another window already holds the most recent project lock, the new window should show the project library. **Sidebar collapsed** applies to new windows. Applied edits always save to the active branch draft.

## Check the tutorial

1. Enter a project name, choose [**Help**](evidence/kiln-help.png) above **Settings** and select **Parts**. Press **Esc**. The project name should still be there.
2. Follow the [quickstart](../quickstart.md) through the block preview. Press **F1** to return to **Parts**. Try **Back**, **Next** and the arrow keys. Close the tutorial and check that you can still apply the preview.
3. Open Studio review and make the window narrow. Choose **Help** from the top-left menu and select **Studio & export** from the [step number menu](evidence/help-topics.png). **Finish** should return to the same review without saving a file. Reopen Help to check that it starts at step one.

Run `cargo test --locked -p layerwork desktop::workflow::tutorial` to exercise the guide in an isolated home, including an unsent Assistant message.

## Try the Kiln workflows

Use the isolated desktop above. All five checks work without a printer or ChatGPT account.

1. Choose [**Create new**](evidence/kiln-create.png) and start a blank project. Under **Create a part**, select **Pin**, keep the 8.9 mm shank and choose **Preview new part → Apply preview**.
2. Press **Alt+3** and choose **Try two looser and two tighter pins**. Check the [five sizes in the preview](evidence/kiln-assistant.png). Focus the view and try **F** for one pin, **Shift+F** for all of them and **Home** for the whole plate. **Discard** should leave one pin.
3. In Assistant, open the paperclip and choose two local photos. **Crop** one, drag a corner and choose **Done cropping**. Type a question, choose **Back**, then reopen the picker. Check that the question, both photos and the crop are still there. Remove the photos and clear the draft without sending it.
4. Press **Alt+5** and drop two small STL files into [**Local file**](evidence/kiln-import.png). Check both thumbnails. Choose a destination plate, double-click the second card and check that only that file appears in the import preview. Discard it and check the original pin.
5. [Add a spool manually](#check-the-shared-filament-library). Try the wizard at a laptop window size. Check that you can reach **Print settings** with both ranges open and go back from review without losing the details.

For an optional phone check, follow [Take a photo with a phone](media.md#take-a-photo-with-a-phone). Use **Add more** for a second photo and send both to the computer in one transfer. You can review them on the computer without submitting a chat.

## Check a printer change

1. In **Printers**, choose H2D Pro, a 0.4 mm nozzle and Smooth PEI. Save changes and restart. Check that the same three values appear. Choose H2C and verify that Smooth PEI is unavailable. Switch back to H2D Pro.
2. Create a blank project and check the [350 × 320 mm bed](evidence/printer-rectangular.png). Switch to P1S. Create a default block. Its preview should start next to the [yellow exclusion](evidence/printer-exclusion.png) and report **Fits P1S**.
3. Apply the preview and open Studio review. Switch between P1S and H2D Pro and verify the tray plans stay separate. Select P1S and choose **Save 3MF only**. Open it as a project in Studio. Check the P1S printer, 0.4 mm nozzle and position of the block.
4. From a checkout, run `cargo test --locked -p layerwork-domain --test layout` and `cargo test --locked -p layerwork-studio --test export printers::` to check the catalog and exported presets. [Compare the dimensions](printers.md#plate-sizes).

## Test placement and scaling

Create a box on an empty plate. Choose **Move**, drag it near a corner and choose **Apply move**. Use **Duplicate** and **Place copy**, then delete one of the two. Discard the first deletion, approve the second and undo it. Both parts should return.

Select one copy, enter **150%** for Scale and fold and reopen **Dimensions**. Each dimension should be 1.5 times its previous value. Apply the preview. Check that the other copy is unchanged, then save a checkpoint and reopen the project. Review the fit warning if the larger part overlaps its neighbor.

```sh
cargo test --locked -p layerwork placement_controls_preview
cargo test --locked -p layerwork uniform_scale_updates
cargo test --locked -p layerwork percentage_is_absolute
cargo test --locked -p layerwork-domain --test scale
```

## Try a merge and recover a branch

1. In a disposable project, create a box, apply it and save a checkpoint. Branch from main as `taller`. Set Scale to 150%, apply it and save a checkpoint.
2. Switch to main. Scale the same box to 75% and save another checkpoint. Right-click `taller` and choose **Merge into main**. Pick **Use taller** and **Preview merge**. Cancel and verify main still has the smaller box.
3. Create `assembly` from the smaller box. Return to main, then expand **Merge into main** on `taller` and choose `assembly`. Pick **Use taller** and preview. Confirm **Merge into assembly**. Verify the assembly opens with the larger box, `taller` remains available and main still has the smaller box.
4. Repeat the original review and confirm **Merge into main**. Check that main now has the larger box and both branches remain. Choose **… → Delete branch…** for `taller`, confirm, and restore it from **Project history → History tools → Restore deleted branch**.
5. Exercise the chooser, filtering, cancel and permission changes with `cargo test --locked -p layerwork branch_destinations`. To check chat without a paid request, run `cargo test --locked -p layerwork branch_chat`. Run `cargo test --locked -p layerwork-storage --test branches` for protection against stale reviews, pending work and losing original files after backup.

## Check branching and chat continuity

1. In **Settings**, check the version directly below the heading. Create a project, add two plates and import a part. Apply the import preview and leave the draft uncommitted.
2. Use **+** beside **Branches**, enter an unused name and choose **Cancel**. Confirm that the draft is still on the original branch. Repeat and choose **Save checkpoint and create branch**. Both branches should start with every plate, part and color.
3. With a connected account, ask the Assistant to add a small box on plate 1. Switch to plate 2 while waiting. Confirm that the preview still targets plate 1. Choose **Discard**. Start typing a follow-up, switch branches and confirm that both the conversation and the unsent message remain.
4. Send another edit and switch branches before the reply. The Assistant should offer to return to the original branch for review. Confirm that the other branch is unchanged. Opening a different project should clear the conversation.

For an offline check, run `cargo test --locked -p layerwork branch_prompt_keeps` and `cargo test --locked -p layerwork chat_follows_navigation`. The second test pauses the simulated provider while navigating so the reply always arrives after the switch.

## Test a design conversation

In a checkout, run these offline desktop tests with a simulated provider. No account, plan usage or photos are required.

```sh
cargo test --locked -p layerwork snap_in_holder
cargo test --locked -p layerwork shift_enter_keeps
cargo test --locked -p layerwork ask_about_a_comparison
cargo test --locked -p layerwork assistant::tests
```

For an optional live check, start a disposable project and add a slotted part to plate 1. Leave it uncommitted. Create an empty plate 2, connect a model in **Assistant**, and request a hook that fits the slot on a new branch. Use **Shift+Enter** to add dimensions. Send once. Confirm the preview is visible on plate 2 and inspect plate 1 using the plate menu. Discarding should keep the original draft and create no branch. For an approved proposal, confirm that main keeps the panel and the new branch adds the hook. Review tolerances and try a small fit test before printing a full design.

## Check debug logging

1. In the isolated desktop above, choose **Settings → Diagnostics → Debug logs**. Confirm logging starts off. Choose **Start logging**, then **Done**.
2. Open **Create new**, leave the name empty and press **Create project**. Open **Debug logs** with **Ctrl+Shift+L**. Under **Problems**, the failed creation should say **Enter a project name**. Enter a name, create the project and check **All activity** for a separate successful action.
3. [Try the local pin preview](debug-logs.md#try-it-without-signing-in). Leave the preview open and restart the isolated app. Under **Chats**, check both messages and the reason the preview was canceled. Choose **Stop logging**, perform a new action, then check that the log has stayed unchanged. Choose **Clear logs → Delete logs**.
4. From a source checkout, run `cargo test --locked -p layerwork desktop::workflow::send_chat_once` to test Enter and the send arrow with offline replies. It checks the chat text, action IDs, proposal, discard and exclusion of automatic project context. It also clears the conversation and verifies that saved messages stay in the log and out of both a backup and its restored copy.
5. Run `cargo test --locked -p layerwork desktop::workflow::explain_rejected_chat_edit` to check how the log explains a proposed edit to a part missing from the target plate. This test checks that a previous message only present in the logs stays out of the request. [Reading a real exchange](debug-logs.md)

## Check photo replies offline

Run `cargo test --locked -p layerwork-chatgpt response::tests` for ordered images, progress messages and final answers. Run `cargo test --locked -p layerwork desktop::assist::library` for the standalone scanner, two crops in both scan paths and a rejected reply. The tests use synthetic replies and local fixtures. They need no ChatGPT account.

## Check the shared filament library

**Color inheritance.** Give a filament a brand, material and product line. Use **Add color** on its details to create related colors. **Edit color settings** lets you override any individual setting or reset it to the parent. **Edit parent → Review changes** shows each color and any protected overrides. Try White, Black and Teal with the same brand and line. Give Teal a custom nozzle temperature, change the parent temperature and check that only White and Black follow it. Open a saved project and confirm its original temperatures remain pinned.

The first edit of existing profiles uses the oldest active color as a starting point. Different values become overrides. Profiles without a brand remain independent. Imported and archived colors keep their saved revisions. Linked profiles continue to use the exact revisions selected when they were created.


1. In a fresh temporary home, press **Alt+2** before opening a project and verify the shelf and inventory are empty. Under **Printers**, save A1 with a 0.2 mm nozzle and Cool Plate SuperTack. Give A1 mini a 0.6 mm nozzle and Textured PEI Plate. Switch back to A1 and check that its settings survived. Choose [**Filaments → Add new**](evidence/kiln-method.png), then **Enter manually → Enter details**. Enter a name and color. Enable both temperature ranges, enter the minimum and maximum for each range and set **Print settings → Maximum printing speed**. Choose **Review filament → Save filament**. The spool should appear on the shelf immediately. Confirm that the shelf has Details and Linked profiles and no Print tests option.
2. Close the app and run `start_layerwork_demo` again in the same terminal. Find the saved profile under **Filaments → … → Colors & trays**. Add a spool label and choose **Save label**. Choose **Archive color**. Confirm the shelf is empty, then use **Show archived colors → Restore color**. Check the [temperatures and speed on the shelf](evidence/kiln-shelf.png).
3. Create a project and choose **Projects → Back up project and library**. Change and save the label in Colors & trays, then archive the color. Restore the older backup. Colors & trays should show the newer label and availability. A color already assigned to a part stays on that part.
4. Add another spool from the recovered copy. Reopen the original, then a different project. Both should show the new spool. Change your project location in Settings and check again.
5. Create another blank project, add a block and press **Alt+S**. Check the printer and surface in the review. Change the defaults in Settings, then reopen the first block. It should retain its original setup. Choose **Filaments → Scan** and check the photo buttons. Dismiss the scanner without sending anything.

The desktop test `cargo test --locked -p layerwork desktop::workflow::shared_filaments` uses an isolated home and a simulated display. It also opens and dismisses the photo scanner without sending a request.

## Build from source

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

The build puts the Debian package in `dist/`. Release builds remap home, dependency and source paths in Rust diagnostics. Package timestamps use the newest changelog date at midnight UTC unless you set `SOURCE_DATE_EPOCH`. The installed guide and release notes are under `/usr/share/doc/layerwork/`. Follow the [Ubuntu installation steps](../installation.md#install-on-ubuntu-2404), then run `gtk-launch layerwork` to test the desktop entry.

For a personal source install, run `./packaging/install.sh` instead. It installs the executable in `~/.local/bin` and a launcher and logo in your XDG applications and icons directories.

## Joint test and upgrades

Use `layerwork test joint-demo /tmp/my-new-pin /tmp/my-output` with a fresh project path to create an example pair, save the two-plate project and export the second plate. This adds two test profiles and a process to the active library. To isolate them, set `XDG_DATA_HOME` to a temporary directory. The [Studio checks](studio.md) explain how to compare the result with a desktop save.

Run `./scripts/check-upgrade.sh /absolute/path/to/previous/layerwork` after building the debug binary to exercise a migration and compare both original and restored files. The script uses disposable library and project directories.

To test [saved preferences](recovery.md#upgrading-an-existing-library) and [ChatGPT account recovery](chatgpt.md#after-an-upgrade), run both commands on Ubuntu with `dbus-daemon`, `gnome-keyring` and `libsecret-tools` installed.

```sh
cargo test -p layerwork --locked desktop::workflow::upgrade_preferences
cargo test -p layerwork --locked desktop::assist::accounts::tests::ubuntu_keyring_upgrade -- --ignored --exact
```

The first test opens a 0.7.0 configuration in a temporary home, changes one preference and restarts the desktop. The second creates a private D-Bus session and keyring, loads two synthetic registrations in the older format, checks the account and model choices across restarts and signs out locally. Both run in Ubuntu CI. Neither needs a real ChatGPT account.

## Check Studio preferences and material warnings

1. Open Settings before opening a project. Enter a missing file for **Bambu Studio executable** and choose **Save changes**. Check the error. Browse to an installed program and save. Restart, check the saved path and use **Auto → Save changes** to reset it.
2. With the [four-color project](#try-inventory-and-multicolor-parts), open Studio review. Change one tray to **Assign in Studio**. Check the warning and save a 3MF. Reopen the review and check that the last confirmed physical plan is unchanged. The exported file should keep all four colors on the cup.
3. In a checkout, run `cargo test --locked -p layerwork five_filaments_with_different` to verify both export buttons remain available with five profiles, unassigned trays and different bed temperatures. Run `cargo test --locked -p layerwork incomplete_trays_warn` to verify the receipt and replay.

## Try three build plates

With Layerwork installed, run the following commands in one terminal. The example library, output and project use their own temporary folder. The first export contains a pin, a body with an inlay, and a clip on separate plates. The second exports only the clip and the plain pin, in that order.

```sh
(
  set -e
  demo=$(mktemp -d)
  export XDG_DATA_HOME="$demo/data"
  echo "Demo folder is $demo"
  layerwork test plates-demo "$demo/My project" "$demo/full"
  layerwork export-plates "$demo/My project" HEAD "$demo/reordered" 3,1
  layerwork gui "$demo/My project"
)
```

In **Models**, choose [**View all plates**](evidence/plate-overview.png). Check that the grid shows three cards, including both colors for the inlay. Open plate 3, reopen the grid and press **Esc**. You should still see the clip on plate 3. Narrow the window and open the grid from the plate menu.

In **History**, create a new branch from HEAD and inspect plates 1–3 in **Models**. Move the clip on the new branch, commit, then switch back. The other branch should keep all three plates and the original placement. Use **Alt+S → Select all** and inspect the A1 and A3 assignments. Uncheck plate 2 and save. Reopen the review and select all three plates. The same tray assignments should return. Open one file at a time in Studio and check the plate order. Never assume the suggested trays match your printer.

In **View all plates**, choose **Duplicate** on a populated plate. The copy appears last. Edit the copy, return to the original and verify it stayed unchanged. On the copy, try **Remove → Cancel**, then **Remove → Remove plate**. Use **Undo edit** to recover it and check the export order. To move one part, select it on the canvas and choose **View all plates → Advanced settings → Move selection to plate** with the destination number.

The desktop selects plates in project order. For a different order use `export-plates PROJECT REVISION OUTPUT_DIR 3,1`. The CLI accepts `all` when every plate is populated. An explicitly selected empty plate, duplicate number or invalid plate blocks the entire export. One file supports 1–36 plates with a shared printer, process and up to 32 filament revisions. With a single preloaded material, the external spool is also available. The regression check in `scripts/check-plates.sh` inspects the resulting archive and reproduces each file byte for byte after backup and restore.

## Try inventory and multicolor parts

Use a temporary home for this optional test. The command sets up four colored spools and A1 trays for the test only. Keep this window open while working through the steps. Running `layerwork test color-demo` with your everyday data directory would save those spools and assignments to your own library.

```sh
(
  set -e
  demo=$(mktemp -d)
  echo "Test files are in $demo"
  export XAUTHORITY="${XAUTHORITY:-$HOME/.Xauthority}"
  export HOME="$demo" XDG_CONFIG_HOME="$demo/config" XDG_DATA_HOME="$demo/data"
  export XDG_CACHE_HOME="$demo/cache" DBUS_SESSION_BUS_ADDRESS=unix:path=/dev/null
  layerwork test color-demo "$demo/Pencil cup" "$demo/output"
  layerwork gui "$demo/Pencil cup"
)
```

1. Open **Filaments → … → Colors & trays → Filament trays**. The A1 plan should show Cobalt, Lagoon, Honey and Coral. Give the A1 mini a single Honey spool in tray 1 and select **Confirm trays**. Switch back to the A1 and verify its four entries. Return to A1 mini and choose **Empty all trays → Clear saved plan**.
2. In **Models**, select the cup, use **Edit color bands → 1** to preview a single color and discard its preview. The cup should still have four stripes. In **Edit color bands**, try a two-color X split at 40 mm. Apply it and undo it. The [blue tray and four stripes](evidence/studio-color-prepare.png) should still be on their original plates.
3. In **Assistant**, draft a message asking for a Honey rim 22 mm high with a Cobalt base. Check the note below the message box. Send only if you intend to use your ChatGPT plan. Check the preview before applying changes.
4. Select **Archive color** for Coral in **Colors & trays**. It should disappear from new choices. The old checkpoint should still show a Coral rim. Under **Open in Studio → Export history**, reproduce the original export.

In a source checkout, `./scripts/check-colors.sh` checks each mesh, common boundaries, the open center of the cup, material positions and both plates. It changes stock, restores a backup and compares the new 3MF byte for byte. Pass the path to an installed binary to test it, for example `./scripts/check-colors.sh /usr/bin/layerwork`.

## Verify the Ubuntu package

With a local amd64 Docker engine and an available `ubuntu:24.04` image, run `./scripts/check-ubuntu.sh dist/layerwork_0.22.0_amd64.deb`. Pass an older package first to check an upgrade. The script downloads signed Ubuntu dependencies, disconnects the disposable container from its network, then tests APT installation, an unprivileged launch through the desktop menu and removal. It verifies that project files, saved settings and the Studio path survive those steps. The host installation stays unchanged.

## Assistant and media checks

Use `cargo test --locked -p layerwork-phone` for the loopback receiver, then `cargo test --locked -p layerwork dismiss_phone_picker` for cancellation in both desktop pickers. For a manual test, [pair a phone](media.md#take-a-photo-with-a-phone) on trusted Wi-Fi. Take two pictures using the same code, retake one and send both. Crop one picture on the desktop and remove the other. Confirm the used link refuses a second transfer. Repeat in **Filaments → Scan** and check that the Assistant’s own photos stay separate. Leave ChatGPT disconnected for this test.

Run `./scripts/check-keyring.sh` on Ubuntu for a disposable keyring round trip, including [recovery from a truncated entry](chatgpt.md#reconnect-after-a-keyring-error).

Run `cargo test -p layerwork-chatgpt -p layerwork-media --locked` for offline provider and local media fixtures. Use `cargo test -p layerwork --locked desktop::workflow::send_chat_once` for Enter, the send arrow and discarding a suggestion. A local stand-in checks that each action sends once, with previous turns available. Use `cargo test -p layerwork --locked assistant` for project context, stale edits and proposal scope. See [ChatGPT setup and usage](chatgpt.md) for optional live checks.

For an optional live account check, choose **Assistant → Check via Codex** with a signed-in Codex CLI. Look for the percentage used above the message field. It should remain visible as you scroll the conversation. Click it to see the remaining percentage and reset information when supplied. Check the same reading in **Settings**. Choose **Stop** and verify both readings clear. Without a seven-day limit the app should explain why the reading is unavailable. [Weekly usage examples](chatgpt.md#weekly-usage)

## Desktop checks

Follow [Make your first part](../quickstart.md). On a narrow window, switch between Models, Filaments and History and scroll to the controls. At full width, inspect the selected part alongside the plate. Dismiss a preview and check that the checkpoint remains current. Try a missing Studio path, select the correct executable, and use **Export history → Open in Studio** on the saved export. Use the [Studio round-trip check](studio.md) to inspect machine, material and process values in a real Studio build.

For keyboard and scaling checks, run `WINIT_X11_SCALE_FACTOR=1.5 layerwork` in an X11 session and repeat at `1`. Resize to 1280 × 800 and to 440 × 800. Switch workspaces with Alt+1 through Alt+6. Open the Studio review with Alt+S. Press Escape, then Enter to reopen the review from the focused button. In Assistant, type a draft and press Shift+Enter for a second line. Switch plates and check that the draft remains. Enter alone sends immediately on a connected account. On a physical touchscreen, tap to select, drag to orbit, then pan and pinch with two fingers. Lift and replace one finger and switch away mid-gesture. Check that the view resumes without a jump and that no draft is created.

### Native Wayland

In a Wayland session, open the [isolated test cup](#try-inventory-and-multicolor-parts) with `env -u DISPLAY layerwork gui "$demo/Pencil cup"` in place of the last command inside the example. In the display settings, try 100%, 150% and 200% scaling. Under **Edit color bands** choose **X → Equal → Preview colors**. Four vertical bands should replace the horizontal stripes in the preview. Discard the preview and check that the stripes return.

The 0.7.0 desktop ran under headless Sway with Xwayland disabled at 1,280 × 800 logical pixels. At 100%, 150% and 200%, change plate selections, choose a different tray, type an unsent prompt and preview a clip height change. Check that each survives a scale change and that an applied draft survives restart. [Studio review at 150%](evidence/wayland-spice.png)

The earlier 0.6.0 package ran under Sway 1.9 with Xwayland disabled, no `DISPLAY` and a 1,280 × 860 logical display. Native Wayland buffers followed the three scales at 1,280 × 860, 1,920 × 1,290 and 2,560 × 1,720 pixels. The compositor reported `app_id=layerwork`. [Color preview at 150%](evidence/wayland-bands.png)

## Troubleshooting

- **APT reports “Download is performed unsandboxed as root.”** The `_apt` account could not read the local package through a private folder, so APT used root to read the file. Run `dpkg-query -W -f='${Status} ${Version}\n' layerwork`. If the output shows `install ok installed` followed by your version, the installation succeeded. Keep your home folder permissions as they are. The temporary copy in the installation steps avoids this notice.
- **Project is open in another editor.** Close the other Layerwork window before opening the same folder or running a project CLI command.
- **No 3MF appeared.** Check the fit errors and material assignments. Each used material needs its own AMS slot, or use one material on the external spool.
- **Studio did not launch.** The export history shows the saved file. Browse to the Studio executable or executable AppImage and retry. The same file can also be opened from Studio’s File menu.
- **Graphics initialization failed.** Run from a terminal to see the driver error. Try `LIBGL_ALWAYS_SOFTWARE=1 layerwork` on a Mesa system. The CLI supports inspect, compare, export and backup without a display.
- **The command reports an unsupported Rust edition or lockfile.** Check that `cargo --version` and `rustc --version` use the pinned rustup toolchain from the project directory.

## Adjust the model workspace

On a wide window, use the menu button beside the Layerwork logo to collapse or expand the navigation rail. Use the two panel buttons in the header to hide or restore History and Part / Assistant independently. Drag the grip halfway down either divider to resize a pane. On narrow windows use Navigation for additional controls and Alt+4 for history. F1 still opens Help.

Select a part, pan the camera, type a message without sending it and hide all three panels. Restore them and check that the part, camera, unsaved draft and message remain in place. Repeat with touch. Open a second project from the header or use **Open in new window** in Projects. A second editor for the same project must be refused.

## Verify a local slice

In **Settings → Validation → Advanced** select **Check active plate**. **Diagnostics** shows the same result and elapsed time. Background checks are opt-in for the current session. A new branch, plate, project, draft or executable invalidates the result. Cancel a running check to stop the CLI. The verifier stages a fresh 3MF in a private temporary directory, runs a local slice with a 60-second deadline and discards its files. It never sends G-code to a printer.

Coverage is limited to native PrusaSlicer 2.7.2 on Linux x86-64 with one MK4S filament and a 0.4 mm nozzle. An unavailable CLI or unsupported combination cannot pass. The check compares first and subsequent nozzle and bed setpoints on extruding perimeter moves, first-layer and wall speeds, and the volumetric ceiling. The report counts reduced speeds separately. Small perimeters and cooling can reduce actual feed below configured speeds. The check does not establish full print quality or validate unrelated travel, infill or custom start commands.

The [real slice excerpt](https://github.com/drewhaker/layerwork/blob/0.26.0-rc1/crates/slicing/tests/fixtures/mk4s-2.7.2.gcode) contains the first two layers and selected settings from Layerwork’s synthetic MK4S fixture, sliced with the Ubuntu 24.04 amd64 PrusaSlicer 2.7.2 package. Use it only for parser tests. Run `cargo test --locked -p layerwork-slicing` for offline coverage. The ignored native test takes `LAYERWORK_TEST_PRUSA` (absolute executable path) and `LAYERWORK_TEST_3MF` (the matching trusted local Layerwork fixture with 207/205 °C nozzle, 58/55 °C bed and 22/40/72 mm/s speeds).

## Inspect a request in history

Expand **Project history**. **Timeline** groups checkpoints that share an Assistant request ID. Expand a group to inspect each milestone. **Graph** shows local branch and tag tips with their actual parent connections, including merge parents. Hover a checkpoint to see the full timestamp, author, ID and recorded validation. Older commits with no validation trailer are marked **Unchecked**.

Select a graph node to inspect that saved model. Check its plates and materials, try **Create branch** from the checkpoint or choose **Back to latest** to return to the working draft. Use **Compare** to inspect differences.
