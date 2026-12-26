# Install Layerwork

Layerwork is under development. Ubuntu 24.04 on 64-bit Intel or AMD hardware is the desktop configuration tested so far. macOS and Windows builds are experimental.

[Ubuntu](#install-on-ubuntu-2404) · [Homebrew](#homebrew) · [macOS](#macos) · [Windows](#windows) · [Quickstart](quickstart.md)

## Install on Ubuntu 24.04

### Get the package

To build locally, install the [Ubuntu build prerequisites and rustup](docs/testing.md#build-from-source). Run these commands from a directory where you keep source code. If you already have a checkout, start in its root and skip the first two commands.

```sh
git clone https://github.com/drewhaker/layerwork.git
cd layerwork
./packaging/build-deb.sh
./scripts/check-deb.sh
cd dist
```

If a prebuilt package is available on [GitHub Releases](https://github.com/drewhaker/layerwork/releases), you can download it instead. Check its SHA-256 digest against the release’s `SHA256SUMS`. Open a terminal in the download folder.

### Install and launch

The example uses `layerwork_0.20.3_amd64.deb`. Adjust the filename if your version differs. The temporary copy lets Ubuntu’s package installer read the file while keeping your home folder private.

```sh
(
  set -e
  layerwork_deb=$(mktemp /tmp/layerwork.XXXXXXXXXX.deb)
  trap 'rm -f -- "$layerwork_deb"' EXIT
  cp ./layerwork_0.20.3_amd64.deb "$layerwork_deb"
  chmod 0644 "$layerwork_deb"
  sudo apt install "$layerwork_deb"
)
```

Press **Super**, search for **Layerwork** and click the burgundy icon with the gold dot. You can also run `layerwork` in a terminal. The offline guides are in `/usr/share/doc/layerwork/`. To uninstall, run `sudo apt remove layerwork`.

If APT says “Download is performed unsandboxed as root,” check the installed version with `layerwork --version`. [What the APT notice means](docs/testing.md#troubleshooting)

## Homebrew

On x86-64 Linux or Apple Silicon macOS 15 and later, [Homebrew](docs/homebrew.md) installs the version published in the [Layerwork tap](https://github.com/drewhaker/homebrew-layerwork), using a verified prebuilt release bottle where available or pinned source otherwise.

```sh
brew install drewhaker/layerwork/layerwork
layerwork --version
```

## macOS

For Apple Silicon on macOS 15 or later, [build the Mac app](docs/releases.md#build-for-a-single-platform) or check [GitHub Releases](https://github.com/drewhaker/layerwork/releases) for a disk image. Open `Layerwork-0.20.3-macos-arm64.dmg` and drag Layerwork into Applications. The test build is signed locally and has no Apple notarization. macOS may prevent it from opening.

## Windows

On Windows x64, install [Git for Windows](https://gitforwindows.org/). [Build the Windows package](docs/releases.md#build-for-a-single-platform) or check [GitHub Releases](https://github.com/drewhaker/layerwork/releases) for an installer. The installer is unsigned. Check the source and release checksum before running `Layerwork-0.20.3-windows-x86_64-setup.exe`, then search for Layerwork in Start.

## Check your installation

Open **Settings** to check the version. If the command is on your path, you can also run `layerwork --version`. Follow the [quickstart](quickstart.md) to save a checkpoint and reproduce an export.

Layerwork can create projects and save 3MF files offline. Install [Bambu Studio](docs/studio.md) separately if you want to open plates there. Windows and macOS support saved photos and phone transfers. Direct webcam capture and video frame selection require Linux.

[Back to Layerwork](README.md) · [Troubleshooting](docs/testing.md#troubleshooting)
