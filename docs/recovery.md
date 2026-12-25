# Move or recover a project

Close the Layerwork editor for the project before using the backup command. Pick new folder names for both the backup and the restore. Keep the entire backup folder together when moving it to another drive.

```sh
layerwork backup "/path/to/Spice rack" "/path/to/rack-backup"
layerwork restore "/path/to/rack-backup" "/path/to/restored-rack"
XDG_DATA_HOME="/path/to/restored-rack/data-home" layerwork open "/path/to/restored-rack/project"
```

The restored project has its original ID, local branches, tags, retained export snapshots and drafts for existing branches. The restored library contains material revisions, slot plans, this project's manifests, recorded export events and fresh local paths for the copied 3MF files. Set the same XDG data directory on subsequent launches to keep using this library. Missing or changed export files stop a backup and identify an incomplete set of inputs. The restore checks the Git bundle and the content digests and publishes its destination after those checks pass.

Each Layerwork project has one editor lock. After an interrupted edit, reopen the project and switch to the branch you were editing. Saved drafts stay on their originating branch. If Layerwork reports that someone changed the base checkpoint, preserve a copy of the project folder, including its hidden Git directory, before resolving the external Git change. Draft JSON is under `.git/layerwork/drafts/`. A pending checkpoint journal is reconciled on open.

## Physical test observations

Record the tested checkpoint and stable part ID, a result of `success`, `failure` or `inconclusive`, and a note describing the physical test. Include the hardware or process differences that affected the result. Attach a local PNG, JPEG or WebP photo up to 16 MiB. Each result has its own ID and date. Return to the tested checkpoint to read its observations.

The backup includes observation records and original photo bytes. To retrieve an attached photo from a restored project, run `git show "refs/layerwork/tests/$OBSERVATION_ID:photo" > recovered-photo` inside the project folder, using the ID reported for that observation.
