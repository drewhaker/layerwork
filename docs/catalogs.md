# Searching public example catalogs

Choose **Catalogs** in Create new → Search or Import part. Filter the local
index by title, creator, repository, format and license. Select a destination
plate. Click a title to download a mesh preview, or double-click it to open
review. Selecting a different result cancels an outstanding transfer. Closing
the dialog drops the preview. A failed download leaves the other entries and
**Local file** available. Use **Local file** offline for STL, STEP or 3MF.

The index is a curated set of ten examples at pinned commits. It does not
query arbitrary GitHub repositories, scrape sites or search the full web.
The other site tabs provide legacy handoff for user-supplied links.

| Source | Verified files and author | License |
| --- | --- | --- |
| [PrusaSlicer](https://github.com/prusa3d/PrusaSlicer/tree/e45e1e9d08781ef3aac1bfaed6af4be1e14b23fb/src/slic3r-shared/test/data) | PrusaSlicer contributors, three FDM 3MF test profiles for MK4 MMU3 and XL 5T | [AGPL-3.0 repository terms](https://github.com/prusa3d/PrusaSlicer/blob/e45e1e9d08781ef3aac1bfaed6af4be1e14b23fb/LICENSE) |
| [3MF samples](https://github.com/3MFConsortium/3mf-samples/tree/665e20dc4d7777fd4c9702bca86a2d4028440337/examples/core) | 3MF Consortium, four core 3MF primitives. Emmett Lalish, Dodeca Chain Loop 3MF | [BSD-2-Clause repository terms](https://github.com/3MFConsortium/3mf-samples/blob/665e20dc4d7777fd4c9702bca86a2d4028440337/LICENSE) for primitives. The chain's embedded license specifies CC BY-SA without a version. See [original listing](https://www.thingiverse.com/thing:31925). |
| [lib3mf](https://github.com/3MFConsortium/lib3mf/tree/bfb5df00057fae7e306c511fa7c6ff476dfaad28/SDK/Examples/Files) | 3MF Consortium, Helix STL and 3MF | [BSD-2-Clause repository terms](https://github.com/3MFConsortium/lib3mf/blob/bfb5df00057fae7e306c511fa7c6ff476dfaad28/LICENSE) |

These examples are downloaded on request. Layerwork ships only index metadata.
Check the original license and attribution before sharing. Profiles are test
inputs and may use different hardware. Inspect assignments before printing.
Layerwork never executes embedded toolpaths or scripts during import.

All three sources use anonymous HTTPS GET requests to the
[GitHub Contents API](https://docs.github.com/en/rest/repos/contents#get-repository-content).
GitHub sees the chosen public path, the app version and the requesting IP.
No project data, search words, credentials or local filenames are sent.
The sources share [GitHub's unauthenticated limit](https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api)
of 60 requests per IP per hour. Each preview uses one request. Reusing a
loaded preview for review costs no additional request. No automatic retries,
proxies or redirects. A shared service outage can affect all downloads.

## Release verification

On 2026-12-27 all ten entries were downloaded with the raw media type,
checked against their SHA-256 digests and decoded with the Layerwork importer.
The PrusaSlicer files contain printer, filament and print settings. Core sample
files and Helix provide geometry. The unlisted Wagon ZIP64 and degenerate
cube gears examples failed the decoder check and were excluded.

Before publishing an index revision, inspect attribution, file-specific terms
and metadata, record the exact commit and SHA-256 in
`crates/app/src/discovery/public.rs`, then run the opt-in network check.

```
cargo test --locked -p layerwork --bin layerwork verify_live_downloads -- --ignored
```

Each response is limited to 1 MiB and 20 seconds. Unverified bytes never
reach the model parser. Failure leaves the current project untouched.
