# Release verification

## 0.20.0 · Printer catalog and upgrades

On Ubuntu 24.04, [Bambu Studio 2.9.2.65](https://github.com/bambulab/BambuStudio/releases/tag/v02.09.02.65) reopened and re-exported all 64 combinations of [printer and nozzle](printers.md) plus the six reference projects. All machine and process IDs matched installed presets. The [comparison](studio.md#repeat-the-checks) passed for every project, including plate dimensions, settings, material assignments and geometry. Studio reported a missing Wayland display in the offline test container. The largest measured vertex shift was 0.000010 mm. Rendered thumbnails and physical prints were outside the scope of this check.

In the desktop, switching from H2D Pro to P1S showed the smaller bed and its [excluded corner](evidence/printer-exclusion.png). The saved block began at X = 18 mm and the 3MF included the 18 × 28 mm exclusion. [Repeat the printer check](testing.md#check-a-printer-change).

The installer upgraded 0.14.0, 0.16.0 and 0.19.0 separately on Ubuntu 24.04. The desktop launcher worked, restored checkpoints reproduced byte-identical exports, and project files, settings and the Studio path survived removal. The 561 standard Rust tests passed. Additional checks covered a dense import, STEP, browser photo transfer and an isolated keyring. The live account test was left off.

## 0.16.1 to 0.19.0 · Desktop workflows

| Version | What we checked on Ubuntu |
| --- | --- |
| 0.16.1 | The launcher, app and packaged icons use the new artwork. |
| 0.17.0 | Offline photo fixtures covered color estimates and manual overrides. Archiving and restoring spools kept the existing revisions. |
| 0.18.0 | The plate overview distinguished a draft from a checkpoint and opened the selected plate. |
| 0.19.0 | The Studio executable preference survived a restart. A four-color export with one unassigned tray retained all colors and recorded the incomplete mapping. |

Hands-on checks used Ubuntu 24.04. Windows and macOS still need desktop testing.

## 0.16.0 · Kiln workspace and guided setup

The Ubuntu workspace passed 522 standard tests. Separate checks covered the [890,880-triangle round trip](import.md#verification), STEP, the keyring upgrade and 18 Python tests for import and packaging. The Ubuntu installer passed checks for the launchers, icons, installed guide links and offline workflows.

In an isolated native Ubuntu desktop session, the [quickstart](../quickstart.md) produced two identical 3MF files across a restart. We compared [six local models](evidence/kiln-import.png), reviewed the sixth and applied a [local five-pin proposal](evidence/kiln-assistant.png) in a separate project. A spool saved out of stock stayed off the shelf after a restart. Restoring it through **Inventory** preserved both temperature ranges. At 1280 × 720, the [details step](evidence/kiln-details.png) kept **Print settings** and the review action within reach with both ranges open.

The browser test sent batches of one, three and eight photos over loopback in Chromium. Hands-on checks used Ubuntu 24.04. They did not cover a physical phone, a live catalog or ChatGPT account, a printer, Windows or macOS. [Repeat the desktop checks](testing.md#try-the-kiln-workflows)

## 0.15.0 · Printer defaults, shared spools and a clean first launch

The Ubuntu workspace passed 504 standard tests. Separate checks covered an [890,880-triangle round trip](import.md#verification), STEP, phone transfers in Chromium, a disposable keyring and 18 packaging tests. Nine targeted app checks and 14 Studio tests passed under Wine. Physical printer settings and hands-on Windows and macOS use still need verification.

In an isolated native Ubuntu session, [a blank project](evidence/blank-project.png) with a block exported with an [empty library](evidence/empty-shelf.png). After restarting, **Reproduce 3MF** created an identical file. With an uncommitted pin on plate 2, [creating a branch](evidence/branch-from-draft.png) saved both plates at the same checkpoint on main and the new branch. A local Assistant preview showed five pin sizes without contacting a provider.

The [single filament form](evidence/add-filament.png) retained both temperature ranges and the speed limit on the [saved spool](evidence/saved-spool.png). Controls remained accessible at 460 × 720. Tests covered both printer setups, inaccessible surfaces, old starter entries, assigned and edited spools, and history after a merge. The 0.10.0 and 0.14.0 upgrade checks preserved checkpoint IDs and reproduced the original 3MF byte for byte before and after backup recovery.

## 0.14.0 · Photo selections, import links and full-resolution geometry

The Ubuntu workspace passed 478 standard tests. The isolated Chromium test sent one photo and a group of photos over loopback. A native Ubuntu chooser selected two files in one action. Tests checked separate crops and removal in both attachment panels and the **Done** control at 460 × 720. A physical phone and a live catalog account were outside these checks.

The native import window showed all three sources at 1,366 × 768, 1,024 × 710 and 460 × 720. The desktop tests followed a pasted listing and a simulated browser download into an import preview. Eight targeted Windows checks and 13 Studio tests ran under Wine.

The [full-resolution round trip](import.md#verification) preserved every vertex and face of an 890,880-triangle STL through draft recovery, checkpointing, 3MF export and reimport. A separate cross-plate import exceeded the budget by one triangle and left the draft and original files alone.

## 0.13.0 · Branch merges and recovery

The Ubuntu workspace passed 452 standard tests. The [merge walkthrough](testing.md#try-a-merge-and-recover-a-branch) covers a right-click on an inactive branch, an explicit conflict choice, a canceled preview, a two-parent checkpoint on main and recovery of a deleted source. An offline chat fixture exercises the same review and verifies that a wrong confirmation name leaves the branch untouched.

Storage tests check for a changed branch tip, missing source bytes, pending drafts and imports, and recovery after reusing a branch name and restoring a backup. Design tests include independently added plates, relocated parts, competing attribution for the same file and filament assignments.

## 0.12.0 · Place, copy, delete and scale parts

The Ubuntu workspace passed 437 standard tests. Seven desktop and geometry checks plus 13 Studio checks also passed under Wine. In an isolated native window at 460 × 720, the build plate, usage indicator and multiline chat stayed visible together. The typed message survived switching back to 1366 × 768.

[Placement checks](testing.md#test-placement-and-scaling) covered a cancelled move, dragging, duplication, removal, undo, percentage edits and reopened exports. An Assistant proposal scaled a 75% block to 200% and cut a 10 mm slot. Measurements from the result confirmed a 10 mm opening.

## 0.11.0 · One Assistant across plates and branches

The Ubuntu workspace passed 422 standard tests. The [design conversation checks](testing.md#test-a-design-conversation) use an offline provider. The desktop test measured a slotted mesh on plate 1, proposed a printable-side hook on plate 2 and saved both plates on a new branch after approval. Switching back to main showed the original panel and an empty second plate.

Additional cases cover mismatched part IDs, stale branch tips, detached features, per-plate stock restrictions, a fifth filament on an earlier plate, fit warnings across plates, multiline Enter behavior and one-message comparisons. These checks do not measure provider response quality, physical connector fit or strength.

## 0.10.2 · Cross-platform receipt replay

The Windows runner caught a ZIP producer field that differed from the bytes used by earlier Layerwork exports. The exporter now writes the same metadata on each operating system. Standalone, dual-material and inlaid fixtures retain the original expected digests. The delayed Assistant check waits until the Discard button is visible before clicking. The 0.10.1 tag is retained for traceability and has no GitHub release.

## 0.10.1 · Branches and Assistant continuity

The Ubuntu workspace passed 408 standard tests and strict Clippy. Separate checks covered the isolated keyring, STEP, phone uploads in Chromium and replay of 0.10.0 exports after restoration. A three-plate export from 0.10.0 reproduced byte for byte after the ZIP reader upgrade.

The [navigation checks](testing.md#check-branching-and-chat-continuity) used delayed offline replies. A plate switch preserved the target of a pending edit. A branch switch preserved an unsent message and let the user return to the original branch to review a reply without another send. The running version appeared under **Settings** on 1586 × 992 and 1024 × 710 virtual Ubuntu displays.

## 0.10.0 · Debug logs and chat text

The Ubuntu workspace passed 404 standard tests. Six checks that need extra tools or fixtures are separate. The isolated checks covered STEP import, GNOME Keyring, mobile Chromium on loopback, Studio fixtures and project upgrades. Clippy passed for Ubuntu, Windows x64 (GNU) and Apple Silicon. Under Wine, 50 Windows tests passed for diagnostics and the desktop workflows that use them.

In a disposable Ubuntu 24.04 profile, logging started off. The [log viewer](evidence/debug-logs.png) showed why an empty project name failed and gave the successful retry a separate action ID. An attempt without a working keyring recorded the reason and kept the unsent message out of the logs. The [Assistant notice](evidence/chat-logging-notice.png) appeared when logging was enabled.

After closing the Ubuntu window with a pending [sample pin preview](evidence/debug-offline.png), **Chats** showed both messages and the reason the preview was canceled. The local branch and tag check linked approval and discard to the correct questions without saving names or revision IDs.

Offline ChatGPT fixtures verified the submitted question, visible reply, proposed edit and discard. When an **Ask** reply tried to add a part, the log identified the rejection and the draft stayed unchanged. The rejected response body was excluded. These checks used synthetic messages. Live sign-in and inference remain untested.

The [Chats view](evidence/debug-chats.png) grouped these offline exchanges at 1,586 × 992 and 1,024 × 710. The isolated desktop clipboard contained only the selected exchange after **Copy this chat**. Copying all four exchanges included seven messages with chat and none without it. With two windows open, deleting a stopped log in one cleared the file and disabled copying in the other. Logs remained separate from later requests, project backups and restored copies.

On Ubuntu, 120 repetitions of the concurrent writer, temporary lock and stalled writer tests passed. A message survived a 60 ms delay while another window held the lock. A persistent lock left the existing log and the logging preference unchanged.

## 0.9.0 · Native packages and GitHub releases

A Homebrew build in an isolated Ubuntu 24.04 environment installed the GUI and STEP helper, reopened a two-part STEP checkpoint and produced a bottle. Its hash and source revision matched the Homebrew metadata. A second, offline Ubuntu container opened the installed application in a 1440 × 900 Xvfb display. The package tests cover an isolated profile and keep personal data out of screenshots.

The Ubuntu workspace passed 359 standard tests, including a check that an aliased folder gives the same 3MF path in the journal and the export result. Fresh Ubuntu 24.04 installation and direct upgrades from 0.7.1 and 0.8.1 passed in disposable environments. Separate checks passed for a large registration and a truncated 0.7.1 keyring record in an isolated GNOME Keyring, account restoration, a mobile Chromium photo over loopback, STEP, Studio fixtures and project upgrades from every local package through 0.8.1. The [spice rack](evidence/spice-rack.png), [Assistant](evidence/assistant-direct.png) and [Settings](evidence/project-settings.png) were captured from the running 0.9.0 application.

The Rust workspace passed Clippy for Windows x64 (GNU) and Apple Silicon targets from Ubuntu. The Windows application cross-linked as a 64-bit GUI executable and the NSIS packaging check produced a setup program. Under Wine on Linux, a Windows build with Git for Windows created a five-pin model, exported a valid 3MF, reopened the project after reinstall and preserved both project and export on removal. The packaging tests exercise dependency selection, macOS archive handling and release checks. [Native CI and hands-on checks](releases.md) have different purposes. **Only Ubuntu 24.04 has been tested on a desktop.** A physical phone trial, live ChatGPT sign-in and inference, Windows and macOS desktop trials, trusted signing and notarization are outstanding.

## 0.8.1 · Upgrade persistence

The 326 standard tests passed. The desktop upgrade test reopened old settings in a disposable home and preserved the printer, Studio path and previous project locations when the default folder changed. The keyring error and label scan controls fit the 1,586 × 992 desktop walkthrough.

Both [isolated keyring tests](testing.md#joint-test-and-upgrades) passed. Two synthetic registrations restored distinct model choices across restarts. Signing out left the other account intact and required an explicit selection. A new session and model were saved after a simulated truncated record. The mobile Chromium loopback transfer also passed. No live ChatGPT authorization or inference was exercised.

## 0.8.0 · Phone photos

All 318 standard tests passed. The loopback checks cover choosing a local network, a single accepted photo, rejected invalid requests, canceling, competing deliveries and expiry. Both desktop pickers block sends while pairing, and closing a picker keeps earlier attachments intact.

An isolated mobile Chromium session exercised the [embedded phone page](evidence/phone-camera.png), selected a synthetic image with both pickers and delivered one JPEG to the native listener. No transfer occurred before pressing **Send photo to Layerwork**. This check used the loopback interface. A physical phone, camera permission prompts and firewall behavior on a real LAN remain unverified. [Try with a phone](media.md#take-a-photo-with-a-phone)

## 0.7.2 · Direct messages and keyring recovery

All 308 standard tests passed. The [desktop send checks](testing.md#assistant-and-media-checks) cover single sends from three controls, earlier exchanges, editing without a connection and rejecting a proposal. A stress fixture included 512 parts, 400 spools and 40 multilingual exchanges. [Assistant](evidence/assistant-direct.png) · [Expanded message](evidence/assistant-message.png)

An isolated Ubuntu 24.04 Secret Service test read a legacy registration, stored and reopened a synthetic session over 24 KiB, signed out and reopened the retained registration. It simulated a truncated 8,192-byte entry and verified that reconnection preserved the original. Live browser sign-in, plan usage and model responses remain unverified.

## 0.7.1 · Shared filament inventory

[Try the shared shelf](testing.md#check-the-shared-filament-library) in `dist/layerwork_0.7.1_amd64.deb`. The 291 standard workspace tests passed. The desktop walkthrough saves a named color without a project, restarts, changes the project location, restores an older backup and checks both copies. It opens the scanner without contacting an account. Separate storage tests cover recovery of profiles, observations, photos, stock and current tray assignments.

Formatting, Clippy with warnings denied, STEP import, Studio reference generation and the offline model, link, plate and color checks passed. Upgrade tests reproduced both exports after migrating projects from every release from 0.1.0 through 0.7.0.

A native X11 session in a temporary home saved [Ocean blue](evidence/shared-filament-shelf.png), reopened it after restart and displayed the shelf at widths of 1,586, 680 and 360 pixels. The tests use local fixtures. No physical printer, camera or live ChatGPT account was required.

## 0.7.0 · Project library, workspace and Studio review

The Ubuntu 24.04 amd64 installer is `dist/layerwork_0.7.0_amd64.deb`. The editable sample is `dist/layerwork_0.7.0_spice-rack.3mf`. [Start with the five-minute test](testing.md#check-the-desktop-in-five-minutes) or [build from source](testing.md#build-from-source).

With Rust 1.92.0, **279 workspace tests passed**. Formatting and Clippy with warnings denied passed. Of the three opt-in checks, the STEP helper and Studio reference generator ran separately. All six earlier reference projects passed the Studio CLI comparison. See 0.4.0 for the earlier signed-in weekly check.

The [upgrade tests](testing.md#joint-test-and-upgrades) preserved projects from 0.1.0 through 0.6.0 and reproduced the original exports byte for byte before and after restoration. In an Ubuntu 24.04.5 container, APT upgraded 0.6.0 offline with the library at schema 6. The desktop entry opened as an ordinary user. Removing the package left the project and library intact. [Ubuntu package checks](testing.md#verify-the-ubuntu-package)

| Scope | How to reproduce and what to expect | Observed result |
| --- | --- | --- |
| A01 · History | In the [sample](evidence/spice-rack.png), inspect the earlier five-pin layout, return to the latest and branch. | Checkpoint inspection was read-only. Branches retained all plates and parts. The [paired branch and tag preview](evidence/assistant-history.png) used distinct names. |
| A02 · Geometry | Run `cargo test --locked -p layerwork-domain --test numbered_pins`. Change a digit to a ring and discard the preview. | All 25 combinations of the five sample sizes and five digits produced closed bodies and matching inlays. The control retained its original digit after discard. |
| A03, A10 · Desktop | Repeat [desktop and Wayland checks](testing.md#desktop-checks) on the sample. | X11 in Xvfb and headless native Wayland under Sway exercised editing and Studio review. At 1,280 × 800 logical pixels, switching between 100%, 150% and 200% preserved the prompt, part selection, preview, plate choices and manual tray. A 12.1 mm clip draft reopened after restart. A hardware touchscreen and full accessibility audit remain unverified. |
| A04, A05 · Fit and stock | Run `scripts/check-link.sh`, `scripts/check-plates.sh` and `scripts/check-colors.sh`. Try [linked filaments](modeling.md#number-a-pin-or-add-a-ring). | The sample fit the A1. The two-color demonstration kept existing stock and printer plans intact. Shelf images use example spools. Real tray contents, support clearance, adhesion and calibration need physical checks. |
| A06 · Studio | Follow the [two-plate Studio check](studio.md#two-plates-from-the-spice-rack-sample). | Studio 02.09.02.65 reopened and saved the 16 meshes on both plates. The CLI produced toolpaths for 5 and 6 objects respectively. The headless slice omitted thumbnails. No print was sent. |
| A07, A08 · Assistance and media | Review a [color request](chatgpt.md#ask-for-a-color-change) offline and [import a clip](evidence/imported-clip.png). | Local previews, provider fixtures, request review and a direct example import with Undo passed. Usage images show a simulated 37%. Live Layerwork sign-in and inference, a physical camera and live catalog downloads remain unverified. |
| A09 · Recovery | Use [Projects](recovery.md#back-up-and-restore-in-layerwork) and run `cargo test --locked -p layerwork desktop::workflow::managed_workspace`. | The app created, renamed and reopened a managed project with the same ID and checkpoint. A backup restored independently. A copy made from an earlier tag had a new ID. |

[Engineering decisions](decisions.md) · [Ubuntu install](../installation.md#install-on-ubuntu-2404)

## 0.6.0 · Inventory, color bands and assistant review

The package is `dist/layerwork_0.6.0_amd64.deb` for Ubuntu 24.04 amd64. With Rust 1.92.0, **191 workspace tests passed**. The default suite leaves three opt-in tests. The STEP adapter and Studio reference generator ran separately. The signed-in weekly lookup is recorded under 0.4.0. Formatting and Clippy with warnings denied passed. [Reproduce the checks](testing.md)

| Scope | What was checked |
| --- | --- |
| A01, A02 · Design history and geometry | Color plans stayed with their parts across draft review, undo, duplication, branch changes, transfer and restore. The geometry tests cover holes, concave and tilted solids, matching interfaces, closed edges and rejection of thin or collapsed regions. STEP and 3MF retained the two fixture solids and their sizes. |
| A03, A10 · Desktop | Checked [X11 usage and prompt controls](evidence/weekly-usage.png) at 100% and 150%. A simulated display test covers 320–1,280 point widths. The [native Wayland test](testing.md#native-wayland) covered 100%, 150% and 200% with Xwayland disabled. A physical touchscreen and a full accessibility audit remain open. |
| A04, A05 · Placement and stock | [Inventory and AMS Lite trays](evidence/inventory-trays.png) kept separate A1 and A1 mini records. Clearing the mini left the A1’s four entries intact. Repeated spools, changed plans, invalid printer assignments and incompatible shared temperatures were rejected. Actual loaded spools, adhesion and purge clearance need a physical check. |
| A06 · Studio | The [four-color cup](studio.md#one-object-with-four-colors) and second plate reopened in Studio 02.09.02.65. Its desktop save and CLI preserved all 1,016 triangles, colors, project filament indices and plate assignments. The packaged app generated the same file as the desktop test. All six earlier reference projects passed the CLI check. No slicing or printing took place. |
| A07, A08 · Assistant and media | Offline provider and media fixtures passed. Recoloring and band splits went through request capture, review and approval with test replies. Stock changes and unapproved IDs blocked edits. The [weekly display](chatgpt.md#weekly-usage) uses a seven-day Codex window. Screenshots show a synthetic account. A real Layerwork sign-in and inference, physical camera input and authorized catalog downloads remain unverified. |
| A09 · Upgrade and recovery | Upgrading disposable projects from each of 0.1.0–0.5.0 retained the checkpoint and reproduced the original and restored 3MF bytes. The Ubuntu 0.5.0 upgrade verified the SQLite snapshot, migration from schema 4 to 6, offline desktop launch and data retention after removal. The color example also replayed after every spool was marked unavailable. |

[User guide](../README.md) · [Migration and backup formats](recovery.md) · [Engineering decisions](decisions.md)

## 0.5.0 · Multi-plate projects and Ubuntu

The 0.5.0 package is `dist/layerwork_0.5.0_amd64.deb`. The release checks ran on Ubuntu 24.04.5 LTS amd64 with Rust 1.92.0. Of the standard workspace tests, 130 passed and three were opt-in. The STEP helper and Studio fixture generator ran separately. A new Ubuntu 24.04 container with the documented prerequisites, cached crates and the pinned Rust toolchain repeated the 130 tests, STEP import, Clippy and formatting offline. The signed-in weekly usage check is described under 0.4.0. Formatting and Clippy with warnings denied passed. [Build and test](testing.md) · [Engineering decisions](decisions.md)

| ID | Repeat the check | Observed outcome and remaining scope |
| --- | --- | --- |
| A01 History | `cargo test -p layerwork branch_tests` and `./scripts/smoke-test.sh` | Forking a three-plate design retained all items. Changes stayed on the new branch. The original checkpoint, attribution, queued assets, five variants, tag and other branch drafts survived reopening and relocation. |
| A02 Geometry | `cargo test -p layerwork-domain` and [the import checks](import.md) | Confirmed pin dimensions, six clips, bounds, transforms, sketch and mesh operations. The packaged helper imported two inch-based STEP solids and a 3MF export reopened with the same sizes. CAD features and imported painting are not reconstructed. |
| A03 Touch | `cargo test -p layerwork viewport` and [desktop procedure](testing.md#desktop-checks) | Synthetic taps, orbit, pan, pinch and cancellation passed. X11 with Mesa software rendering displayed the model at 100% and [150%](evidence/scaled-model.png). A physical touchscreen, Wayland and input methods need separate tests. |
| A04 Fit | `cargo test -p layerwork-domain --test scenes` and switch the rack to A1 mini | The [220 mm rack](evidence/mini-fit.png) was marked 40 mm over the limit and both export buttons were disabled. Tests cover Z, translation, rotation, brim, reserved space and both IDs in an overlap. Nominal envelopes require a slicer review. |
| A05 Filaments | `./scripts/check-link.sh` and `cargo test -p layerwork assistant` | Label fixtures kept unreadable values unknown. Tests preserved competing band readings, shared bed ranges, linked revisions, observations and earlier exports after edits. Actual adhesion and calibration remain untested. |
| A06 Studio | `./scripts/check-plates.sh` and [the real Studio check](studio.md) | Six reference projects passed CLI round trips on 02.09.02.65. The [desktop selection](evidence/multi-plate.png) produced a single file with three plates, four meshes and two filaments. Studio retained membership and extruders with up to 0.000005 mm vertex deviation. Missing executables keep the file for retry. No print was submitted. |
| A07 AI | `cargo test -p layerwork-chatgpt` and `cargo test -p layerwork assistant` | Offline provider, quota, revocation, scope, stale approval and replay checks passed. A live Codex quota lookup succeeded. Layerwork OAuth and live inference await an authorized interactive test. |
| A08 Media and discovery | `cargo test -p layerwork-media`, `cargo test -p layerwork discovery`, [media](media.md) and [catalog](discovery.md) guides | Local photo crops, selected FFmpeg frames, consent, browser handoff, source validation and attribution recovery were exercised. Camera hardware and live catalog downloads remain unverified. |
| A09 Recovery | `cargo test -p layerwork-storage`, `./scripts/check-plates.sh` and [package upgrade](testing.md#verify-the-ubuntu-package) | Interrupted writes and exports, canceled publication, malformed inputs, ambiguous refs and orphaned work have regression checks. Upgrades from each previous package retained checkpoints and replayed bytes. A clean installation and an offline 0.1.0 upgrade launched through GTK and retained user data after removal. Physical disk failure was not simulated. |
| A10 Usability | [Desktop checks](testing.md#desktop-checks) | Confirmed the 1280 × 800 handoff, narrow project navigation and [440 × 800 prompt focus](evidence/portrait-focus.png). Escape and Enter reopened Studio review. A canceled import or proposal leaves the prior design available. A full accessibility audit remains open. |

Earlier sections below are historical records. Their outstanding items refer to the release where they were recorded.

## 0.4.0 · ChatGPT and local media

A05, A07 and A08 were exercised with offline identity and response servers, a disposable Ubuntu keyring, label fixtures, local crops, FFmpeg clips and manual [catalog handoff](discovery.md). The GUI allowed [review before sending](evidence/assistant-review.png) and retained the prompt on dismissal. Read-only retrieval from the installed Codex CLI returned a current weekly window. [The usage screenshots and testing steps](chatgpt.md#weekly-usage) use a synthetic account. A real Layerwork browser authorization and inference request, camera hardware and authorized catalog downloads remain unverified.

On Ubuntu 24.04.5, 107 workspace checks passed. The separately enabled STEP fixture test, formatting, Clippy, five-pin and linked-material recovery, and upgrades from 0.1.0 through 0.3.0 passed. The packaged binary imported STEP, exported and reopened two solids. Project schema 4 retains source attribution. The shared library remains on schema 4.

## 0.3.0 · Materials and Studio handoff

A05, A06 and A09 have a two-material check in `scripts/check-link.sh` and [Studio evidence](studio.md). The 0.16 mm joint test reopened as a single multipart pin with two assigned filaments. Studio desktop saves confirmed the inlay, temperature stages, colors, speeds, flow and cooling on both printer presets. The A1/A3 plan is advisory. Adhesion and physical slot confirmation require a printer. Tests cover rejected bed settings, immutable profile ancestry, archival, preserving an earlier assembly, photo recovery, and interrupted publication. The library uses SQLite schema 4 and the project design uses schema 3. Opening a checkpoint leaves its bytes intact. Back up before upgrading.

## 0.2.0 · Design and revision tools

On Ubuntu 24.04.5, the workspace suite exercises sketch validation, solid operations, placement, multiple plates, stale edits, source recovery on undo, and migration from the original library. The OCCT helper test imports two inch-based STEP instances and checks their millimeter coordinates. The [import](import.md) and [modeling](modeling.md) notes record the limits. The migration check runs `scripts/check-upgrade.sh /path/to/previous/layerwork` and compares both the direct and portable restored export with the old file. The test uses disposable projects.

## 0.1.0 verification record

The first delivery covers the local spice-rack workflow. The original design brief, `Layerwork-design.pdf` in the source repository, also describes later releases. The table records the evidence available for each acceptance ID on 24 December 2026.

Tests ran on Ubuntu 24.04.5 x86-64 with Rust 1.92.0. Desktop evidence used Xvfb and software rendering. The Debian package was separately installed with APT in a fresh Ubuntu 24.04 container. A new unprivileged account created a demo, committed five pins, and launched the registered desktop entry with `gtk-launch layerwork`. X11 reported a Layerwork window with class `layerwork`. Removing the package removed the launcher.

| ID | Repeat the check | Observed result and remaining scope |
| --- | --- | --- |
| A01 History | `./scripts/smoke-test.sh` and `cargo test -p layerwork-storage` | Three branches and the baseline tag survive reopen. One checkpoint contains all five variants. Main stays fixed. Branch-local drafts and original source bytes survive switching. The wide-base branch starts at the rack baseline for further editing. |
| A02 Geometry | `cargo test -p layerwork-domain` | ASCII and binary STL accept explicit scale. Printable sample geometry and pin dimensions are tested. STEP, 3MF import, general solid editing and transplanting a part between branches remain open. |
| A03 Touch | `cargo test -p layerwork touch_rebases` | Synthetic contact changes exercise orbit, pinch and cancellation. Physical touch accuracy and 150% desktop scaling await hardware testing. |
| A04 Fit | `cargo test -p layerwork-domain` and README mini walkthrough | The 220 mm rack is blocked on the mini. Tests cover height, translation, clearance and reserved regions. Nominal bed envelopes and conservative convex footprints are checked. Slicer-specific restrictions need Studio review. |
| A05 Filaments | `cargo test -p layerwork-domain resolve_material` and `cargo test -p layerwork-storage` | Range intersection and the shared speed rule are tested. Old material revisions, physical notes and photos survive restore. Label scanning, calibration band review and linked-material editing are pending. |
| A06 Studio | [Real Studio test and screenshots](studio.md) | Studio 02.09.02.65 opened the application's five-pin plate. Single-spool and nonadjacent two-slot fixtures round-tripped with their settings. Fake-launch tests cover spaces, missing executables and checksum-checked retry. Physical tray loading remains a user check. |
| A07 Assistance | `cargo test -p layerwork-domain candidates_retain` | Local typed pin proposals reject stale previews. The manual workflows operate offline. Provider sign-in, model tools, quota handling and live requests are pending. |
| A08 Creation | Create blank and demo projects, import the sample STL, then fork a checkpoint in History. | File and fork starts are available. Prompt, reference-photo creation, video consent and model catalog adapters are pending. |
| A09 Recovery | `./scripts/smoke-test.sh` and `cargo test -p layerwork-storage` | Relocated backups reproduce the same 3MF bytes. Tests cover interrupted Git publication, branch drafts, corrupted backup objects and photo recovery. Disk-full fault injection and migration between released schema versions remain pending. |
| A10 Usability | Open the five-pin project at 1280 × 800 and 440 × 800. | Both layouts render the scene, project navigation and Studio action. [Wide view](evidence/workbench.png) · [Narrow view](evidence/narrow.png). Full assistive-technology testing, job cancellation and physical touch testing remain pending. |

Automated result: 18 tests passed. One fixture generator is opt-in and was run separately for the Studio checks. Formatting and Clippy passed. The clean-container check exercised packaging and X11 menu launch; full GNOME session behavior on Wayland awaits testing.

## Engineering decisions

- The desktop uses egui/eframe 0.31.1 with a Glow renderer. An indexed mesh with CPU projection and depth sorting supports selection and touch navigation. Dense interactive meshes and GPU-loss recovery need further performance work.
- An isolated Rust geometry crate implements the rack, clips, pin recipes, STL parsing and CPU validation. An Open Cascade adapter and STEP kernel evaluation remain future work. STL sources and declared import scale are represented by immutable source bytes and resolved millimeter geometry.
- Git CLI plumbing supplies local commits, compare-and-swap ref updates and portable bundles. SQLite stores local library revisions, export events and slot plans. The scene is a versioned JSON document; profiles used by a revision are embedded. The first schema is version 1. Keep a backup before moving to a future schema.
- Physical observations and optional images are local. The tagged application has no provider account flow or media upload. An eligible open-source ChatGPT sign-in path is documented by OpenAI; registration, consent and live integration have not been demonstrated in this project. [OpenAI integration guide](https://developers.openai.com/cookbook/articles/sign-in-with-chatgpt)
- Studio projects are generated from local inputs using a version-specific serializer. No vendor reference project is redistributed. The app passes the absolute path as a process argument. [Studio compatibility](studio.md)
- The lockfile pins dependencies. [Declared Linux dependency licenses](dependency-licenses.csv) are recorded for review. The supplied design brief has no separate distribution license. The Layerwork software was subsequently licensed under [Apache 2.0](../LICENSE) in 0.9.0.
