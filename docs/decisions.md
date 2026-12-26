# Engineering decisions

The original brief in the source repository, `Layerwork-design.pdf`, gives the scenarios. The [acceptance matrix](acceptance.md) separates repeatable checks from equipment and account checks.

## Desktop and rendering

The Ubuntu amd64 application uses Rust 1.92.0, eframe and egui 0.31.1 with Glow. The native window and desktop entry share the Layerwork icon and class. Tests used X11 in Xvfb and native Wayland in headless Sway with Mesa software rendering. Physical touch hardware needs separate checks. [Ubuntu tests](testing.md)

The camera rasterizes solid triangles on the CPU with four depth samples per pixel and a 72 MiB sample buffer limit per camera. It caches the result between view or geometry changes. Depth testing keeps the visible walls of hollow, multicolor objects in front of their internal surfaces. Selection follows the visible solid even under a comparison overlay. Fit checks run on the actual placed geometry.

The workspace uses [Roboto and Lucide](licenses/README.md). Project start cards and the ChatGPT mark use supplied artwork. Interactive plate previews, individual part thumbnails, material colors and inlays come from the project data. The importer tests use models in the source tree at `fixtures/gallery`, generated locally with `scripts/generate-gallery.py`.

One background worker owns the current project and serializes writes. Separate workers handle sign-in, usage checks and local media. The desktop checks proposal identity against the starting project, branch, checkpoint, working state and edit generation. A cancellation before publishing a 3MF prevents a receipt and public file. The final save finishes once it has entered the journal.

## Geometry

Rust recipes retain dimensions, tool shapes and transforms. The editor uses earcutr 0.5 for planar outlines and golf_boolmesh 0.3 for triangle-based solid operations. The [STEP reader](import.md) is a bounded, separately launched C++ helper linked to Ubuntu’s Open CASCADE 7.6 libraries. CAD features are lost during tessellation. STL and 3MF file bytes remain accessible as immutable project assets. [Modeling limits](modeling.md)

Fit checks use [Bambu Studio’s nominal printer envelopes](printers.md), model-specific corner exclusions, positioned vertices and conservative convex footprints. A slot suggestion, a nominal fit and a successful 3MF round trip cannot establish physical tray contents, adhesion or slicer clearance. Those checks stay with the maker.

Color bands use a separate planar cut on the placed mesh. Spade 2.15.1 triangulates the intersection with constrained edges, including holes. Each interface is reused with opposite winding on the neighboring pieces. Volume, closed edges and single-precision placement checks guard against gaps and collapsed faces. The Studio writer groups these regions as parts of one build item.

Numbered pins use closed outlines for digits 1–5 on the faceted side of the shank. Each number replaces 0.6 mm of the body and requires at least 0.8 mm of backing toward the slot. Constrained triangulation follows the facets and preserves the opening in the 4. Body and inlay share a boundary with opposite winding. The shoulder ring recipe remains available for older checkpoints.

## Local data

The desktop keeps a default project location and the previous locations for discovery. It creates a single safe folder name for each project, reserves new folders before writing, and records the project identity. A managed rename updates the folder and the library under the project lock. External repositories and recovered bundles can keep their locations. Dated backups and restored copies appear in [Projects](recovery.md). The CLI retains explicit paths for scripting.

Git command arguments are passed directly. The project uses a versioned `models/scene.json` snapshot for ordered plates, recipes, transforms, material bindings, linked tests and attribution references. Keeping these together makes a branch or restore cover the complete assembly in one commit. Original files are content-addressed. The Git index, current branch and retained export snapshots serve different purposes. Exporting a draft keeps a private checkpoint without moving the branch. Branch drafts and pending imports stay under the project’s private Git directory.

The shared library uses rusqlite 0.31 with bundled SQLite. A pre-migration snapshot protects the previous schema. The library stores independent filament and process revisions, project indexes, slot plans, observations and export receipts. A [portable backup](recovery.md) includes the project, retained snapshots, evidence and validated artifacts. An externally renamed or deleted branch with a pending draft blocks backup until that draft can be accounted for. Future design schemas allow inspection of recognized fields only.

Design schema 8 adds the printer hardware for both A1 models to the checkpoint. Schema 7 added uniform scale, schema 6 added a linked pin digit and schema 5 pinned each band’s filament revision and cut positions. Earlier checkpoints migrate in memory when read. Historical exports keep their original serializer and filament order.

Library schema 8 adds the wider printer catalog without replacing saved hardware or tray confirmations. Library schema 7 records when users manage a spool. That lets an upgrade hide an untouched starter entry while preserving a spool even after it is unloaded. Schema 6 separated stock from profiles and bound tray confirmations to printer revisions. New projects carry Generic PLA locally. Creating or opening a project leaves the shared inventory alone. Backup format 4 includes the printer registry.

## Accounts, media and model sources

The [ChatGPT adapter](chatgpt.md) uses browser authorization, an ephemeral local callback with PKCE and the desktop Secret Service. It does not require an API key. Selecting the optional weekly meter starts a read-only Codex CLI session. The application never uses the CLI to submit design requests. Local answer fixtures and an actual weekly lookup cover different integration paths.

The send action binds one request to the selected account, model, project and historical view. Layerwork includes the current conversation and a bounded snapshot of all plates. Historical requests use the selected revision. The active selection takes priority if a project is large. Proposals can select another plate, add geometry and refer to compatible colors or identified parts. The app validates structured edits and previews them as a batch. Editing and approval still check the request identity, revision and live stock. A network failure or cancellation leaves the draft message available without a retry on repaint.

[Reviewed media](media.md) uses locally decoded crops and timestamped FFmpeg stills. A phone can transfer up to eight images through one temporary pairing. [Catalog adapters](discovery.md) accept direct HTTPS model files from supported hosts and use the browser for listings, sign-in and interactive downloads. The importer limits sources to 64 MiB and the project to one million triangles across all plates. A model cannot invoke a shell, download a file or start Studio.

## Distribution and compatibility

The versioned [Studio serializer](studio.md) writes a local 3MF, reads it back with independent checks, then publishes it. Studio receives the file as a single path argument without slicing or printer control. A failed launch leaves the validated file ready for retry. Historical serializers remain available for exact replay.

The native Debian package includes the Rust executable, STEP helper, a registered desktop entry and scalable and raster icons. Ubuntu supplies Git, shared OCCT libraries, FFmpeg and the desktop Secret Service. The ChatGPT adapter uses that service directly and verifies every write. [Declared dependency licenses](dependency-licenses.csv) are taken from Cargo metadata for Linux amd64, Apple Silicon macOS and Windows x64 (MSVC). Run `python3 scripts/update-licenses.py` to refresh the inventory. The lockfile pins versions. The list includes development dependencies. Ubuntu component notices are in each installed package’s `/usr/share/doc` directory. Layerwork uses [Apache 2.0](../LICENSE). See [third-party notices](licenses/README.md) for the included fonts, icons and mobile library.
