<p align="left"><img src="packaging/layerwork.svg" width="72" height="72" alt="Layerwork’s stacked plate logo"></p>

# Layerwork

Design parts, try filament colors you have on hand and open one or more editable build plates in Bambu Studio. Layerwork keeps your designs and their history on your Ubuntu computer. A checkpoint remembers the parts, placements, colors and material settings across all your plates.

![A pencil cup with four colored bands and their heights in the Layerwork editor](docs/evidence/color-editor.png)

## Install on Ubuntu 24.04

Use the **amd64** package for an Intel or AMD 64-bit computer. Open a terminal in the folder containing the downloaded package. If you built it from this repository, run `cd dist` first. [Build instructions](docs/testing.md)

These commands give Ubuntu’s package installer a temporary copy it can read while keeping your home folder private.

```sh
(
  set -e
  layerwork_deb=$(mktemp /tmp/layerwork.XXXXXXXXXX.deb)
  trap 'rm -f -- "$layerwork_deb"' EXIT
  cp ./layerwork_0.6.0_amd64.deb "$layerwork_deb"
  chmod 0644 "$layerwork_deb"
  sudo apt install "$layerwork_deb"
)
```

Press **Super**, search for **Layerwork**, and click the stacked-plate icon. Right-click its dock icon and choose **Pin to Dash** to keep it there. You can also launch it by typing `layerwork` in a terminal. The offline guide is in `/usr/share/doc/layerwork/README.md`. To uninstall, run `sudo apt remove layerwork`.

If APT previously reported “Download is performed unsandboxed as root,” check `layerwork --version`. If it prints `0.6.0`, you can use the app immediately. [What the APT notice means](docs/testing.md#troubleshooting)

Install Bambu Studio separately if you want to open plates there. Layerwork can create projects and save 3MF files offline. The tested Studio version is 02.09.02.65. [Studio download and compatibility record](docs/studio.md)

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
2. In **Part details → Edit color bands**, choose **2**, **X** and **Equal**. Choose Cobalt and Lagoon. Select **Preview colors** to see [the cup split down the middle](docs/evidence/color-preview.png). Choose **Discard preview** to keep the four stripes.
3. Choose **Open in Studio → Review checkpoint → All nonempty plates**. Check the four assignments and select **Save 3MF only**. One file contains both plates. [See the result in Bambu Studio](docs/evidence/studio-color-prepare.png)

## Use your own filaments

1. Under **Filaments → Library → Add manually**, enter each spool’s color and settings. In **Inventory**, check **In stock** for the spools you have, add an optional shelf label and choose **Save stock** after making changes.
2. Under **Inventory → AMS Lite trays**, choose the printer, record the spools you loaded and select **Confirm trays**. These are your local notes. Check the physical trays before printing.
3. Select a part in **Models**. Pick a swatch below the plate to preview a single color, or choose **Split into colors** in **Part details** for two to four bands. Check the preview, choose **Apply preview**, then commit your changes.

You can also [ask the AI assistant to recolor a part or divide it into bands](docs/chatgpt.md#ask-for-a-color-change). [Color and inventory guide](docs/modeling.md#color-a-part)

## Try the spice rack

1. Open Layerwork, enter a new project folder and select **Create spice rack**. It opens the control pin on the **pivot-pin** branch. **main** holds the imported 220 mm rack and **end-clips** holds six clip samples.
2. Choose **Preview five-pin plate**. Inspect the 8.7–9.1 mm shanks and the 18 mm heads. **Pin 3** is the control. Select **Apply preview**, enter a checkpoint message, then choose **Commit changes**.
3. In **Filaments → Add manually**, enter the name, family, color and temperatures from a material you intend to use. Save the profile, select a part and assign the profile. Commit your assignments. The preloaded PLA values are a demonstration.
4. Select **Open in Studio**. Review the checkpoint, printer and spool assignment. For a test without Studio choose **Save 3MF only**. To open the project, browse to your Studio executable or AppImage and choose **Generate and open**. Confirm physical slots and settings in Studio before you slice.
5. Close and reopen the project. Under **Open in Studio → Export history**, choose **Reproduce 3MF** to regenerate a plate from its recorded inputs. After trying a physical pin, use **Record physical test** on its checkpoint to save the outcome and an optional photo.

To see a fit error, switch to **main** and review its plate on the **A1 mini**. Its 220 mm width exceeds the nominal bed by 40 mm. Choosing the A1 again restores the valid handoff. [See the five-pin plate](docs/evidence/workbench.png)

## Export several plates together

1. In **Models → Manage plates**, add another plate. Select the original plate, pick a part, then choose **Move selection to plate 2**. Add or arrange more parts as needed.
2. Save a checkpoint. In **History**, a new branch starts with **every plate and part** from the chosen checkpoint. Commit your draft first if you want those changes on the new branch.
3. Choose **Open in Studio → Review checkpoint**. Use **All nonempty plates** or check individual plates. To include a draft without committing it, choose **Review draft snapshot**.
4. Check the fit of each plate. Choose one printer and assign each filament to a different AMS Lite slot. A single filament can use the external spool. Choose **Save 3MF only** or **Generate and open**.

[Preview the handoff](docs/evidence/multi-plate.png) · [Try a ready-made three-plate project](docs/testing.md#try-three-build-plates)

## Test a two-color pin

1. Select an upright pin on **pivot-pin**. In **Filaments**, choose **Try PLA+ and Silk PLA** to add two example profiles. You can also choose **Add manually** to enter your own label and settings.
2. Under **Body + inlay**, check both nozzle temperatures. The example bed ranges overlap at 55–60 °C. The proposed 55 °C and 40 mm/s outer wall need your review. Confirm the shared settings and save the link.
3. Choose **One-pin test**, then **Apply preview**. Commit the draft. In **Open in Studio**, review the checkpoint and map the body to A1 and the 0.6 mm shoulder inlay to A3. Use **Save 3MF only** to inspect it without launching Studio.
4. After a physical test, select the pin and record the result in **Filaments → Tests**. Confirm tray loading and slice settings in Studio. Adhesion needs testing even when the temperature ranges overlap.

**Processes** keeps speed, height, support, brim and prime tower settings separate from filament revisions. **View or revise** preserves the old profile and the tests that used it. Use **Tower test** to keep competing temperature readings until you know which band to confirm.

## Use the AI assistant

Open a project and choose **AI assistant** or press **Alt+3**. Under **Weekly ChatGPT usage**, choose **Check via Codex** with the [Codex CLI](https://developers.openai.com/codex/cli/) installed and signed in to ChatGPT. The meter shows the **weekly Codex allowance** for that account, with the percentage used, percentage left and reset countdown when available. It refreshes every five minutes while this pane is open. Choose **Stop** to clear it. Other ChatGPT limits can differ. [How weekly usage works](docs/chatgpt.md#weekly-usage)

To ask for a design change, select a part and describe the change under **Model**. Use **Review request** to check exactly what you’re sharing. Choose **Continue with ChatGPT**, select an eligible model and approve sending the request. Review the proposed edit before applying it. Eligible requests may use your plan or credits. Live sign-in and model access still need verification. [Account setup and privacy](docs/chatgpt.md)

Use **Scan label** for filament packaging, or **From photo** for a design reference. You can crop photos or select stills from a video locally. Only approved stills travel with a request. Check each label field before saving. [Media guide](docs/media.md)

## Work with your own part

Choose **Create blank project** and open **Import & search**. You can choose a local file or [search MakerWorld or Thingiverse](docs/discovery.md) in your browser and record the creator and terms. For a binary or ASCII STL, enter millimeters per file unit (`1` for millimeters, `25.4` for inches). STEP and 3MF files carry their own units. Choose **Review import** and check dimensions and conversion warnings, then apply or discard the preview. [Import guide](docs/import.md)

You can also choose **Create part** to make a block, sphere, cylinder, pin or clip, or extrude a closed sketch. Edit dimensions, move parts, align or cut them, and preview a new arrangement across plates. **Undo** and **Redo** are available while you edit a draft. [Modeling guide](docs/modeling.md)

Use the part buttons or click geometry to select it. Drag to orbit, middle-drag to pan, and scroll to zoom. **Fit selection** centers the camera on a part. With the view focused, use the arrow keys to orbit, Shift plus arrows to pan, + and − to zoom, Page Up and Page Down to select, F to fit and Home to reset.

Press **Alt+1** through **Alt+6** for Models, Filaments, AI assistant, History, Import & search and Projects. **Alt+S** opens Studio review. **Escape** returns to the previous step. On very small screens, choose a workspace from the menu under the project name.

Under **History**, choose a checkpoint, branch or tag. Compare earlier geometry in blue with the current plate, copy a part, or restore all the plates into a draft. Use **Projects** to rename, duplicate, archive or back up a project. The opening screen lists recent and archived projects.

Projects are ordinary local Git repositories. The material library and managed exports live under `${XDG_DATA_HOME:-~/.local/share}/layerwork`. Use the backup command to include drafts, observations, profiles and export history when moving to another computer. [Backup and recovery](docs/recovery.md)

## Check your installation

Run `layerwork --version` and look for `0.6.0`. Try the [pencil cup](#try-the-four-color-pencil-cup) without connecting a printer. If you have the signed-in Codex CLI, check the [weekly meter](docs/evidence/weekly-usage.png) without sending a prompt.

[Testing and troubleshooting](docs/testing.md) · [Verified features and known limits](docs/acceptance.md) · [Changelog](CHANGELOG.md)
