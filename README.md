<p align="left"><img src="packaging/layerwork.svg" width="72" height="72" alt="Layerwork’s stacked plate logo"></p>

# Layerwork

> [!WARNING]
> **Under construction.** Layerwork is still in development. **Only Linux on Ubuntu 24.04 (amd64) has been tested on a desktop.** Windows and macOS builds are experimental and have not been tested on those desktops. Keep a backup of important projects before upgrading.

Layerwork is a desktop app for designing parts and preparing prints for Bambu Studio. Make a part or import one, try a different fit or color, and save the whole project as a checkpoint. You can design, compare revisions and export a multi-plate 3MF offline. A printer and a ChatGPT account are optional.

[Install on Ubuntu](#install-on-ubuntu-2404) · [Try the sample](#try-the-spice-rack) · [Other platforms](#other-platforms) · [What changed](CHANGELOG.md)

![Five numbered spice rack pins and the dimensions of Pin 3 in Layerwork](docs/evidence/spice-rack.png)

## What you can do

- **Try a different design.** Branch a checkpoint to experiment with every part and plate while keeping the original.
- **Plan colors from your shelf.** Use the same inventory across projects. Assign a spool to a part, split it into color bands or add an inlay.
- **Ask for an edit.** The optional Assistant can propose changes using the selected model and your project context. [See what goes with a message](docs/chatgpt.md#what-leaves-the-computer) before sending.
- **Prepare multiple plates.** Review fit and AMS Lite slots together, then open a single editable 3MF in Bambu Studio for slicing.

| Shared filament library | Assistant and design workspace |
| --- | --- |
| [![Shared filament library in the desktop app](docs/evidence/shared-filament-shelf.png)](docs/evidence/shared-filament-shelf.png) | [![Assistant alongside the design](docs/evidence/assistant-direct.png)](docs/evidence/assistant-direct.png) |

<details>
<summary>Original design previews</summary>

These two early design studies show the project picker and Studio review. The screenshots above show the running app.

![Project creation design preview](docs/design/create-project.png)
![Two-plate review design preview](docs/design/studio-review.png)

</details>

## Install on Ubuntu 24.04

Use `layerwork_0.13.0_amd64.deb` on a 64-bit Intel or AMD computer. Look in [GitHub Releases](https://github.com/mahaker1219/layerwork/releases) for published packages, or [build from source](docs/testing.md#build-from-source). Open a terminal in the folder containing the package. For a local build, run `cd dist` first.

These commands give Ubuntu’s package installer a temporary copy it can read while keeping your home folder private.

```sh
(
  set -e
  layerwork_deb=$(mktemp /tmp/layerwork.XXXXXXXXXX.deb)
  trap 'rm -f -- "$layerwork_deb"' EXIT
  cp ./layerwork_0.13.0_amd64.deb "$layerwork_deb"
  chmod 0644 "$layerwork_deb"
  sudo apt install "$layerwork_deb"
)
```

Press **Super**, search for **Layerwork**, and click the stacked-plate icon. Right-click its dock icon and choose **Pin to Dash** to keep it there. You can also launch it by typing `layerwork` in a terminal. The offline guide is in `/usr/share/doc/layerwork/README.md`. To uninstall, run `sudo apt remove layerwork`.

If APT previously reported “Download is performed unsandboxed as root,” check `layerwork --version`. If it prints `0.13.0`, you can use the app immediately. [What the APT notice means](docs/testing.md#troubleshooting)

Install Bambu Studio separately if you want to open plates there. Layerwork can create projects and save 3MF files offline. The tested Studio version is 02.09.02.65. [Studio download and compatibility record](docs/studio.md)

### Upgrading without losing your data

Save any changes in **Settings**, choose **Remember path** for Studio, and close Layerwork. Install the newer package over the existing one, then launch Layerwork as the same Ubuntu user. Keep your usual home folder, XDG directories and desktop keyring. Projects, inventory and saved preferences stay in place.

Open **Settings → Manage account** to check your saved ChatGPT account and model. If 0.7.1 reported an unreadable keyring record, choose **Continue with ChatGPT** once after upgrading. Layerwork keeps the original record and saves the new sign-in separately. Leave your keyring entries in place. If an older installation had several accounts, choose one once. [Where your data lives and what to check if something looks missing](docs/recovery.md#upgrading-an-existing-library)

## Other platforms

These builds are for early testing. [Homebrew installation](docs/homebrew.md) requires Git access to this repository while it is private.

- **Homebrew on Linux or Apple Silicon macOS 15 and later**

  ```sh
  brew tap mahaker1219/layerwork https://github.com/mahaker1219/layerwork.git
  brew trust --formula mahaker1219/layerwork/layerwork
  brew install mahaker1219/layerwork/layerwork
  layerwork --version
  ```
- **macOS** — Open `Layerwork-0.13.0-macos-arm64.dmg` and drag Layerwork into Applications. The test build is signed locally and has no Apple notarization. macOS may prevent it from opening.
- **Windows x64** — Install [Git for Windows](https://gitforwindows.org/), run `Layerwork-0.13.0-windows-x86_64-setup.exe`, then search for Layerwork in Start. The installer is unsigned. Check the release checksum and source before running it. Layerwork has no WinGet or Scoop listing yet.

Windows and macOS support saved photos and phone transfers. Use Linux for direct webcam capture and video frame selection. [Platform details and release checks](docs/releases.md)

## Try the spice rack

1. Open **Projects** with **Alt+6** and choose **Spice rack sample**. Layerwork creates your own editable copy. You can try it without a printer, a ChatGPT account or Bambu Studio.
2. On plate 1, click a pin or its thumbnail. Compare the 8.7–9.1 mm shanks. Pin 3 is the 8.9 mm control. Open **Inlay · Honey**, choose **Shoulder ring** and inspect the preview. Choose **Discard** to keep the number.
3. Switch to **Plate 2** to see six end clips. Press **Alt+S** or choose **Open in Studio**. Check that [both plates are selected](docs/evidence/spice-review.png) and fit the A1. The example assignments use Lagoon in A1 and Honey in A3. They leave your stock and saved trays alone.
4. Choose **Save 3MF only**. In [Export history](docs/evidence/export-history.png), you can open the editable file in Studio or reproduce it later. Expand **File details** if you need to share the file.

To launch Studio from Layerwork, use **Studio settings → Locate Studio** in the review and select your executable or AppImage. Choose **Remember path**. **Generate and open** makes a new project file and opens it in Studio. Check the real trays, temperatures, supports, purging and prime tower before slicing. Layerwork never starts a print. [See both plates in Studio](docs/studio.md#two-plates-from-the-spice-rack-sample)

## Start a project

Choose **Create new**, give the project a name and choose your printer. [Start with a blank plate, an idea, a reference, a model, a search or a checkpoint](docs/evidence/project-start.png). Layerwork creates the folder for you. Return to **Projects** to reopen your work by name.

The default location is `~/Documents/Layerwork`. To change it once for future projects, edit [**Settings → Project storage → Default project location**](docs/evidence/project-settings.png) and choose **Save changes**. Existing projects stay in place. Use **Projects → Project name → Rename** to rename a managed project and its folder together. If a name is taken, the app adds a number.

**Save checkpoint** records a version you can come back to. **Projects** also lets you make an independent copy, archive old work or back up the project together with your shared filament library. [Manage projects, backups and recovered copies](docs/recovery.md)

## Work with parts and plates

- **Import a part.** Press **Alt+5** for a [local STL, 3MF or STEP file](docs/import.md#bring-in-a-model), [MakerWorld or Thingiverse](docs/discovery.md). Drop a file, paste a link or use **Open copied link**. STL files default to millimeters. Open **STL options** for other units. Each project supports up to one million triangles across all plates.
- **Design a part.** On a blank plate, choose **Create a part**. Start with a pin, clip, box, sphere, cylinder or closed sketch. Open **Parts on plate → … → Part tools** for placement, alignment and cuts. Preview changes and apply the ones you want. [Modeling guide](docs/modeling.md)
- **Inspect the model.** Drag to orbit, middle-drag to pan and scroll to zoom. Click the view cube for a straight-on view. With the view focused, press **F** to fit the selection or **Home** to reset.
- **Arrange parts.** Select a part and choose **Move**, **Duplicate** or **Delete**. Drag in the top view to place the part. Change **Scale** to resize it uniformly. Fold **Dimensions** to leave just the percentage visible. [Placement and scaling](docs/modeling.md#place-and-scale-a-part)
- **Add a plate.** Choose **+** beside the plate selector. To move a part, return to its plate, select it and choose **Plate → Manage plates → Move selection to plate 2**. [Try three plates](docs/testing.md#try-three-build-plates)
- **Branch the whole project.** Use **+** beside **Branches**. If you have a draft, Layerwork offers to save a checkpoint first. The new branch starts with every plate, part and color from that checkpoint. Select an earlier checkpoint to inspect it, then **Back to latest** to resume your work.
- **Bring work back to main.** Right-click a branch or open its **…** menu and choose **Merge into main**. Resolve any conflicts, check each plate, then confirm. You can [delete and restore branches](docs/recovery.md#merge-delete-or-restore-a-branch) from the same project.
- **Export together.** In **Open in Studio**, toggle individual plates or choose **Select all**. Combine up to 36 populated plates with one printer, compatible settings and up to four filament revisions. A single material can use the external spool.

## Use your own filaments

Press [**Alt+2**](docs/evidence/shared-filament-shelf.png) on the start screen or in any project. Your spools, labels, print tests and AMS Lite tray plans are shared across projects for your desktop account. Changing the project location, switching branches or opening a recovery keeps the same shelf. Saved designs keep their original colors.

1. Select **Filaments → Add new**. Enter a name, color and print settings, then choose **Save reviewed profile**. To work from a packaging photo, choose **Scan** and check each suggested field before saving. [Review photos and video stills](docs/media.md)
2. Under **Inventory**, mark your spools **In stock** and choose **Save stock**. In **AMS Lite trays**, record the spools loaded for each printer. These are your local notes.
3. In **Models**, select a part and open its material menu for a single color. For stripes, choose **Parts on plate → … → Split into colors**. Check the preview, choose **Apply preview**, then save a checkpoint.

If a spool is missing from the shelf, check **Inventory** for out-of-stock and archived spools. You can also [recover missing filaments from a backup](docs/recovery.md#back-up-and-restore-in-layerwork).

[See the filament shelf](docs/evidence/filament-shelf.png) · [Link two filaments for a pin](docs/modeling.md#number-a-pin-or-add-a-ring) · [Color a part](docs/modeling.md#color-a-part)

## Add photos from your phone

Open the paperclip in **Assistant** or choose **Filaments → Scan**. Select **Phone camera** and scan the QR code on a trusted private network. Take several photos or [choose a group from your library](docs/evidence/phone-batch.png). Tap **Send** once for the whole selection. One code works for one transfer of up to eight pictures and expires after three minutes.

Check each thumbnail on your computer. Choose **Crop** to send just the area you need or **Remove** to leave out a photo. [Phone setup and troubleshooting](docs/media.md#take-a-photo-with-a-phone)

## Use the AI assistant

Open **Assistant** with **Alt+3**. Choose **Connect ChatGPT**, sign in and select a model. Use the same message box for questions, photos, design changes and branch requests. For example, try “Create a new branch and make a snap-in hook on plate 2 for the panel on plate 1.” Check the proposed fit before printing.

**Enter and the send arrow send immediately.** Use **Shift+Enter** for another line. Each message includes recent conversation, project details across plates, materials, print settings, history, test notes and the photos or frames you attach. Skip sensitive projects.

Review proposed edits before applying them. Requests can use your plan or credits. Live sign-in and inference still need verification. [Account setup and privacy](docs/chatgpt.md) · [Ask for a color change or split](docs/chatgpt.md#ask-for-a-color-change) · [If your design did not change](docs/chatgpt.md#if-a-message-did-not-change-the-design)

**Troubleshooting an action or a reply?** Choose **Settings → Debug logs → Start logging**, repeat the action, then stop logging. Check **Problems** for an error or **Chats → Steps** for the outcome of a request. [Copy a single exchange or share results without chat](docs/debug-logs.md). Logging is off by default. While it is on, new messages and replies are saved in plain text on this computer across projects and restarts.

**ChatGPT weekly** above the prompt shows the percentage of your account’s weekly **Codex** allowance used. Choose **Check via Codex** with the [Codex CLI](https://developers.openai.com/codex/cli/) installed and signed in to ChatGPT. Click the reading to see the remaining allowance and reset time or to stop checking. Other ChatGPT limits can differ. [How weekly usage works](docs/chatgpt.md#weekly-usage)

## Try the four-color pencil cup

On Ubuntu, paste this into a terminal to open a sample project. It creates a temporary library with four example spools and its own A1 tray assignments. Your usual inventory stays separate.

```sh
(
  set -e
  demo=$(mktemp -d)
  export XDG_DATA_HOME="$demo/data"
  echo "Demo folder is $demo"
  layerwork color-demo "$demo/Pencil cup" "$demo/output"
  layerwork gui "$demo/Pencil cup"
)
```

1. In **Models**, rotate the striped cup on plate 1. Switch to plate 2 to see the blue tray, then return to plate 1.
2. Select **Part → Edit color bands**, then **2 → X → Equal**. Choose Cobalt and Lagoon. Select **Preview colors** to see [the cup split down the middle](docs/evidence/cup-two-colors.png). Choose **Discard** to keep the four stripes.
3. Choose **Open in Studio → Select all**. Check the four assignments and select **Save 3MF only**. One file contains both plates. [See the result in Bambu Studio](docs/evidence/studio-color-prepare.png)

## Check your installation

Open **Settings** or run `layerwork --version` and look for `0.13.0`. Try the [spice rack](#try-the-spice-rack), then close and reopen Layerwork. Select the project by name and open **Alt+S → Export history** to find the saved file.

Use **Alt+1** through **Alt+6** for Models, Filaments, Assistant, History, Import part and Projects. **Alt+S** opens Studio review.

[Testing and troubleshooting](docs/testing.md) · [Verified features and known limits](docs/acceptance.md) · [Changelog](CHANGELOG.md)

## License

Layerwork is independent of Bambu Lab and OpenAI. The Layerwork software uses the [Apache License, Version 2.0](LICENSE). See the [notices](NOTICE) and [third-party licenses](docs/licenses/README.md).
