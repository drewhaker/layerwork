# Reviewing a 3MF import

Start with **Import part** and choose a file or catalog entry. The source
column shows descriptive settings from the original. Layerwork proposes the
destination printer, local material profiles and current process. Solid RGB
colors get local PLA placeholders if needed. **Edit settings** can change the
printer on this plate, the filament for a group of incoming parts or the
project-wide process. Check every plate and verify the material family and
temperature settings before printing.

Use the plate selector in the review to compare plates. Studio layouts with
unambiguous object and instance IDs keep separate plates. The first maps to
the selected plate and further plates are appended. Geometry stays in the
source coordinate system. Layouts with different bed origins can need manual
placement. Ambiguous assignments fall back to a single plate with a warning.

**Confirm import** saves the original file and attribution with the draft.
**Cancel** drops the preview, including changes made under Edit settings.
Object names, transforms, solid object colors, available source profile names
and version are retained. A missing version is identified by the original
file digest. Project instructions, toolpaths, per-face paint, negative volumes
and modifiers are not applied. Check warnings about ordinary mesh conversion.

When you explicitly import a changed file again, Layerwork compares its digest
with the saved source at the same listing, repository path or local filename.
The new version is proposed on additional plates on a new branch. Accepting
protects any local draft with a checkpoint first. The existing parts and both
original files remain available. Canceling creates no branch. There is no
background update check. Renaming a local file without a source URL can
prevent the match. Conversely, files with the same name in different folders
can trigger the branch offer.
