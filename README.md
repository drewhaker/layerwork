<p align="left"><img src="packaging/layerwork.svg" width="72" height="72" alt="Layerwork’s stacked plate logo"></p>

# Layerwork

Explore a part design, keep the variants worth testing, and open an editable plate in Bambu Studio. Layerwork keeps your project and its history on your Ubuntu computer. A saved checkpoint remembers the geometry and material settings used for that plate.

![Five variants of a spice-rack pivot pin on the Layerwork build plate](docs/evidence/workbench.png)

## Install on Ubuntu 24.04

Use the **amd64** package for an Intel or AMD 64-bit computer. Open a terminal in the folder containing the downloaded package. If you built it from this repository, run `cd dist` first. [Build instructions](docs/testing.md)

These commands give Ubuntu’s package installer a temporary copy it can read while keeping your home folder private.

```sh
(
  set -e
  layerwork_deb=$(mktemp /tmp/layerwork.XXXXXXXXXX.deb)
  trap 'rm -f -- "$layerwork_deb"' EXIT
  cp ./layerwork_0.4.0_amd64.deb "$layerwork_deb"
  chmod 0644 "$layerwork_deb"
  sudo apt install "$layerwork_deb"
)
```

Press **Super**, search for **Layerwork**, and click the stacked-plate icon. Right-click its dock icon and choose **Pin to Dash** to keep it there. You can also launch it by typing `layerwork` in a terminal. To uninstall, run `sudo apt remove layerwork`.

If APT previously reported “Download is performed unsandboxed as root,” check `layerwork --version`. If it prints `0.4.0`, you can use the app immediately. [What the APT notice means](docs/testing.md#troubleshooting)

Install Bambu Studio separately if you want to open plates there. Layerwork can create projects and save 3MF files offline. The tested Studio version is 02.09.02.65. [Studio download and compatibility record](docs/studio.md)

## Try the spice rack

1. Open Layerwork, enter a new project folder and select **Create spice rack**. It opens the control pin on the **pivot-pin** branch. **main** holds the imported 220 mm rack and **end-clips** holds six clip samples.
2. Choose **Preview five-pin plate**. Inspect the 8.7–9.1 mm shanks and the 18 mm heads. **Pin 3** is the control. Select **Apply preview**, enter a checkpoint message, then choose **Commit changes**.
3. In **Filaments → Add manually**, enter the name, family, color and temperatures from a material you intend to use. Save the profile, select a part and assign the profile. Commit your assignments. The preloaded PLA values are a demonstration.
4. Select **Open in Studio**. Review the checkpoint, printer and spool assignment. For a test without Studio choose **Save 3MF only**. To open the project, browse to your Studio executable or AppImage and choose **Generate and open**. Confirm physical slots and settings in Studio before you slice.
5. Close and reopen the project. Under **Open in Studio → Export history**, choose **Reproduce 3MF** to regenerate a plate from its recorded inputs. After trying a physical pin, use **Record physical test** on its checkpoint to save the outcome and an optional photo.

To see a fit error, switch to **main** and review its plate on the **A1 mini**. Its 220 mm width exceeds the nominal bed by 40 mm. Choosing the A1 again restores the valid handoff.

## Test a two-color pin

1. Select an upright pin on **pivot-pin**. In **Filaments**, choose **Try PLA+ and Silk PLA** to add two example profiles. You can also choose **Add manually** to enter your own label and settings.
2. Under **Body + inlay**, check both nozzle temperatures. The example bed ranges overlap at 55–60 °C. The proposed 55 °C and 40 mm/s outer wall need your review. Confirm the shared settings and save the link.
3. Choose **One-pin test**, then **Apply preview**. Commit the draft. In **Open in Studio**, review the checkpoint and map the body to A1 and the 0.6 mm shoulder inlay to A3. Use **Save 3MF only** to inspect it without launching Studio.
4. After a physical test, select the pin and record the result in **Filaments → Tests**. Confirm tray loading and slice settings in Studio. Adhesion needs testing even when the temperature ranges overlap.

**Processes** keeps speed, height, support, brim and prime tower settings separate from filament revisions. **View or revise** preserves the old profile and the tests that used it. Use **Tower test** to keep competing temperature readings until you know which band to confirm.

## Use the AI assistant

Open **AI assistant**. To check your ChatGPT plan’s Codex weekly allowance, select **Check via Codex** with the [Codex CLI](https://developers.openai.com/codex/cli/) installed and signed in. You'll see the percentage used, the amount left and the reset countdown when available. **Stop** ends automatic refresh. [How weekly usage works](docs/chatgpt.md#weekly-usage)

To ask for a design change, select a part and describe the change under **Model**. Use **Review request** to check exactly what you’re sharing. Choose **Continue with ChatGPT**, select an eligible model and approve sending the request. Review the proposed edit before applying it. Eligible requests may use your plan or credits. Live sign-in and model access still need verification. [Account setup and privacy](docs/chatgpt.md)

Use **Scan label** for filament packaging, or **From photo** for a design reference. You can crop photos or select stills from a video locally. Only approved stills travel with a request. Check each label field before saving. [Media guide](docs/media.md)

## Work with your own part

Choose **Create blank project** and open **Import & search**. You can choose a local file or [search MakerWorld or Thingiverse](docs/discovery.md) in your browser and record the creator and terms. For a binary or ASCII STL, enter millimeters per file unit (`1` for millimeters, `25.4` for inches). STEP and 3MF files carry their own units. Choose **Review import** and check dimensions and conversion warnings, then apply or discard the preview. [Import guide](docs/import.md)

You can also choose **Create part** to make a block, sphere, cylinder, pin or clip, or extrude a closed sketch. Edit dimensions, move parts, align or cut them, and preview a new arrangement across plates. **Undo** and **Redo** are available while you edit a draft. [Modeling guide](docs/modeling.md)

Use the part buttons or click geometry to select it. Drag to orbit, middle-drag to pan, and scroll to zoom. **Fit selection** centers the camera on a part.

Under **History**, choose a checkpoint, branch or tag. Compare earlier geometry in blue with the current plate, copy a part, or restore all the plates into a draft. Use **Projects** to rename, duplicate, archive or back up a project. The opening screen lists recent and archived projects.

Projects are ordinary local Git repositories. The material library and managed exports live under `${XDG_DATA_HOME:-~/.local/share}/layerwork`. Use the backup command to include drafts, observations, profiles and export history when moving to another computer. [Backup and recovery](docs/recovery.md)

## Test this release

Run these checks from a source checkout with the pinned Rust toolchain installed.

```sh
cargo test --workspace --locked
./scripts/smoke-test.sh
./scripts/check-link.sh
```

The smoke test creates a project, commits five pins, exports, backs up, restores and compares the reproduced 3MF byte for byte. It uses a temporary directory. For desktop checks, troubleshooting and the remaining design milestones, see the [testing guide](docs/testing.md), [acceptance matrix](docs/acceptance.md) and [changelog](CHANGELOG.md).
