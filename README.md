<p align="left"><img src="packaging/layerwork.svg" width="72" height="72" alt="Layerwork’s stacked plate logo"></p>

# Layerwork

Design 3D parts on Ubuntu, try colors from your filament shelf and open your build plates together in Bambu Studio. Save a checkpoint to keep every plate, part, color and print setting together. You can design, save and export offline.

![Layerwork showing five numbered spice rack pins and the dimensions of Pin 3](docs/evidence/spice-rack.png)

## Install on Ubuntu 24.04

Use the **amd64** package for an Intel or AMD 64-bit computer. Open a terminal in the folder containing the downloaded package. If you built it from this repository, run `cd dist` first. [Build instructions](docs/testing.md)

These commands give Ubuntu’s package installer a temporary copy it can read while keeping your home folder private.

```sh
(
  set -e
  layerwork_deb=$(mktemp /tmp/layerwork.XXXXXXXXXX.deb)
  trap 'rm -f -- "$layerwork_deb"' EXIT
  cp ./layerwork_0.8.0_amd64.deb "$layerwork_deb"
  chmod 0644 "$layerwork_deb"
  sudo apt install "$layerwork_deb"
)
```

Press **Super**, search for **Layerwork**, and click the stacked-plate icon. Right-click its dock icon and choose **Pin to Dash** to keep it there. You can also launch it by typing `layerwork` in a terminal. The offline guide is in `/usr/share/doc/layerwork/README.md`. To uninstall, run `sudo apt remove layerwork`.

If APT previously reported “Download is performed unsandboxed as root,” check `layerwork --version`. If it prints `0.8.0`, you can use the app immediately. [What the APT notice means](docs/testing.md#troubleshooting)

Install Bambu Studio separately if you want to open plates there. Layerwork can create projects and save 3MF files offline. The tested Studio version is 02.09.02.65. [Studio download and compatibility record](docs/studio.md)

### Upgrading without losing your data

Save any changes in **Settings**, choose **Remember path** for Studio, and close Layerwork. Install the newer package over the existing one, then launch Layerwork as the same Ubuntu user. Keep your usual home folder, XDG directories and desktop keyring. Projects, inventory and saved preferences stay in place.

Open **Settings → Manage account** to check your saved ChatGPT account and model. If an older installation had several accounts, choose one once. [Where your data lives and what to check if something looks missing](docs/recovery.md#upgrading-an-existing-library)

## Try the spice rack

1. Open **Projects** with **Alt+6** and choose **Spice rack sample**. Layerwork creates your own editable copy. You can try it without a printer, a ChatGPT account or Bambu Studio.
2. On plate 1, click a pin or its thumbnail. Compare the 8.7–9.1 mm shanks. Pin 3 is the 8.9 mm control. Open **Inlay · Honey**, choose **Shoulder ring** and inspect the preview. Choose **Discard** to keep the number.
3. Switch to **Plate 2** to see six end clips. Press **Alt+S** or choose **Open in Studio**. Check that [both plates are selected](docs/evidence/spice-review.png) and fit the A1. The example assignments use Lagoon in A1 and Honey in A3. They leave your stock and saved trays alone.
4. Choose **Save 3MF only**. In [Export history](docs/evidence/export-history.png), you can open the editable file in Studio or reproduce it later. Expand **File details** if you need to share the file.

To launch Studio from Layerwork, use **Studio settings → Locate Studio** in the review and select your executable or AppImage. Choose **Remember path**. **Generate and open** makes a new project file and opens it in Studio. Check the real trays, temperatures, supports, purging and prime tower before slicing. Layerwork never starts a print. [See both plates in Studio](docs/studio.md#two-plates-from-the-spice-rack-sample)

## Start a project

Choose **Create new**, give the project a name and choose your printer. [Start with a blank plate, an idea, a reference, a model, a search or a checkpoint](docs/evidence/project-start.png). Layerwork creates the folder for you. Return to **Projects** to reopen your work by name.

The default location is `~/Documents/Layerwork`. To change it once for future projects, edit **Settings → Project storage → Default project location** and choose **Save changes**. Existing projects stay in place. Use **Projects → Project name → Rename** to rename a managed project and its folder together. If a name is taken, the app adds a number.

**Save checkpoint** records a version you can come back to. **Projects** also lets you make an independent copy, archive old work or back up the project together with your shared filament library. [Manage projects, backups and recovered copies](docs/recovery.md)

## Work with parts and plates

- **Import a part.** Press **Alt+5** to [try the included examples](docs/import.md#try-an-example-offline), drop in an STL, 3MF or STEP file, or [search MakerWorld or Thingiverse](docs/discovery.md). For an STL in millimeters, use `1` mm per unit. For inches, use `25.4`.
- **Design a part.** On a blank plate, choose **Create a part**. Start with a pin, clip, box, sphere, cylinder or closed sketch. Open **Parts on plate → … → Part tools** for placement, alignment and cuts. Preview changes and apply the ones you want. [Modeling guide](docs/modeling.md)
- **Inspect the model.** Drag to orbit, middle-drag to pan and scroll to zoom. Click the view cube for a straight-on view. With the view focused, press **F** to fit the selection or **Home** to reset.
- **Add a plate.** Choose **+** beside the plate selector. To move a part, return to its plate, select it and choose **Plate → Manage plates → Move selection to plate 2**. [Try three plates](docs/testing.md#try-three-build-plates)
- **Branch the whole project.** Save a checkpoint, then use **+** beside **Branches**. Each branch begins with every plate and part at that checkpoint. Select an earlier checkpoint to inspect it, then **Back to latest** to resume your work.
- **Export together.** In **Open in Studio**, toggle individual plates or choose **Select all**. Combine up to 36 populated plates with one printer, compatible settings and up to four filament revisions. A single material can use the external spool.

## Use your own filaments

Press [**Alt+2**](docs/evidence/shared-filament-shelf.png) on the start screen or in any project. Your spools, labels, print tests and AMS Lite tray plans are shared across projects for your Ubuntu user. Changing the project location, switching branches or opening a recovery keeps the same shelf. Saved designs keep their original colors.

1. Select **Filaments → Add new**. Enter a name, color and print settings, then choose **Save reviewed profile**. To work from a packaging photo, choose **Scan** and check each suggested field before saving. [Review photos and video stills](docs/media.md)
2. Under **Inventory**, mark your spools **In stock** and choose **Save stock**. In **AMS Lite trays**, record the spools loaded for each printer. These are your local notes.
3. In **Models**, select a part and open its material menu for a single color. For stripes, choose **Parts on plate → … → Split into colors**. Check the preview, choose **Apply preview**, then save a checkpoint.

If a spool is missing from the shelf, check **Inventory** for out-of-stock and archived spools. You can also [recover missing filaments from a backup](docs/recovery.md#back-up-and-restore-in-layerwork).

[See the filament shelf](docs/evidence/filament-shelf.png) · [Link two filaments for a pin](docs/modeling.md#number-a-pin-or-add-a-ring) · [Color a part](docs/modeling.md#color-a-part)

## Take a photo with your phone

Open the paperclip in **Assistant** or choose **Filaments → Scan**. Select **Use phone camera**, scan the QR code on a trusted private network and [take or choose a photo](docs/evidence/phone-camera.png). Tap **Send photo to Layerwork**. The code expires after one transfer or three minutes.

Review the photo on your computer. Your next ChatGPT message includes the visible crop. Remove it first if you want to keep it local. [Phone setup and troubleshooting](docs/media.md#take-a-photo-with-a-phone)

## Use the AI assistant

Select a part, then open [**Assistant**](docs/evidence/assistant-direct.png) or press **Alt+3**. On the sample’s Pin 3, choose **Try two looser and two tighter pins** for a [local preview](docs/evidence/assistant-pin-preview.png). Apply it to your draft or choose **Discard**.

Choose **Connect ChatGPT**, sign in and select a model. **Enter and the send arrow send immediately.** Each message includes the conversation, the project across plates, materials, print settings, history, test notes and the photos or frames you attach. Use **Expand** for a longer message or reference measurement. Skip sensitive projects.

Review proposed edits before applying them. Requests can use your plan or credits. Live sign-in and inference still need verification. [Account setup and privacy](docs/chatgpt.md) · [Ask for a color change or split](docs/chatgpt.md#ask-for-a-color-change)

**ChatGPT weekly** above the prompt shows the percentage of your account’s weekly **Codex** allowance used. Choose **Check via Codex** with the [Codex CLI](https://developers.openai.com/codex/cli/) installed and signed in to ChatGPT. Click the reading to see the remaining allowance and reset time or to stop checking. Other ChatGPT limits can differ. [How weekly usage works](docs/chatgpt.md#weekly-usage)

## Try the four-color pencil cup

After installation, paste this into a terminal to open a sample project. It creates a temporary library with four example spools and its own A1 tray assignments. Your usual inventory stays separate.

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

Run `layerwork --version` and look for `0.8.0`. Try the [spice rack](#try-the-spice-rack), then close and reopen Layerwork. Select the project by name and open **Alt+S → Export history** to find the saved file.

Use **Alt+1** through **Alt+6** for Models, Filaments, Assistant, History, Import part and Projects. **Alt+S** opens Studio review.

[Testing and troubleshooting](docs/testing.md) · [Verified features and known limits](docs/acceptance.md) · [Changelog](CHANGELOG.md)
