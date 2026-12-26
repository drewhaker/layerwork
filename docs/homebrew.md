# Install Layerwork with Homebrew

Use [Homebrew](https://brew.sh/) on an Apple Silicon Mac running macOS 15 or later, or on an x86-64 Linux desktop.

```sh
brew install drewhaker/layerwork/layerwork
layerwork --version
```

The full name lets Homebrew [find the tap](https://docs.brew.sh/Taps) and [trust this formula](https://docs.brew.sh/Tap-Trust) in one step. Check [the published version](https://github.com/drewhaker/homebrew-layerwork/blob/main/VERSION) if you are comparing it with a development build. The tap installs verified prebuilt release bottles on supported Linux x64 and macOS 15+ Apple Silicon systems. When a bottle is unavailable, Homebrew builds the pinned source with Rust, CMake and [Open CASCADE](https://formulae.brew.sh/formula/opencascade); allow several minutes for a source build.

If you previously ran `brew tap drewhaker/layerwork https://github.com/drewhaker/layerwork.git`, use `brew tap-info drewhaker/layerwork` to check its remote. To switch an old checkout to the [dedicated tap](https://github.com/drewhaker/homebrew-layerwork), uninstall the old formula if it is installed, run `brew untap drewhaker/layerwork`, then use the install command above. Projects and inventory live outside Homebrew.

## Launch and verify

Run `layerwork` to open the desktop or `layerwork --help` for command-line options.

- On macOS, run `open "$(brew --prefix layerwork)/Layerwork.app"`. You can keep its icon in the Dock.
- On Linux, run the following commands once to add Layerwork to your desktop launcher if it does not already appear.

```sh
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
mkdir -p "$apps"
ln -s "$(brew --prefix layerwork)/share/applications/layerwork.desktop" "$apps/layerwork.desktop"
```

Run `layerwork --version` to check the installed version. Run `brew test drewhaker/layerwork/layerwork` to import a two-part STEP model, save a checkpoint and reopen the design in a temporary project. Install Bambu Studio separately to slice and print.

For updates, run `brew update` and then `brew upgrade drewhaker/layerwork/layerwork`. Homebrew manages the programs and libraries. Your projects, settings and filament inventory live outside the installation.
