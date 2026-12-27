<p align="left"><img src="packaging/layerwork.svg" width="72" height="72" alt="Layerwork’s layered L and gold filament dot"></p>

# Layerwork

> [!WARNING]
> **Under construction.** Only Ubuntu 24.04 (amd64) has been tested on a desktop. Windows and macOS builds are experimental. Keep a backup of important projects.

Layerwork is a desktop app for designing parts and preparing prints for Bambu Studio. Make a part or import one, try a different fit or color, and save the whole project as a checkpoint. You can design, compare revisions and export a multi-plate 3MF offline. A printer and an assistant account are optional.

[Quickstart](quickstart.md) · [Installation](installation.md) · [Homebrew](docs/homebrew.md) · [What changed](CHANGELOG.md) · [Chat on Matrix](https://matrix.to/#/%23layerwork:matrix.org)

New to Layerwork? Choose [**Help**](docs/evidence/kiln-help.png) just above **Settings** or press **F1** for a guided tour from a blank plate to your first 3MF.

![Five pin sizes on a build plate, with branch history and the selected pin’s dimensions and material](docs/evidence/kiln-project.png)

## What you can do

- **Try a different design.** Branch a checkpoint to experiment with every part and plate while keeping the original.
- **Plan colors from your shelf.** Use the same inventory across projects. Assign a spool to a part, split it into color bands or add an inlay.
- **Ask for an edit.** The optional Assistant can propose changes using the selected model and your project context. [See what goes with a message](docs/chatgpt.md#what-leaves-the-computer) before sending.
- **Prepare multiple plates.** Check the fit, parts and colors on all your plates together. Choose which plates to include in one editable 3MF for [Bambu Studio or PrusaSlicer](docs/studio.md).

| Shared filament library | View all plates |
| --- | --- |
| [![A spool with nozzle and bed temperatures](docs/evidence/kiln-shelf.png)](docs/evidence/kiln-shelf.png) | [![The build plate overview with a four-color pencil cup and a separate tray](docs/evidence/plate-overview.png)](docs/evidence/plate-overview.png) |

[Create a project](docs/evidence/kiln-create.png) · [Compare models](docs/evidence/kiln-import.png) · [Preview an Assistant edit](docs/evidence/kiln-assistant.png) · [Set printer defaults](docs/evidence/kiln-settings.png)

## Set up future projects

- **Project location.** Open [Settings](docs/evidence/kiln-settings.png), edit **Locations → Default project location** and choose **Save changes**. Layerwork starts with `~/Documents/Layerwork`. It creates and renames project folders for you. Existing projects stay where they are.
- **Slicer locations.** In **Settings → Export**, choose Bambu Studio or PrusaSlicer and use **Browse** to choose the executable, or enter its path. Choose **Auto** to return to automatic detection. **Save changes** applies the location to future launches.
- **Geometry memory.** In **Settings → Advanced**, drag the [memory gauge](docs/modeling.md#geometry-memory) to adjust the triangle limits for solid edits on this computer. Choose **Automatic** to use a share of physical RAM.
- **Printer defaults.** Choose from [16 Bambu Lab and nine Prusa configurations](docs/printers.md), your nozzle diameter (0.2, 0.4, 0.6 or 0.8 mm) and the [build surface](docs/evidence/build-surfaces.png). Save each printer’s settings. Existing projects keep their hardware. [Plate sizes and surfaces](docs/printers.md#plate-sizes)
- **Projects.** Press **Alt+6** to [rename a project](docs/evidence/manage-project.png), copy a checkpoint or archive old work. You can [back up a project and the shared library together](docs/recovery.md).

## Work with parts and plates

- **Import a part.** Press **Alt+5** to choose [local STL, 3MF or STEP files](docs/import.md#bring-in-a-model) or search [MakerWorld or Thingiverse](docs/discovery.md). Compare up to six files, pick a plate and double-click a model to preview it. STL files default to millimeters. Open **Direct import → STL options** for other units. Each project supports up to one million triangles across all plates.
- **Design a part.** On a blank plate, choose **Create a part**. Start with a pin, clip, box, sphere, cylinder or closed sketch. Open **Parts on plate → … → Part tools** for placement, alignment and cuts. Preview changes and apply the ones you want. [Modeling guide](docs/modeling.md)
- **Inspect the model.** Drag to orbit, middle-drag to pan and scroll to zoom. Click the view cube for a straight-on view. With the view focused, press **F** for the selection, **Shift+F** for all visible parts or **Home** for the entire plate.
- **Arrange parts.** Select a part and choose **Move**, **Duplicate** or **Delete**. Drag in the top view to place the part. Change **Scale** to resize it uniformly. Fold **Dimensions** to leave just the percentage visible. [Placement and scaling](docs/modeling.md#place-and-scale-a-part)
- **Add a plate.** Choose **+** beside the plate selector. To move a part, return to its plate, select it and choose **Plate → Manage plates → Move selection to plate 2**. [Try three plates](docs/testing.md#try-three-build-plates)
- **See every plate.** Choose [**View all plates**](docs/evidence/plate-overview.png) in Models or in the plate menu. Select a card to open it, or press **Esc** to stay on the current plate. Each preview is sized to show its parts. Check the fit indicator for the actual printer.
- **Branch the whole project.** Use **+** beside **Branches**. If you have a draft, Layerwork [offers to save a checkpoint first](docs/evidence/branch-from-draft.png). The new branch starts with every plate, part and color from that checkpoint. Select an earlier checkpoint to inspect it, then **Back to latest** to resume your work.
- **Merge branches.** Right-click the source branch or open its **…** menu. Choose **Merge into main** or use the arrow to pick [another existing branch](docs/recovery.md#merge-delete-or-restore-a-branch). Resolve conflicts, check the destination and each plate, then confirm.
- **Export together.** In [**Open in Studio**](docs/evidence/kiln-studio.png), toggle individual plates or choose **Select all**. Combine up to 36 populated plates and 32 filament revisions with one printer and process. [Multi-material warnings](docs/evidence/studio-unassigned.png) let you continue with different bed temperatures or unassigned trays. Confirm compatibility, temperatures and tray mapping in Studio before slicing.

## Use your own filaments

Press [**Alt+2**](docs/evidence/kiln-shelf.png) on the start screen or in any project. Your spools, labels and printer tray plans are shared across projects for your desktop account. Changing the project location, switching branches or opening a recovery keeps the same shelf. Saved designs keep their original colors.

1. Open [**Filaments → Add new**](docs/evidence/kiln-method.png). Choose **Enter manually → Enter details** or **Scan a label → Add photos**. The [label scanner](docs/evidence/kiln-scan.png) uses the selected assistant provider. Manual entry works offline.
2. Check the [spool color and temperatures](docs/evidence/kiln-details.png). Use **Range** to enter printed limits and expand **Print settings** for maximum printing speed and flow. If you scanned a label, check the suggested color. A printed code or recognized name takes priority. When a photo shows filament or a swatch, Layerwork can estimate the shade from that area. You can edit the color before saving.
3. Choose [**Review filament**](docs/evidence/kiln-stock.png) → **Save filament**. New spools appear on your shelf immediately. Use **Inventory** for labels and **Filament trays** for loaded spools.
4. In **Models**, select a part and open its material menu for a single color. For stripes, choose **Parts on plate → … → Split into colors**. Check the preview, choose **Apply preview**, then save a checkpoint.

If a spool is missing from the shelf, choose **Inventory → Show archived spools → Restore spool**. You can also [recover missing filaments from a backup](docs/recovery.md#back-up-and-restore-in-layerwork).

[Manage the shelf and archived spools](docs/recovery.md#filament-availability) · [Link two filaments for a pin](docs/modeling.md#number-a-pin-or-add-a-ring) · [Color a part](docs/modeling.md#color-a-part)

## Add photos from your phone

Open the paperclip in **Assistant** or choose **Filaments → Scan**. Select **Phone camera** and scan the QR code on a trusted private network. Take a picture or choose several from your library. Use [**Add more**](docs/evidence/kiln-phone-review.png) for additional shots, then send the group to your computer. One code works for one transfer of up to eight pictures and expires after three minutes.

On your computer, select a thumbnail and choose **Crop** or **Remove**. You can write a question in the same window. **Back** keeps the draft in Assistant. **Send** submits it to the selected provider. [Phone setup and troubleshooting](docs/media.md#take-a-photo-with-a-phone)

Send several views of a part or a single spool together. For a label scan, include a close-up of the printed settings and a view of the filament. Check any missing values before saving. [If Layerwork can’t read a photo reply](docs/media.md#if-layerwork-cant-read-a-photo-reply)

## Use the AI assistant

Open **Assistant** with **Alt+3**. Choose [**ChatGPT, Gemini or Claude**](docs/chatgpt.md), complete sign-in and select a model. Use the same message box for questions, photos, design changes and branch requests. The chat stays with the project as you switch branches and plates. For example, try “Create a new branch and make a snap-in hook on plate 2 for the panel on plate 1.” Check the proposed fit before printing.

**Enter and the send arrow send immediately.** Use **Shift+Enter** for another line. Each message includes recent conversation, project details across plates, materials, print settings, history, test notes and the photos or frames you attach. Skip sensitive projects.

Review proposed edits before applying them. Requests can use your plan or credits. Live sign-in and inference still need verification. [Account setup and privacy](docs/chatgpt.md) · [Ask for a color change or split](docs/chatgpt.md#ask-for-a-color-change) · [If your design did not change](docs/chatgpt.md#if-a-message-did-not-change-the-design)

**Troubleshooting an action or a reply?** Choose **Settings → Diagnostics → Debug logs → Start logging**, repeat the action, then stop logging. Check **Problems** for an error or **Chats → Steps** for the outcome of a request. [Copy a single exchange or share results without chat](docs/debug-logs.md). Logging is off by default. While it is on, new messages and replies are saved in plain text on this computer across projects and restarts.

**ChatGPT weekly** above the prompt shows the percentage of your account’s weekly **Codex** allowance used. Choose **Check via Codex** with the [Codex CLI](https://developers.openai.com/codex/cli/) installed and signed in to ChatGPT. Click the reading to see the remaining allowance and reset time or to stop checking. Other ChatGPT limits can differ. [How weekly usage works](docs/chatgpt.md#weekly-usage)

## More help

CLI sample projects and print-test history are available under `layerwork test --help`. The earlier `tests` and `record-test` commands remain available for existing scripts; new scripts can use `layerwork test list` and `layerwork test record`.

[Quickstart](quickstart.md) · [Installation](installation.md) · [Try the Assistant without signing in](docs/debug-logs.md#try-it-without-signing-in)

Press **F1** to reopen the tutorial at the step you last viewed in this session. On a small screen, choose the [step number](docs/evidence/help-topics.png) to jump to a topic.

Use **Alt+1** through **Alt+6** for Models, Filaments, Assistant, History, Import part and Projects. **Alt+S** opens Studio review.

[Testing and troubleshooting](docs/testing.md) · [Verified features and known limits](docs/acceptance.md) · [Changelog](CHANGELOG.md)

## Community and support

Join [#layerwork:matrix.org](https://matrix.to/#/%23layerwork:matrix.org) to chat directly with the maintainer, ask questions or share what you’re printing.

[Report a bug or suggest a feature](https://github.com/drewhaker/layerwork/issues/new/choose) · [Contribute](CONTRIBUTING.md) · [Code of conduct](CODE_OF_CONDUCT.md)

Keep private projects, photos, chat logs and sign-in links out of public reports. For security issues, use the [private reporting instructions](SECURITY.md).

## Credits

Layerwork was designed and developed with help from [OpenAI Codex](https://openai.com/codex/).

## License

Layerwork is independent of Bambu Lab, Prusa Research and OpenAI. The Layerwork software uses the [Apache License, Version 2.0](LICENSE). See the [notices](NOTICE) and [third-party licenses](docs/licenses/README.md).
