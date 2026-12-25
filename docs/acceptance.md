# Release verification

## 0.4.0 · ChatGPT and local media

A05, A07 and A08 were exercised with offline identity and response servers, a disposable Ubuntu keyring, label fixtures, local crops, FFmpeg clips and manual [catalog handoff](discovery.md). The GUI allowed [review before sending](evidence/assistant-review.png) and retained the prompt on dismissal. Read-only retrieval from the installed Codex CLI returned a current weekly window. [The usage screenshots and testing steps](chatgpt.md#weekly-usage) use a synthetic account. A real Layerwork browser authorization and inference request, camera hardware and authorized catalog downloads remain unverified.

On Ubuntu 24.04.5, 107 workspace checks passed. The separately enabled STEP fixture test, formatting, Clippy, five-pin and linked-material recovery, and upgrades from 0.1.0 through 0.3.0 passed. The packaged binary imported STEP, exported and reopened two solids. Project schema 4 retains source attribution. The shared library remains on schema 4.

## 0.3.0 · Materials and Studio handoff

A05, A06 and A09 have [a two-material check](../scripts/check-link.sh) and [Studio evidence](studio.md). The 0.16 mm joint test reopened as a single multipart pin with two assigned filaments. Studio desktop saves confirmed the inlay, temperature stages, colors, speeds, flow and cooling on both printer presets. The A1/A3 plan is advisory. Adhesion and physical slot confirmation require a printer. Tests cover rejected bed settings, immutable profile ancestry, archival, preserving an earlier assembly, photo recovery, and interrupted publication. The library uses SQLite schema 4 and the project design uses schema 3. Opening a checkpoint leaves its bytes intact. Back up before upgrading.

## 0.2.0 · Design and revision tools

On Ubuntu 24.04.5, the workspace suite exercises sketch validation, solid operations, placement, multiple plates, stale edits, source recovery on undo, and migration from the original library. The OCCT helper test imports two inch-based STEP instances and checks their millimeter coordinates. The [import](import.md) and [modeling](modeling.md) notes record the limits. The migration check runs `scripts/check-upgrade.sh /path/to/previous/layerwork` and compares both the direct and portable restored export with the old file. The test uses disposable projects.

## 0.1.0 verification record

The first delivery covers the local spice-rack workflow. The original [design brief](../Layerwork-design.pdf) also describes later releases. The table records the evidence available for each acceptance ID on 24 December 2026.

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
- The lockfile pins dependencies. [Declared Linux dependency licenses](dependency-licenses.csv) are recorded for review. The supplied design brief has no separate distribution license. Public redistribution and project license selection remain owner decisions.
