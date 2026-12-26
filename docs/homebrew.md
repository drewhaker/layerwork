# Install Layerwork with Homebrew

Use [Homebrew](https://brew.sh/) on an Apple Silicon Mac running macOS 15 or later, or on an x86-64 Linux desktop. You need read access to the private repository. Sign in to Git for HTTPS first. The first command should print a commit without prompting for a password.

```sh
git ls-remote https://github.com/mahaker1219/layerwork.git refs/tags/0.15.0
brew tap mahaker1219/layerwork https://github.com/mahaker1219/layerwork.git
brew trust --formula mahaker1219/layerwork/layerwork
brew install mahaker1219/layerwork/layerwork
```

Use a current Homebrew release with [formula trust](https://docs.brew.sh/Manpage#trust-options-target-). The [two-argument tap command](https://docs.brew.sh/Taps) uses Layerwork’s own repository. Homebrew builds the tagged source with Rust, CMake and [Open CASCADE](https://formulae.brew.sh/formula/opencascade). Allow several minutes for the first installation.

## Launch and verify

Run `layerwork` to open the desktop or `layerwork --help` for command-line options.

- On macOS, run `open "$(brew --prefix layerwork)/Layerwork.app"`. You can keep its icon in the Dock.
- On Linux, run the following commands once to add Layerwork to your desktop launcher if it does not already appear.

```sh
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
mkdir -p "$apps"
ln -s "$(brew --prefix layerwork)/share/applications/layerwork.desktop" "$apps/layerwork.desktop"
```

Run `layerwork --version` to check the installed version. Run `brew test mahaker1219/layerwork/layerwork` to import a two-part STEP model, save a checkpoint and reopen the design in a temporary project. Install Bambu Studio separately to slice and print.

For updates, run `brew update` and then `brew upgrade mahaker1219/layerwork/layerwork`. Homebrew manages the programs and libraries. Your projects, settings and filament inventory live outside the installation.
