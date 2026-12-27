# Changelog

## 0.34.0-rc1 · 2026-12-27

- Expand **Merge into main** in a branch menu or History tools to choose any other existing local branch. Filter long lists, resolve conflicts against the chosen destination and preview before switching.
- Recheck both branches and assistant permissions at confirmation. Keep the original checkout safe if the destination moves during preparation.
- Show the failed assistant join step and any measurable gap or touching bounds in bed coordinates. Keep placement details out of diagnostic logs.

## 0.33.0-rc1 · 2026-12-27

- Adjust geometry memory in Settings → Advanced. The gauge covers this computer’s full physical RAM and shows estimated input and result triangle limits. Automatic adapts to the device.
- Keep new desktop and assistant edits within the selected limits. Preserve large results as exact meshes for reopening across computers and distinguish memory limits from dense intersections in diagnostics.

## 0.32.0-rc1 · 2026-12-27

- Count only relevant faces when estimating work for repeated joins. Separated copies of detailed mounts can now share one base without losing surface detail.
- Keep the position of a rejected copy in sanitized diagnostics.

## 0.31.0-rc1 · 2026-12-27

- Offer a reusable model, its source and a separate import preview before continuing to design from scratch.
- Calibrate photos locally and confirm knob dimensions before opening the parametric editor. Carry approved concept dimensions into CAD.
- Recheck permissions before assistant checkpoints. Keep unsaved notes isolated when switching projects. See docs/candidates.md for the test sequence.

## 0.30.0-rc1 · 2026-12-27

- Review source and destination mappings for 3MF imports, retain compatible plate assignments and compare an updated source on its own branch.
- Create and edit blocks, cylinders, knobs and slotted pins using validated CadQuery templates. Save the source alongside the part.
- Identify invalid slicer paths by application. The Ubuntu test archive now includes a separate-profile launcher.

## 0.29.0-rc1 · 2026-12-27

- Compare two snapshots with synchronized 3D views and a summary of changes.
- Search three curated model catalogs locally and review downloads with their source and license.
- Ask for help adjusting filament temperatures and follow the highlighted controls.

## 0.28.0-rc1 · 2026-12-27

- Group related assistant checkpoints and browse branch ancestry from the history pane.
- Inspect proposed filament changes, adjust a value or reject the change. Stale proposals require renewed approval.
- Explore three six-position layouts and confirm dimensions before modeling in Describe an idea.

## 0.27.0-rc1 · 2026-12-27

- Keep approved assistant edits on review branches or choose direct checkpoints with undo. Copy and join existing meshes without losing their scale.
- Look up a public article and inspect source links locally.
- Preview a sanitized diagnostic bundle and view local troubleshooting guidance.

## 0.26.0-rc1 · 2026-12-27

- Preview small mesh and placement repairs. Revalidate the proposed copy and checkpoint before applying changes.
- Opt in to local SQLite history and search decisions using FTS5. Notes stay local.
- Check resolved profiles with a headless slicer. Verification is limited to the tested MK4S profile and PrusaSlicer build.

## 0.25.0-rc1 · 2026-12-27

- Review material inputs per physical printer, including advisory MMU and tool assignments.
- Transfer one plate through portable 3MF to OrcaSlicer, Cura or Creality Print after reviewing conversion limits. These three targets are experimental.
- Set task permissions and pin a provider in Advanced AI. Stale approvals cannot move into another editor.

## 0.24.0-rc1 · 2026-12-27

- Review model validation, locate affected parts and see checkpoint validation results.
- Use the export arrow to select a slicer or save a verified standalone 3MF. Repeat your last successful choice across projects.
- Choose an assistant provider and review the connection and billing path before sending. Live account support depends on your provider.

## 0.23.0-rc1 · 2026-12-27

- Register individual printers and retain hardware snapshots in design history. Choose Bambu Lab or Prusa configurations and save separate slicer paths.
- Review inherited color settings, preserve overrides and preview affected filament profiles before applying changes.
- Check local tools and optional desktop integrations from Diagnostics.

## 0.22.0-rc1 · 2026-12-27

- Resize and hide the workspace panes, open projects in separate windows and keep the selected part in view.
- Duplicate complete plates with new IDs. Confirm removal and undo it from the workspace.
- Save global preferences and see the branch, save time and interrupted requests when a project reopens.

## 0.21.0 · 2026-12-26

- Choose **Help** above **Settings** or press **F1** for an illustrated tutorial. Learn how to make a part, save a checkpoint and export a 3MF. Close the tutorial to try a step and reopen it where you left off during the same session.

## 0.20.3 · 2026-12-26

- Edit filament temperature ranges without an additional single-temperature field. Existing calibrated targets and first-layer overrides are retained where possible.

## 0.20.2 · 2026-12-26

- Photo requests in Assistant and Filaments now use ChatGPT’s final answer separately from progress messages. You can send several views together and review one result.
- Label scans keep readable values when ChatGPT marks other text as unknown. If a reply is incomplete or contains unsupported fields, Layerwork keeps the photos available for a manual retry.
- ChatGPT session locks release promptly when a request ends, even if a duplicated file handle remains open.
- Updated the libraries used for ChatGPT sign-in, project IDs, backups and export checksums. Project and backup formats are unchanged.

## 0.20.1 · 2026-12-26

- Find sample projects and print-test history under `layerwork test --help`. Existing print-history scripts using `tests` or `record-test` continue to work.

## 0.20.0 · 2026-12-26

- Choose among 16 Bambu Lab printers in Settings, project creation and Studio review. Each printer keeps its own nozzle, surface and tray plan. Existing A1 and A1 mini projects retain their settings.
- See the actual rectangular build plate and its excluded corner where applicable. Placement, packing, Assistant context and 3MF export use the selected printer’s width, depth and printable height.
- On dual-nozzle printers the preview uses the full plate. Check the reach of each nozzle in Bambu Studio before slicing.

## 0.19.0 · 2026-12-26

- Choose the Bambu Studio executable in **Settings → Locations**. Browse for a program, enter its path or choose **Auto** to restore detection. Layerwork checks a new location before saving it.
- Preview and export projects with multiple materials even when tray assignments are incomplete or filament bed temperatures differ. Check the warnings and confirm the loaded spools, bed temperature and compatibility in Studio before slicing. An incomplete plan leaves saved tray assignments unchanged.
- Keep as many as 32 filament revisions in one editable 3MF, with both temperature stages for each revision. The four physical tray selectors and the four bands per part remain separate controls.

## 0.18.0 · 2026-12-26

- Choose **View all plates** in Models or the plate menu to see every plate in a single grid. Each card shows the parts, assigned filament colors and fit status. Select a plate to open it.
- Browse a draft, a checkpoint or an Assistant proposal without leaving that version. The overview keeps the current plate visible as you resize the window, and Assistant replies can arrive while it is open.

## 0.17.0 · 2026-12-26

- Scan a spool or a color swatch to suggest an editable filament color. A printed color code or recognized name takes priority over a photo estimate. Review the source and change the shade before saving.
- Save a filament directly to the shared shelf. Use **Inventory** to label, archive or restore spools. The filament screens no longer include a stock checkbox or a print test workflow. Existing profiles, calibration evidence and test records are preserved.

## 0.16.1 · 2026-12-26

- Refresh the Layerwork icon with three warm layers and a gold filament dot. The app header, Assistant, phone transfer and desktop launchers now use the same artwork.
- Install the published Homebrew formula with `brew install drewhaker/layerwork/layerwork` on supported Linux and macOS systems.

## 0.16.0 · 2026-12-26

- Introduce the Kiln theme across the desktop, launcher and phone. Burgundy headers, ivory panels, peach selections and terracotta actions keep the colors of your filament and parts visible.
- Open a plate with its visible parts framed together. Press **F** to inspect the selection, **Shift+F** to fit all visible parts or **Home** to see the whole plate. The scale and boundaries follow the camera.
- Keep project setup actions in reach on smaller screens. Compare previews of several local or downloaded models in the import gallery, choose a destination plate and review one model before applying it.
- Add a filament by scanning a label or entering details. Check the color, print settings and stock status together before saving. Linked profiles share one bed control when the values and printed ranges match.
- Review phone photos before transferring them. Crop, remove or add photos on the computer without losing the Assistant draft. The same picker works for filament labels.

## 0.15.0 · 2026-12-25

- Start with your own projects and an empty filament library. Remove sample project and spool shortcuts, the sample observation and the unused starter spool from the shelf. Keep existing projects, user-managed spools, saved revisions, tray assignments and old export receipts.
- Set the nozzle (0.2, 0.4, 0.6 or 0.8 mm) and Bambu build surface separately for A1 and A1 mini in Settings. New projects retain both setups across branch merges, backups, assistant requests and Studio exports. Older checkpoints use their original hardware.
- Edit filament details, temperature ranges and maximum print speed in one form. Check nozzle and bed settings for the first and later layers when they differ. Keep volumetric flow, flow ratio, outer-wall limits and measured K evidence.
- Show which other plates contain proposed changes in Assistant and omit empty plate references in manual previews.
- Scan a box without the account dashboard. Review the extracted values before saving. Require a matching saved process for tests and links, and check outer, inner and first-layer speeds against the filament maximum.

## 0.14.0 · 2026-12-25

- Add multiple photos to a design chat or box scan in one selection. Pair a phone once for up to eight pictures, retake individual photos and crop or remove thumbnails before sending.
- Import from a local file, MakerWorld or Thingiverse. Paste a link, preview a direct model download or pick a new file on return from a catalog. Retain available credits without a manual form. STL units are tucked under STL options.
- Preserve full-resolution meshes up to one million triangles per project and 64 MiB per source file. Preview, save and reopen dense models without automatic simplification. Cuts and color regions retain their own smaller limits.

## 0.13.0 · 2026-12-25

- Merge a project branch into main from its menu or by right-clicking. Review all plates, resolve competing edits and save a two-parent checkpoint that retains source files, materials and both histories.
- Delete inactive branches with a confirmation for unmerged work. Restore a removed branch from History tools, including after a backup and restore.
- Ask the Assistant to open a merge or deletion review. You choose conflict resolutions and confirm the change. Debug logs explain blocked actions without copying branch names into error details.

## 0.12.0 · 2026-12-25

- See the physical edges of your printer’s plate, clearances and a bounded grid when you open a project or import a part.
- Select a part to move or duplicate it by dragging in a top view, center it, or enter offsets. Preview a deletion and undo changes to the draft.
- Fold Dimensions and resize with one percentage. Scaling keeps the part centered, preserves its bottom height and adjusts color bands. The Assistant works in printed dimensions, including cuts on scaled parts.
- Keep your message and the live plate visible together in narrow windows.

## 0.11.0 · 2026-12-25

- Use one Assistant composer for questions, photos, parts and history. Press Shift+Enter for another line. Attach a History comparison for one message.
- Request edits across plates or ask for a new branch and a design together. Review the affected plates, fit and filament checks before applying. Branches keep their own drafts.
- Preview sketches, extrusions, joined features and cuts. Sampled sections of complex parts help estimate openings and wall thickness. Verify critical dimensions before printing.
- Read more specific rejection reasons in optional local debug logs.

## 0.10.2 · 2026-12-25

- Keep exported 3MF files byte-for-byte reproducible on Windows after the ZIP library update. This is the cross-platform replacement for 0.10.1, whose package checks stopped before a release was created.
- Fix a timing issue in the desktop check for replies that arrive after switching plates.

## 0.10.1 · 2026-12-25

- Branch from your draft with **Save checkpoint and create branch**. The original and new branches start with every plate, part, color and import in that checkpoint. Canceling leaves the draft untouched.
- Keep the Assistant conversation when switching plates, branches or checkpoints in one project. A reply for another branch waits for you to return before showing the edit. Applying a change still requires review.
- Find the running version in **Settings**. When a model exceeds the triangle limit, the import message and [debug log](docs/debug-logs.md) now explain how to retry.
- Update 3MF archive checks while preserving byte-for-byte reproduction of existing exports.
- Run [release builds](docs/releases.md) for version tags, run read-only checks on pull requests and scan branch pushes for secrets. Dependabot checks Cargo and GitHub Actions weekly.

## 0.10.0 · 2026-12-25

- Turn on [Debug logs](docs/debug-logs.md) in Settings to trace actions, results and reasons for failures across projects. Logging is off by default. While enabled, it saves new chat messages and replies in plain text on this computer.
- Follow an Assistant request from the selected mode through the response, proposed changes and your decision. See when a request was blocked or when a reply offered an explanation without an edit.
- [Try chat logging with the sample pins](docs/debug-logs.md#try-it-without-signing-in). Local previews show the messages and outcome without sending a request to ChatGPT.
- Review all activity, problems or chats. Copy one exchange with its steps, or copy matching events with or without chat text. Stop logging to keep existing entries, or clear both log files. Layerwork keeps up to 2 MiB and never adds these logs to ChatGPT requests.

## 0.9.0 · 2026-12-25

- [Install Layerwork on Ubuntu or try the experimental desktop builds](README.md). The repository now includes a user guide with app screenshots, the supplied design previews, an Apache 2.0 license and an under-construction notice. Only Ubuntu 24.04 x64 has been tested on a desktop.
- Add a per-user Windows x64 setup program, an Apple Silicon app bundle and [Homebrew installation for Linux and macOS](docs/homebrew.md). New native adapters cover settings, file pickers, opening Studio, STEP and protected ChatGPT storage. On Windows and macOS use saved photos or the phone camera for image input.
- [Check changes for secrets](docs/secrets.md) with a staged pre-commit hook and a full-history CI scan. Exclude local CodeGraph data, worktrees, build products and credential files from version control.
- [Build, test and package releases with GitHub Actions](docs/releases.md). Matching annotated tags prepare a draft using the verified main build and include SHA-256 checksums.

## 0.8.1 · 2026-12-25

- [Keep project locations, the default printer and the Studio path across upgrades](docs/recovery.md#upgrading-an-existing-library). Saving preferences preserves newer fields and makes a local backup before repairing unreadable settings.
- Restore the last ChatGPT account and its chosen model from the keyring. Older installations with multiple registrations ask you to choose once. Each account remembers its own model. Signing out keeps the app signed out after restart. [Account recovery](docs/chatgpt.md#after-an-upgrade)
- Keep local work available during account lookup. Recover a truncated session by signing in again, without clearing the original entry or replaying an unsent message.

## 0.8.0 · 2026-12-25

- [Take a photo with your phone](docs/media.md#take-a-photo-with-a-phone) from the Assistant paperclip or Filaments scanner. Open a one-use QR link on a trusted private network. Take or choose a picture and preview it in the browser before transferring it.
- Each code accepts one photo and expires after three minutes. Leaving the picker stops the receiver. The next message includes the visible crop of any attached photo.

## 0.7.2 · 2026-12-25

- Send [Assistant messages](docs/chatgpt.md) immediately with Enter, the arrow or **Send to ChatGPT**. Include the conversation, plates, parts, materials, history, measurements and attached stills automatically within the provider’s limits. Review proposed changes before applying them.
- Keep label scanning independent of project chat. A canceled or failed send preserves the draft and never retries automatically.
- Fix the unreadable ChatGPT keyring error on Ubuntu. Save complete sessions through Secret Service and verify each write. [Reconnect once if an earlier save was truncated](docs/chatgpt.md#reconnect-after-a-keyring-error).

## 0.7.1 · 2026-12-25

- Open [Filaments](docs/evidence/shared-filament-shelf.png) with **Alt+2** before starting a project. Add, scan or revise profiles, set stock, record print tests and plan AMS Lite trays.
- Use the same inventory across desktop projects, branches, recovered copies and restarts. Projects keep their assigned colors and export history. Changing the default project location leaves your shelf in place.
- [Import missing filaments](docs/recovery.md#back-up-and-restore-in-layerwork) from a recovered copy without replacing current spools or tray plans. Imported spools start out of stock. [Test the shared library](docs/testing.md#check-the-shared-filament-library)

## 0.7.0 · 2026-12-25

- Create, open, rename, duplicate and recover projects by name. [Set the default project location once](docs/recovery.md#manage-projects-by-name). Layerwork manages folders and avoids overwriting an existing name.
- Work in a redesigned [3D workspace](docs/evidence/spice-rack.png) with part thumbnails, a view cube, dimensions, branch history and an Assistant beside the model. Inspect older versions without changing the current draft.
- Start from six project choices or [import one of six included models](docs/evidence/import-gallery.png). Review local files and catalog attribution on the destination plate.
- Browse a [filament shelf](docs/evidence/filament-shelf.png), compare linked profiles, prepare a test pin and choose a shoulder ring or a recessed digit from 1 to 5. Inlays are separate colored solids in Studio.
- Preview pin variants or a branch and tag locally. Keep [weekly Codex usage](docs/chatgpt.md#weekly-usage) above the Assistant prompt and in Settings. Inspect shared colors, images and context before sending a request.
- Review all selected plates and tray assignments together. The [Spice rack sample](docs/evidence/spice-rack.png) exports five numbered pins and six end clips in one editable 3MF. Reopen or reproduce it from export history.
- Checked the sample in [Bambu Studio](docs/studio.md#two-plates-from-the-spice-rack-sample). [Release checks and remaining limits](docs/acceptance.md) · [Five-minute desktop test](docs/testing.md#check-the-desktop-in-five-minutes)

## 0.6.0 · 2026-12-25

- Choose colors from in-stock filament revisions. Search by label, archive a spool and record separate AMS Lite trays for the A1 and A1 mini.
- Preview a single color or divide a part into two to four aligned bands on X, Y or Z. The 3D view, selection, undo, branches, checkpoints and editable Studio export keep the parts together. [Try the pencil cup](docs/testing.md#try-inventory-and-multicolor-parts)
- Ask the assistant to recolor a selected part or split it into bands. Review the shared palette and preview each proposal. Stock is checked again before applying changes. [Color requests](docs/chatgpt.md#ask-for-a-color-change)
- Keep the [weekly Codex percentage](docs/chatgpt.md#weekly-usage) visible when scrolling through AI assistant. Show the amount used, amount left and reset time next to the account controls on wide screens.
- Preserve calibrated profile history, stock and tray confirmations through [backup and recovery](docs/recovery.md). Older projects keep their original exports.
- Verified the [two-plate, four-color project in Bambu Studio](docs/studio.md#one-object-with-four-colors), Ubuntu upgrades, offline guide links, and X11 and Wayland scaling. [Test results and remaining checks](docs/acceptance.md)

## 0.5.0 · 2026-12-25

- Choose one or several build plates from the same checkpoint or draft snapshot. Export up to 36 together in one editable Bambu Studio project. Review each plate’s fit, shared printer, bed settings and AMS slots.
- Added the [three-plate example](docs/testing.md#try-three-build-plates), ordered CLI subsets and an export history that identifies the source plates. Subset exports retain unrelated AMS trays and historical replay preserves today’s plan.
- Branches include every part and plate from the chosen checkpoint. Prevent ambiguous branch and tag names, protect orphaned imports during backup and keep newer designs read-only.
- Highlight affected parts on fit errors, add workspace and camera keyboard controls and restore focus after dismissing a request or a Studio review. Allow cancellation before publishing an export.
- Include an offline guide, release notes and the Linux dependency license list in the Ubuntu package. Remap local build paths in Rust diagnostics.
- Verified native Ubuntu installation, offline menu launch, a direct upgrade from 0.1.0 and repeated Studio checks. See the [acceptance matrix](docs/acceptance.md).

## 0.4.0 · 2026-12-25

- Added optional ChatGPT sign-in, model selection, reviewed requests and typed edit previews. Keep working offline and apply only approved changes.
- Show the ChatGPT plan’s weekly Codex usage and remaining percentage in the assistant pane, with an optional read-only check through the local CLI, a reset countdown and account checks.
- Crop local photos, select video frames, review camera stills and verify extracted label claims. Record provenance for browser-assisted MakerWorld and Thingiverse imports.
- Added offline provider tests and Ubuntu CI. The live usage check passed. Live Layerwork sign-in, model access and physical camera capture still need verification.

## 0.3.0 · 2026-12-24

- Added separate label claims, hardware-specific profile revisions, process revisions, archive controls and test observations. Preserve pending tower candidates until a user confirms a reading.
- Compare both bed ranges and speed limits, test a linked pin on its own plate and review the body and inlay colors in the viewport.
- Confirm per-printer slot plans and open validated multipart projects in Studio. Keep local files for retry and reconcile interrupted exports when reopening.
- Mark process and material overrides for desktop Studio and adjust prime tower placement on both A1 printers. Preserve legacy reproduction for earlier packages.

## 0.2.0 · 2026-12-24

- Import STEP assemblies and nested 3MF components with unit conversion, retained sources, and a review of conversion losses. STEP conversion runs in a separate, cancellable Open CASCADE process.
- Build editable primitives and polygon extrusions. Rotate, align, duplicate, join, cut or split parts. Pack multiple plates with brim and reserved clearance checks.
- Inspect revision overlays, copy parts, restore previous designs into drafts and undo or redo approved changes. A handoff records its selected plate.
- Rename, duplicate, archive, back up or restore projects from the desktop. Upgrade the local SQLite library with a pre-migration backup. Earlier projects remain readable.
- Added command-line model import and an upgrade check in `scripts/check-upgrade.sh` for a previous installation.

## 0.1.0 · 2026-12-24

First local release for Ubuntu 24.04 x86-64.

- Added the native desktop workbench, Layerwork logo, Applications menu entry and Debian installer.
- Added the spice-rack walkthrough, explicit-scale STL import, editable pin dimensions, five-pin and six-clip plates, selection and camera controls.
- Added local Git branches, checkpoints and tags, recoverable drafts, physical test notes and photos, and portable backup and restore.
- Added saved filament revisions, A1 and A1 mini fit checks, manual spool mapping and export history.
- Added fresh editable Studio projects, checksum-checked launch retries and reproduction from immutable inputs. Tested Bambu Studio 02.09.02.65 on Ubuntu with single-spool, dual-material and five-pin plates.

See the [acceptance matrix](docs/acceptance.md) for partial and pending features.
