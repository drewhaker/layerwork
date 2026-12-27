# Move or recover a project

## Manage projects by name

Press **Alt+6** to open [Projects](evidence/manage-project.png). You can also open it from the project menu. On a fresh installation, [Create new project](evidence/blank-project.png) opens first. Once you have projects, Layerwork starts in the project list. Search by name to reopen one.

- **Where new projects go.** Open [Settings](evidence/settings.png) and edit **Locations → Default project location**. The initial value is `~/Documents/Layerwork`. Enter an absolute location or one starting with `~/` and choose **Save changes**. Layerwork creates missing folders and checks that it can read and write there. Keep this location outside individual projects, backups and recovered copies.
- **Changing the default.** New projects, copies and recoveries use the new location. Existing projects stay where they are and remain in the list. Layerwork also checks earlier locations for recovered copies. If you reconnect an external drive, choose **Refresh projects**.
- **Renaming.** In **Projects → Current project**, edit **Project name** and choose **Rename**. Layerwork updates the title across branches and renames the managed folder in place. The app replaces path separators in folder names and adds a number if the name is taken. It leaves existing folders intact. A restored copy or an externally managed repository outside the project location keeps its folder when you change its title.
- **Copying.** Choose **Duplicate a checkpoint**, pick a checkpoint, branch or tag, and give the copy a name. **Create independent copy** starts a new project with one branch and one checkpoint containing all the plates, material snapshots and source files from that version. Save your draft first if you want to include it.
- **Archiving.** Choose **Archive** to hide a project without deleting it. Select **Show archived → Unarchive** to bring it back.

## Back up and restore in Layerwork

1. Open the project, press **Alt+6** and choose **Back up project and library**. Wait for **Backup verified and saved**. Layerwork adds a dated entry under **Backups and recovered copies**.
2. Select **Restore** beside the desired backup. Layerwork opens a separate copy with its own export history. It uses your current filament library. Restoring an old backup leaves your stock levels, labels and tray assignments alone.
3. Check the branch, draft and export history. To return to this copy later, open **Projects → Backups and recovered copies** and select it by name.

If a backup contains filaments you no longer have in your library, open that recovered copy and select **Projects → Import missing filaments**. This copies missing spools and their profile revisions, labels, associated links and test evidence. Existing spools take precedence, including their revision history. Imported spools start off the shelf. Open **Filaments → Inventory**, enable **Show archived spools** if needed and choose **Restore spool** for each one you have.

A new backup of a recovered project includes its own export history with your current shared library. Keep the original backup if you also need the inventory as it was at that date.

Local backups share the computer with the originals. To protect against drive failure, include `${XDG_DATA_HOME:-~/.local/share}/layerwork/backups` in your regular backup to a separate device. Keep each dated folder together.

## Moving a backup with the command line

For a move between computers, you can copy the dated backup into the other computer’s Layerwork backups directory and restore it from **Projects**. The optional commands below let you specify paths yourself. Close the project in Layerwork first. Use fresh destinations.

```sh
layerwork backup "/path/to/Fit test" "/path/to/fit-backup"
layerwork restore "/path/to/fit-backup" "/path/to/restored-fit"
XDG_DATA_HOME="/path/to/restored-fit/data-home" layerwork open "/path/to/restored-fit/project"
```

The restored project has its original ID, local branches, tags, retained export snapshots and drafts for existing branches. The restored library contains material revisions, slot plans, this project's manifests, recorded export events and fresh local paths for the copied 3MF files. The command above sets a separate data directory to inspect the original inventory in isolation. Launch Layerwork normally to use your everyday shelf. The desktop uses `${XDG_DATA_HOME:-~/.local/share}/layerwork/library.sqlite3` for your shared inventory, regardless of the project folder. Missing or changed export files stop a backup and identify an incomplete set of inputs. The restore checks the Git bundle and the content digests and publishes its destination after those checks pass.

Each Layerwork project has one editor lock. After an interrupted edit, reopen the project and switch to the branch you were editing. Saved drafts stay on their originating branch. If Layerwork reports that someone changed the base checkpoint, preserve a copy of the project folder, including its hidden Git directory, before resolving the external Git change. Draft JSON is under `.git/layerwork/drafts/`. A pending checkpoint journal is reconciled on open.

## Whole-project branches

A fork starts at one immutable Git checkpoint, with all of its plates, parts, assignments and attribution. Switching branches preserves each branch’s stored draft. When you branch from the current draft, choose **Save checkpoint and create branch** to include all pending edits and imports on both branches. Cancel to keep working. Selecting a specific older checkpoint leaves the newer draft on its original branch. A portable backup keeps the local branches, their draft imports and all recorded plate selections, even if the exported 3MF used just one plate.

Use distinct branch and tag names. If an older project already has both named `prototype`, specify `refs/heads/prototype` or `refs/tags/prototype` in a revision field. The checkpoint picker labels these separately. Both refs are included in new backups. If an older backup omitted a ref, create a fresh one from the original project.

If an external Git command renames or deletes a branch with a pending draft or import, Layerwork stops backup and reuse of that name. Close Layerwork and copy the entire project, including `.git`, to a safe location. Restore the original branch name at the reported checkpoint in the copy. Check the recovered draft and source files before backing up. If the original branch name is unknown, retain both matching folders under `.git/layerwork/drafts` and `.git/layerwork/imports` for recovery.

## Merge, delete or restore a branch

1. Save pending drafts and imports on the open branch and both branches you plan to merge. In **Project history**, right-click the source branch or open its **…** menu. The same controls are available under **History tools → Manage branches**.
2. Choose **Merge into main** for the usual destination. To choose another existing branch, use the arrow beside the button. On main, choose **Merge into…**. Long lists have a **Filter branches** field. Selecting a branch opens a review and keeps your current checkout in place.
3. Layerwork compares the source and destination with their last common checkpoint. Independent changes combine automatically. For each conflict, pick the version to keep, then choose **Preview merge**. Changing a choice requires another preview.
4. Check the destination name, changes, plates and fit warnings. **Cancel** leaves both branches alone. Confirming saves a two-parent checkpoint on the destination and opens it. The source stays available. If either branch changed during the review, preview it again. Resolve fit problems before exporting.

For example, to try a new hinge on a test assembly, open **…** next to `hinge`, expand **Merge into main** and choose `assembly`. Confirm **Merge into assembly**. Both `main` and `hinge` keep their previous checkpoints.

To remove a branch, switch away from it and select **… → Delete branch…**. If any checkpoints are missing from main, type the exact branch name. You cannot delete main, the open branch or a branch with a pending draft or import.

To recover it, open **Project history → History tools → Restore deleted branch**. Select the saved tip, enter a different name if the old one is already taken, and choose **Restore branch**. New project backups preserve deleted tips and their source files, including unmerged work. Deleting a branch does not erase its contents from project storage.

## Physical test observations

Record the tested checkpoint and stable part ID, a result of `success`, `failure` or `inconclusive`, and a note describing the physical test. Include the hardware or process differences that affected the result. Attach a local PNG, JPEG or WebP photo up to 16 MiB. Each result has its own ID and date. Return to the tested checkpoint to read its observations.

The backup includes observation records and original photo bytes. To retrieve an attached photo from a restored project, run `git show "refs/layerwork/tests/$OBSERVATION_ID:photo" > recovered-photo` inside the project folder, using the ID reported for that observation.

## Upgrading an existing library

Close Layerwork, install the update, then reopen it from the same Ubuntu account. The installer replaces the application files. Your saved data lives in the following locations.

| Data | Default location |
| --- | --- |
| Projects, checkpoints, drafts and imported sources | `~/Documents/Layerwork` or your chosen project folders, including each hidden `.git` directory |
| Shared library, stock, tray plans, project index and export history | `~/.local/share/layerwork/library.sqlite3` |
| Project locations and default printer | `~/.config/layerwork/settings.json` |
| Studio executable saved in **Settings** or with **Remember path** | `~/.config/layerwork/studio-path` |
| ChatGPT registrations, sessions, selected account and model choices | [Ubuntu Secret Service keyring](chatgpt.md#after-an-upgrade) |

In the experimental Windows build, settings live in `%APPDATA%\Layerwork` and library data lives in `%LOCALAPPDATA%\Layerwork`. On macOS, both use `~/Library/Application Support/Layerwork`. Each platform defaults to the Documents folder under your home directory for new projects. Keep [account files](chatgpt.md#account-protection-and-recovery) private. Use **Back up project and library** to move designs and inventory between computers.

If your setup defines absolute `XDG_DATA_HOME` or `XDG_CONFIG_HOME` paths, they replace `~/.local/share` and `~/.config` respectively. A terminal running the temporary demo and the desktop launcher can therefore show different data. Reopen the app with your usual environment before creating a replacement library. Use your own account to launch Layerwork, even when you used `sudo` to install the package.

If Layerwork cannot read `settings.json`, it shows defaults. Saving new settings first preserves the unreadable file as `settings-<uuid>.json.bak` in the same folder. For a new computer, keep a separate copy of the configuration folder alongside your portable project backups and sign in again. Project backups exclude app preferences and account credentials.

Before applying a schema update to an existing library, Layerwork saves a verified SQLite snapshot beside the database. A 0.1.0 snapshot has a name like `library-v1-<uuid>.sqlite3.bak`. It includes any pending committed SQLite write-ahead log pages. One transaction applies the schema updates. If a migration fails, the previous schema stays available. Resolve the reported cause and reopen the project to retry.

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

Saving a new filament adds it to the shared shelf. In **Filaments → Inventory**, enter an optional label up to 120 characters, such as `Shelf 2 · red spool`, then choose **Save label**. All revisions of a filament share its label and availability.

Choose **Archive spool** to hide a spool. Choose **Show archived spools → Restore spool** to make it available again. Use **Restore spool** for older entries marked off the shelf, too. Archiving one profile revision affects only that revision. Confirm the physical spool and AMS slot separately during handoff.

Your [shelf](evidence/empty-shelf.png) starts empty. You can model and save a 3MF using Generic PLA before you have a spool. Only a deliberate stock or tray assignment adds that project material to the library.

After upgrading, the unused built-in PLA entry stays hidden. Saved designs, print tests, tray records, edits, labels and stock changes are preserved. Older example spools added by hand can have the same names as your own spools. If any remain, review the label and use **Inventory → Archive spool** to hide the ones you no longer use. Archiving leaves prior exports reproducible.

Portable backup format 3 added availability, archive status and spool labels. Restoring a format 1 or 2 backup makes existing filaments available with a blank label, except for the old built-in placeholder.

Layerwork has used backup format 4 since 0.6.0. It also saves printer revisions and the last confirmed tray assignments, including their UTC confirmation times. Formats 1–3 remain readable. An earlier slot suggestion may lack a confirmed revision or date. Check each tray in **Filaments → Inventory → Filament trays** before confirming it.

Color assignments belong to the checkpoint, while stock and tray records belong to the shared library. Restoring a branch brings back its original colors. Reproducing a previous export leaves the current printer plan alone. If you bring an existing project to a new library without restoring the backup, restore the spools you have before assigning new colors.

## Resume saved work

Layerwork saves applied edits to a private draft for the current branch. Reopening a project restores that draft above its original checkpoint. **Resume saved work** shows the project, branch and UTC save time. Choose **Continue** to keep editing or **Project history** to inspect the saved checkpoints. Opening a draft does not commit it.

Assistant recovery records the request's starting branch, checkpoint and draft fingerprint while an edit is in progress. The marker contains no prompts, answers, tokens or photographs. If the application stops unexpectedly, the next editor reports the interruption. Inspect the saved work and submit a fresh request if needed. An unapproved proposal is never applied or resent during recovery. Disabling assistant recovery in General settings leaves ordinary draft saving enabled.

If saving fails, free disk space and check permissions before retrying. If the checkpoint changed outside Layerwork, keep the project folder intact and back up the hidden Git directory before recovering the original branch.
