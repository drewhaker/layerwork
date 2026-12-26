<p align="left"><img src="packaging/layerwork.svg" width="72" height="72" alt="Layerwork’s stacked plate logo"></p>

# Layerwork

> [!WARNING]
> **Under construction.** Layerwork is still in development. **Only Linux on Ubuntu 24.04 (amd64) has been tested on a desktop.** Windows and macOS builds are experimental and have not been tested on those desktops. Keep a backup of important projects before upgrading.

Layerwork is a desktop app for designing parts and preparing prints for Bambu Studio. Make a part or import one, try a different fit or color, and save the whole project as a checkpoint. You can design, compare revisions and export a multi-plate 3MF offline. A printer and a ChatGPT account are optional.

[Install on Ubuntu](#install-on-ubuntu-2404) · [Make your first part](#make-your-first-part) · [Other platforms](#other-platforms) · [What changed](CHANGELOG.md) · [Chat on Matrix](https://matrix.to/#/%23layerwork:matrix.org)

![A four-color pencil cup with the branch history, scale and dimensions beside the plate](docs/evidence/part-workspace.png)

## What you can do

- **Try a different design.** Branch a checkpoint to experiment with every part and plate while keeping the original.
- **Plan colors from your shelf.** Use the same inventory across projects. Assign a spool to a part, split it into color bands or add an inlay.
- **Ask for an edit.** The optional Assistant can propose changes using the selected model and your project context. [See what goes with a message](docs/chatgpt.md#what-leaves-the-computer) before sending.
- **Prepare multiple plates.** Review fit and AMS Lite slots together, then open a single editable 3MF in Bambu Studio for slicing.

| Shared filament library | Two plates ready for Studio |
| --- | --- |
| [![A saved spool with nozzle and bed ranges](docs/evidence/saved-spool.png)](docs/evidence/saved-spool.png) | [![The cup and tray with four AMS Lite assignments](docs/evidence/review-plates.png)](docs/evidence/review-plates.png) |

[Create a project](docs/evidence/blank-project.png) · [See the Assistant](docs/evidence/project-chat.png) · [Choose your printer defaults](docs/evidence/settings.png)

**Design preview** · [Explore the proposed burgundy theme](https://github.com/mahaker1219/layerwork/tree/main/docs/design). The gallery shows ideas for the workspace, filament library and phone camera. The screenshots above show the current app.

## Install on Ubuntu 24.04

On a 64-bit Intel or AMD computer, [build from source](docs/testing.md#build-from-source) and [create the Ubuntu package](docs/testing.md#build-an-installable-package). If a prebuilt package is available on [GitHub Releases](https://github.com/mahaker1219/layerwork/releases), you can use that instead. Check its SHA-256 digest against the release’s `SHA256SUMS` before installing.

Open a terminal in the folder containing `layerwork_0.15.0_amd64.deb`. For a local build, run `cd dist` first.

These commands give Ubuntu’s package installer a temporary copy it can read while keeping your home folder private.

```sh
(
  set -e
  layerwork_deb=$(mktemp /tmp/layerwork.XXXXXXXXXX.deb)
  trap 'rm -f -- "$layerwork_deb"' EXIT
  cp ./layerwork_0.15.0_amd64.deb "$layerwork_deb"
  chmod 0644 "$layerwork_deb"
  sudo apt install "$layerwork_deb"
)
```

Press **Super**, search for **Layerwork**, and click the stacked-plate icon. Right-click its dock icon and choose **Pin to Dash** to keep it there. You can also launch it by typing `layerwork` in a terminal. The offline guide is in `/usr/share/doc/layerwork/README.md`. To uninstall, run `sudo apt remove layerwork`.

If APT previously reported “Download is performed unsandboxed as root,” check `layerwork --version`. If it prints `0.15.0`, you can use the app immediately. [What the APT notice means](docs/testing.md#troubleshooting)

Install Bambu Studio separately if you want to open plates there. Layerwork can create projects and save 3MF files offline. The tested Studio version is 02.09.02.65. [Studio download and compatibility record](docs/studio.md)

### Upgrading without losing your data

Save any changes in **Settings**, choose **Remember path** for Studio, and close Layerwork. Install the newer package over the existing one, then launch Layerwork as the same Ubuntu user. Keep your usual home folder, XDG directories and desktop keyring. Projects, inventory and saved preferences stay in place.

Open **Settings → Manage account** to check your saved ChatGPT account and model. If 0.7.1 reported an unreadable keyring record, choose **Continue with ChatGPT** once after upgrading. Layerwork keeps the original record and saves the new sign-in separately. Leave your keyring entries in place. If an older installation had several accounts, choose one once. [Where your data lives and what to check if something looks missing](docs/recovery.md#upgrading-an-existing-library)

## Other platforms

These builds are for early testing. [Homebrew](docs/homebrew.md) builds the tagged source. For macOS and Windows, check [GitHub Releases](https://github.com/mahaker1219/layerwork/releases) for available downloads or use the [platform build instructions](docs/releases.md#build-for-a-single-platform).

- **Homebrew on Linux or Apple Silicon macOS 15 and later**

  ```sh
  brew tap mahaker1219/layerwork https://github.com/mahaker1219/layerwork.git
  brew trust --formula mahaker1219/layerwork/layerwork
  brew install mahaker1219/layerwork/layerwork
  layerwork --version
  ```
- **macOS** — Open `Layerwork-0.15.0-macos-arm64.dmg` and drag Layerwork into Applications. The test build is signed locally and has no Apple notarization. macOS may prevent it from opening.
- **Windows x64** — Install [Git for Windows](https://gitforwindows.org/), run `Layerwork-0.15.0-windows-x86_64-setup.exe`, then search for Layerwork in Start. The installer is unsigned. Check the release checksum and source before running it. Layerwork has no WinGet or Scoop listing yet.

Windows and macOS support saved photos and phone transfers. Use Linux for direct webcam capture and video frame selection. [Platform details and release checks](docs/releases.md)

## Make your first part

This takes a few minutes. You can leave Filaments empty and try it without an account, printer or Studio.

1. On [Create new project](docs/evidence/blank-project.png), name your project **Fit test**, keep **Blank project** selected and choose **Create project**. If you already have projects, choose **Create new** first.
2. Under **Part → Create a part**, keep **Block** and select **Preview new part → Apply preview**. Choose **Save checkpoint** and confirm the name.
3. Press **Alt+S** for Studio review. Check that the block fits and choose **Save 3MF only**. [Export history](docs/evidence/saved-3mf.png) shows the saved file. Expand **File details** to find it.
4. Close Layerwork. Reopen **Fit test** by name, press **Alt+S**, open **Export history** and choose **Reproduce 3MF**. A second entry confirms that the copy passed verification.

**Generic PLA** lets you design and export before adding a spool. It belongs to the project. Your [shelf starts empty](docs/evidence/empty-shelf.png). Before printing, choose the actual filament and check the nozzle, bed, supports and clearances in Studio.

To open a file in Bambu Studio, choose **Studio settings → Locate Studio** in the review, select the executable or AppImage, then choose **Remember path**. **Generate and open** creates a new file. Layerwork never starts a print. [How to review multiple plates](docs/studio.md#review-a-project-in-studio)

## Set up future projects

- **Project location.** Open [Settings](docs/evidence/settings.png), edit **Project storage → Default project location** and choose **Save changes**. Layerwork starts with `~/Documents/Layerwork`. It creates and renames project folders for you. Existing projects stay where they are.
- **Printer defaults.** Choose **A1** or **A1 mini**, your nozzle diameter (0.2, 0.4, 0.6 or 0.8 mm) and the [build surface](docs/evidence/build-surfaces.png). Save each printer’s settings. Existing projects keep their hardware. [Supported combinations](docs/studio.md#printer-defaults)
- **Projects.** Press **Alt+6** to [rename a project](docs/evidence/manage-project.png), copy a checkpoint or archive old work. You can [back up a project and the shared library together](docs/recovery.md).

## Work with parts and plates

- **Import a part.** Press **Alt+5** for a [local STL, 3MF or STEP file](docs/import.md#bring-in-a-model), [MakerWorld or Thingiverse](docs/discovery.md). Drop a file, paste a link or use **Open copied link**. STL files default to millimeters. Open **STL options** for other units. Each project supports up to one million triangles across all plates.
- **Design a part.** On a blank plate, choose **Create a part**. Start with a pin, clip, box, sphere, cylinder or closed sketch. Open **Parts on plate → … → Part tools** for placement, alignment and cuts. Preview changes and apply the ones you want. [Modeling guide](docs/modeling.md)
- **Inspect the model.** Drag to orbit, middle-drag to pan and scroll to zoom. Click the view cube for a straight-on view. With the view focused, press **F** to fit the selection or **Home** to reset.
- **Arrange parts.** Select a part and choose **Move**, **Duplicate** or **Delete**. Drag in the top view to place the part. Change **Scale** to resize it uniformly. Fold **Dimensions** to leave just the percentage visible. [Placement and scaling](docs/modeling.md#place-and-scale-a-part)
- **Add a plate.** Choose **+** beside the plate selector. To move a part, return to its plate, select it and choose **Plate → Manage plates → Move selection to plate 2**. [Try three plates](docs/testing.md#try-three-build-plates)
- **Branch the whole project.** Use **+** beside **Branches**. If you have a draft, Layerwork [offers to save a checkpoint first](docs/evidence/branch-from-draft.png). The new branch starts with every plate, part and color from that checkpoint. Select an earlier checkpoint to inspect it, then **Back to latest** to resume your work.
- **Bring work back to main.** Right-click a branch or open its **…** menu and choose **Merge into main**. Resolve any conflicts, check each plate, then confirm. You can [delete and restore branches](docs/recovery.md#merge-delete-or-restore-a-branch) from the same project.
- **Export together.** In **Open in Studio**, toggle individual plates or choose **Select all**. Combine up to 36 populated plates with one printer, compatible settings and up to four filament revisions. A single material can use the external spool.

## Use your own filaments

Press [**Alt+2**](docs/evidence/saved-spool.png) on the start screen or in any project. Your spools, labels, print tests and AMS Lite tray plans are shared across projects for your desktop account. Changing the project location, switching branches or opening a recovery keeps the same shelf. Saved designs keep their original colors.

1. Select [**Filaments → Add new**](docs/evidence/add-filament.png). Enter the spool’s name, material and color. Set the target nozzle and bed temperatures. Check **Range** to add the printed minimum and maximum. If you know the maximum printing speed, enable it and enter the value. Choose **Save reviewed profile**. Prefer a photo? Use [**Scan**](docs/evidence/label-scanner.png) and check every suggested value before saving.
2. Under **Inventory**, mark your spools **In stock** and choose **Save stock**. In **AMS Lite trays**, record the spools loaded for each printer. These are your local notes.
3. In **Models**, select a part and open its material menu for a single color. For stripes, choose **Parts on plate → … → Split into colors**. Check the preview, choose **Apply preview**, then save a checkpoint.

If a spool is missing from the shelf, check **Inventory** for out-of-stock and archived spools. You can also [recover missing filaments from a backup](docs/recovery.md#back-up-and-restore-in-layerwork).

[Check stock and archived spools](docs/recovery.md#filament-availability) · [Link two filaments for a pin](docs/modeling.md#number-a-pin-or-add-a-ring) · [Color a part](docs/modeling.md#color-a-part)

## Add photos from your phone

Open the paperclip in **Assistant** or choose **Filaments → Scan**. Select **Phone camera** and scan the QR code on a trusted private network. Take several photos or [choose a group from your library](docs/evidence/phone-batch.png). Tap **Send** once for the whole selection. One code works for one transfer of up to eight pictures and expires after three minutes.

Check each thumbnail on your computer. Choose **Crop** to send just the area you need or **Remove** to leave out a photo. [Phone setup and troubleshooting](docs/media.md#take-a-photo-with-a-phone)

## Use the AI assistant

Open **Assistant** with **Alt+3**. Choose **Connect ChatGPT**, sign in and select a model. Use the same message box for questions, photos, design changes and branch requests. The chat stays with the project as you switch branches and plates. For example, try “Create a new branch and make a snap-in hook on plate 2 for the panel on plate 1.” Check the proposed fit before printing.

**Enter and the send arrow send immediately.** Use **Shift+Enter** for another line. Each message includes recent conversation, project details across plates, materials, print settings, history, test notes and the photos or frames you attach. Skip sensitive projects.

Review proposed edits before applying them. Requests can use your plan or credits. Live sign-in and inference still need verification. [Account setup and privacy](docs/chatgpt.md) · [Ask for a color change or split](docs/chatgpt.md#ask-for-a-color-change) · [If your design did not change](docs/chatgpt.md#if-a-message-did-not-change-the-design)

**Troubleshooting an action or a reply?** Choose **Settings → Debug logs → Start logging**, repeat the action, then stop logging. Check **Problems** for an error or **Chats → Steps** for the outcome of a request. [Copy a single exchange or share results without chat](docs/debug-logs.md). Logging is off by default. While it is on, new messages and replies are saved in plain text on this computer across projects and restarts.

**ChatGPT weekly** above the prompt shows the percentage of your account’s weekly **Codex** allowance used. Choose **Check via Codex** with the [Codex CLI](https://developers.openai.com/codex/cli/) installed and signed in to ChatGPT. Click the reading to see the remaining allowance and reset time or to stop checking. Other ChatGPT limits can differ. [How weekly usage works](docs/chatgpt.md#weekly-usage)

## Check your installation

Open **Settings** or run `layerwork --version` and look for `0.15.0`. [Make your first part](#make-your-first-part) to check saving and export. To check the Assistant without signing in, [preview five pin sizes locally](docs/debug-logs.md#try-it-without-signing-in).

Use **Alt+1** through **Alt+6** for Models, Filaments, Assistant, History, Import part and Projects. **Alt+S** opens Studio review.

[Testing and troubleshooting](docs/testing.md) · [Verified features and known limits](docs/acceptance.md) · [Changelog](CHANGELOG.md)

## Community and support

Join [#layerwork:matrix.org](https://matrix.to/#/%23layerwork:matrix.org) to chat directly with the maintainer, ask questions or share what you’re printing.

[Report a bug or suggest a feature](https://github.com/mahaker1219/layerwork/issues/new/choose) · [Contribute](CONTRIBUTING.md) · [Code of conduct](CODE_OF_CONDUCT.md)

Keep private projects, photos, chat logs and sign-in links out of public reports. For security issues, use the [private reporting instructions](SECURITY.md).

## License

Layerwork is independent of Bambu Lab and OpenAI. The Layerwork software uses the [Apache License, Version 2.0](LICENSE). See the [notices](NOTICE) and [third-party licenses](docs/licenses/README.md).
