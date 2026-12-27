# Offline installation and optional tools

Layerwork includes editable 3MF generation, project and material storage, STL import, and SQLite with FTS5. Check **Settings → Diagnostics → Local integrations** to verify linked full-text search against a temporary in-memory database. A slicer, network connection, provider account and provider CLI are all optional for local project work.

## Before going offline

Git 2.28 or newer is a required local runtime for project history. No Git hosting account is needed. Install the application and its platform dependencies before disconnecting.

| Package | Git | STEP import |
| --- | --- | --- |
| Ubuntu 24.04 amd64 | Debian package dependency | Bundled helper with system Open CASCADE libraries |
| macOS 15+ Apple Silicon | Install Git with Command Line Tools | App bundle contains the helper and libraries |
| Windows x64 | Install Git for Windows on PATH | Full installer includes the helper and runtime DLLs |
| Homebrew on Linux x64 or Apple Silicon | Formula dependency or system Git | Helper linked to Homebrew Open CASCADE |

STEP import uses the helper beside the executable. A missing helper leaves native projects, STL and 3MF available. The helper does not run Python or CadQuery.

## Configure a tool

1. Open **Settings → Export** to choose a slicer path and save it. To use automatic detection again, choose **Auto** and save.
2. For a provider CLI, open **Settings → Diagnostics → Local integrations**, enter its absolute executable path and choose **Save CLI path**. Save a blank field to restore automatic detection. An unavailable explicit path prevents automatic fallback. **Reset field** discards the unsaved path.
3. Choose **Rescan** after installing or moving a program. Rescanning checks paths locally and leaves manual choices in place. Restart Layerwork if the system PATH changed.
4. **Check version** runs the displayed program with `--version` in a temporary directory for up to five seconds. Only check a trusted application. A tool can open a window or use its own network connection. Layerwork supplies no project or credentials. A version number alone does not verify sign-in, billing, slicing or printer compatibility.

**Missing** means the program was absent. Check installation and the selected path. **Incompatible** means the file cannot run on this platform, lacks execute permission, or Git is too old. **Check failed** means Layerwork could not complete the check or recognize a version. Verify the program directly. No tool is installed automatically.

## Verify a clean profile

Use the [isolated desktop exercise](testing.md#check-the-desktop-in-five-minutes) without a slicer or provider CLI. Create a project, save a checkpoint, restart and reproduce the 3MF. Install or select a slicer, rescan, then launch an editable export. Check that the project, printer, material bindings and saved locations survive.
