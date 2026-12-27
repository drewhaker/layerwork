# Layerwork candidate testing

The tags are cumulative snapshots of `develop`. Start with **0.34.0-rc1** for the combined app. Use an earlier tag to isolate a regression. Keep a backup and work on sample projects. Newer project formats may open read-only in older builds.

## Start without installing

On Ubuntu 24.04 amd64, keep the package, checksum and launcher together. Run the following from the directory with the test packages.

```bash
bash ./try-candidate.sh
bash ./try-candidate.sh 0.29.0-rc1
```

The first command picks the newest package. The second selects a particular build. The launcher checks the SHA-256, extracts into a temporary directory and uses a separate home, settings and project library for each version. Running the same candidate again reopens its test profile under `~/.local/state/layerwork-candidates` or your XDG state directory. The launcher disables the session bus to avoid using the regular keyring. It does not isolate the network or prevent opening normal files. Use new projects and avoid signing in for these checks. Git and the [desktop libraries](integrations.md) must already be installed.

A second copy of each build is available from a successful [candidate workflow](https://github.com/drewhaker/layerwork/actions/workflows/candidate.yml) for 14 days. Download and extract the archive. Use the checksum packaged with that build. Starting with 0.30, the archive includes the launcher. Older builds work with the same script.

## New in 0.34 · Branch destinations

1. Try the [three-branch test](testing.md) in a disposable project with a change on `taller` and a second branch named `assembly`.
2. Open **…** next to `taller` and select the arrow beside **Merge into main**. Pick `assembly`. Check **Keep assembly** and **Use taller** if there is a conflict. Choose **Preview merge**, inspect the plates and cancel. The open branch and all three checkpoints should stay unchanged.
3. Repeat from **History tools → Manage branches**. Confirm **Merge into assembly**. Check that `assembly` opens, with both parents in the graph. The source and main should still point to their original checkpoints.
4. Open **…** on main to try **Merge into…** in the other direction. Only other branches are offered. With more than eight branches, filter by part of a name.
5. For [assistant joins](modeling.md#when-two-pieces-will-not-join), check the step and placement hint on a rejected proposal. A flush join still requires real overlap.

## First pass

1. In **Settings → Advanced**, check [Geometry memory](modeling.md#geometry-memory). Drag to 100% to check the total physical RAM and warning, then choose **Cancel**. Save a lower value, restart and check it persists. Return to **Automatic** before the remaining checks.
2. Create a blank project. Open the inspector and choose **New CadQuery part**. Enter `slotted pin 18 24 3`. Choose the template, preview, apply, and save a checkpoint. Change the diameter to 21 mm, apply and save another checkpoint.
3. Compare the two revisions in Overlay and Side by side. Check that the pin has the same identity and its diameter increased by 3 mm. Return to the latest revision. Duplicate the plate and undo its removal.
4. Save a standalone 3MF. Import it into a fresh project, inspect mappings and cancel. Repeat and confirm. Reopen both projects and check their original parts and materials.
5. In a separate blank project, exit brainstorming if open and ask Assistant to make a six-jar rack. Cancel the offer. Try it again and discard the import preview. The project should still be empty. Finally approve the preview and check the source and license. **Start from scratch** continues to ordinary assistant routing and can require a provider.
6. Close and relaunch the same candidate. Check the last applied draft, recovery message, branch and selected printer. Open Diagnostics and preview a local report before exporting it.

## Release order and parallel work

Each row lists the work that joined at that tag. A plus sign separates workstreams. Within a workstream an arrow indicates the prerequisite to land first. Shared changes were integrated and checked on develop before tagging.

| Candidate | Issues | Focus for review |
| --- | --- | --- |
| 0.22.0-rc1 | #21 → #22 + #23 + #47 | Resize and hide panes. Duplicate, remove and undo a plate. Restart with saved preferences and an uncommitted draft. |
| 0.23.0-rc1 | #24 + #43 + #49 | Register two printers of one model. Change a parent color setting with one override. Rescan integrations with a missing slicer. Includes PR #20. |
| 0.24.0-rc1 | #28 + #25 + #31 | Locate an invalid part. Repeat the last successful 3MF export in another project. Check [provider selection](assistant-providers.md) without sending. Includes PR #19. |
| 0.25.0-rc1 | #26 + #27 + #32 | Review a single spool, AMS Lite, MMU3 and XL assignments. Check conversion warnings. Deny model edits and try a stale approval in a second window. |
| 0.26.0-rc1 | #30 + #29 + #33 | Check an unavailable slicer, preview a repair and cancel. Enable local history, search, edit and rebuild the index. |
| 0.27.0-rc1 | #34 + #45 + #48 | Compare review and direct edit, undo a direct edit and inspect a [public page citation](research.md). Check exported diagnostic fields. Includes PR #18. |
| 0.28.0-rc1 | #35 + #44 + #40 | Expand grouped checkpoints. Reject an edited shared profile. Compare rack layouts, adjust mount spacing and approve without adding geometry. |
| 0.29.0-rc1 | #36 + #37 + #46 | Compare two revisions offline. Filter [catalogs](catalogs.md) and cancel a preview. Ask how to change nozzle temperature. |
| 0.30.0-rc1 | #38 + #41 | Review [3MF mappings](import-review.md), then reimport a changed source on a branch. Edit a [parametric part](parameters.md) and reject invalid source. |
| 0.31.0-rc1 | #39 + #42 | Check the rack reuse prompt and measure a knob from [reference photos](media.md). Confirm the bore before opening parameters. |
| 0.32.0-rc1 | Pattern follow-up | Join two separated copies of a detailed feature into the same base. Reopen the 3MF. Check the reported position for a rejected copy. |
| 0.33.0-rc1 | Memory follow-up | Confirm the memory gauge follows local RAM. Check the limits for new joins, cuts, splits and patterns. Lower the allowance and reopen an existing design. |
| 0.34.0-rc1 | Branch destinations + join guidance | Preview a merge between two test branches. Check cancel, conflict choices, the selected destination and unchanged main. Check the local explanation of a rejected join. |

## Scope to verify before promotion

- **Transfers and printers.** Bambu and Prusa have native paths. OrcaSlicer, Cura and Creality Print use experimental single-plate Core 3MF. Verify assignments in the target application. CFS has no supported printer in this set. Headless verification was exercised on Linux with PrusaSlicer 2.7.2 and MK4S, 0.4 mm. No printer is contacted by verification.
- **Project safety.** Applied changes are saved as drafts. Recovery never replays an interrupted assistant action. Mesh repairs cover limited cases and require approval. Unresolved issues can still require manual edits. A general validation bypass and autonomous repair of arbitrary assistant failures are outside this candidate.
- **Assistant.** Task pins require the selected provider and model to match. Live paid providers were not exercised. Bedrock uses API keys. CLI account and billing details must be checked externally. Local knowledge and sanitized support reports stay local. The knowledge benchmark measures local lookup only. Research requires a public page URL. Guidance focuses on temperatures, and shared filament proposals review one field at a time.
- **Model sources.** Catalogs contain ten pinned examples. Recommendations match words locally. The bundled tray has no jar sockets. Confirm jar clearance yourself. Reimport compares file versions when you supply the changed model. Painted faces and arbitrary slicer automation are outside the mapping support.
- **Modeling.** Drawings are schematic. CadQuery editing supports four bounded templates with millimeter inputs. Python is never executed. Photo measurements are calibrated manually and the handoff currently builds round knobs.
- **Platform checks.** Local package checks target Ubuntu amd64. Repeat critical flows on real hardware, native slicers and other operating systems before relying on them. An installed documentation link in 0.26 was corrected in 0.27.

No stable tag or change to main is part of this test sequence. Record the exact candidate, issue number and steps for each failed check. Further fixes should get a new candidate tag. Keep these snapshots reproducible.
