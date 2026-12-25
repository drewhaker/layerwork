# Move or recover a project

Close the Layerwork editor for the project before using the backup command. Pick new folder names for both the backup and the restore. Keep the entire backup folder together when moving it to another drive.

```sh
layerwork backup "/path/to/Spice rack" "/path/to/rack-backup"
layerwork restore "/path/to/rack-backup" "/path/to/restored-rack"
XDG_DATA_HOME="/path/to/restored-rack/data-home" layerwork open "/path/to/restored-rack/project"
```

The restored project has its original ID, local branches, tags, retained export snapshots and drafts for existing branches. The restored library contains material revisions, slot plans, this project's manifests, recorded export events and fresh local paths for the copied 3MF files. Set the same XDG data directory on subsequent launches to keep using this library. Missing or changed export files stop a backup and identify an incomplete set of inputs. The restore checks the Git bundle and the content digests and publishes its destination after those checks pass.

Each Layerwork project has one editor lock. After an interrupted edit, reopen the project and switch to the branch you were editing. Saved drafts stay on their originating branch. If Layerwork reports that someone changed the base checkpoint, preserve a copy of the project folder, including its hidden Git directory, before resolving the external Git change. Draft JSON is under `.git/layerwork/drafts/`. A pending checkpoint journal is reconciled on open.

## Whole-project branches

A fork starts at one immutable Git checkpoint, with all of its plates, parts, assignments and attribution. Switching branches preserves each branch’s stored draft. Commit before forking to include uncommitted edits. A portable backup keeps the local branches, their draft imports and all recorded plate selections, even if the exported 3MF used just one plate.

Use distinct branch and tag names. If an older project already has both named `prototype`, specify `refs/heads/prototype` or `refs/tags/prototype` in a revision field. The Studio picker labels these separately. Both refs are included in new backups. If an older backup omitted a ref, create a fresh one from the original project.

If an external Git command renames or deletes a branch with a pending draft or import, Layerwork stops backup and reuse of that name. Close Layerwork and copy the entire project, including `.git`, to a safe location. Restore the original branch name at the reported checkpoint in the copy. Check the recovered draft and source files before backing up. If the original branch name is unknown, retain both matching folders under `.git/layerwork/drafts` and `.git/layerwork/imports` for recovery.

## Physical test observations

Record the tested checkpoint and stable part ID, a result of `success`, `failure` or `inconclusive`, and a note describing the physical test. Include the hardware or process differences that affected the result. Attach a local PNG, JPEG or WebP photo up to 16 MiB. Each result has its own ID and date. Return to the tested checkpoint to read its observations.

The backup includes observation records and original photo bytes. To retrieve an attached photo from a restored project, run `git show "refs/layerwork/tests/$OBSERVATION_ID:photo" > recovered-photo` inside the project folder, using the ID reported for that observation.

## Names, copies and the recent list

Renaming changes the display name across branches. The project folder keeps its existing path. The latest name lives in the project’s private Git metadata ref, `refs/layerwork/metadata`, so the change follows a backup while each checkpoint and draft keeps its original identity.

Duplicating a checkpoint starts a project with a new ID, one branch and one initial checkpoint. That checkpoint contains the selected design, material snapshots and the original files it references. Choose a new folder outside the source project. To move the entire history and test journal, use backup and restore.

Archiving hides a project from the active list. You can unarchive it later. The local library records the archive state, path and last opened checkpoint. Reopening a folder after moving it refreshes the path for its project ID. A portable backup also preserves the archive state.

## Upgrading an existing library

Close other Layerwork windows, especially older releases. Before first opening an existing library with a newer schema, Layerwork saves a verified SQLite snapshot beside the database in `${XDG_DATA_HOME:-~/.local/share}/layerwork`. A 0.1.0 snapshot has a name like `library-v1-<uuid>.sqlite3.bak`. It includes any pending committed SQLite write-ahead log pages. One transaction applies the schema updates. If a migration fails, the previous schema stays available. Resolve the reported cause and reopen the project to retry.

To inspect a saved library with the older executable, copy its snapshot into a separate data directory. Replace the example snapshot name with your own.

```sh
recovery=$(mktemp -d)
mkdir -p "$recovery/layerwork"
cp "/path/to/library-v1-<uuid>.sqlite3.bak" "$recovery/layerwork/library.sqlite3"
XDG_DATA_HOME="$recovery" layerwork
```

The library snapshot holds metadata and paths to the original files. Use a full portable backup to recover project repositories, source files and generated exports on another computer. If Layerwork encounters a future project or library schema, it restricts access to compatible read operations. Use the release that created that schema or a newer compatible release to edit it.

## Material history and interrupted exports

Each earlier standalone profile keeps its revision ID when the library upgrades. Its original ID also identifies the first revision of that filament. Editing creates a child revision. Archived profiles remain available to checkpoints, links and tests that reference them.

A project backup includes the shared material library, process revisions, ordered links, material observations and original label and test photos. It includes export records only for the selected project. Photos are stored once by their SHA-256 digest. Keep the `objects` directory with `backup.json` and `project.bundle`.

If an export is interrupted, reopen the project. Layerwork checks the reserved output path and digest. A complete matching file returns to export history for your review. A missing or altered file prompts a fresh export. If storage was temporarily inaccessible, reconnect the drive and reopen the project before backing it up. Recovery leaves Studio launch under your control.

## Filament availability

All profile revisions for the same filament share one availability setting and an optional spool label. Use a short physical description such as `Shelf 2 · red spool`. The label can contain up to 120 characters. Review availability when you change spools. A manual stock change leaves profile settings, test results and past exports intact.

Archiving a filament makes it unavailable until you restore it. Restoring it brings back the previous availability setting. Archiving one profile revision affects only that revision. Confirm the physical spool and AMS slot separately during handoff.

Portable backup format 3 added availability, archive status and spool labels. Restoring a format 1 or 2 backup or upgrading an older library initializes existing filaments as available with a blank label. The built-in example PLA starts unavailable. Mark it available only if you have a matching spool. These initial choices apply once and you can change them at any time.

Layerwork 0.6.0 writes backup format 4. It also saves printer revisions and the last confirmed tray assignments, including their UTC confirmation times. Formats 1–3 remain readable. An earlier slot suggestion may lack a confirmed revision or date. Check each tray in **Filaments → Inventory → AMS Lite trays** before confirming it.

Color assignments belong to the checkpoint, while stock and tray records belong to the shared library. Restoring a branch brings back its original colors. Reproducing a previous export leaves the current printer plan alone. If you bring an existing project to a new library without restoring the backup, check which spools are actually available and mark them in stock before assigning new colors.
