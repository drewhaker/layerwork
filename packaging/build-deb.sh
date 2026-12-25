#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
[ "$(dpkg --print-architecture)" = amd64 ] || { echo "This build targets Ubuntu amd64." >&2; exit 1; }
cargo build --locked --release -p layerwork
version=$(cargo metadata --locked --no-deps --format-version=1 | python3 -c 'import json,sys; print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"]=="layerwork"))')
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
install -Dm755 "${CARGO_TARGET_DIR:-target}/release/layerwork" "$stage/usr/bin/layerwork"
./crates/import/step/build.sh "$stage/usr/bin"
strip --strip-unneeded "$stage/usr/bin/layerwork" "$stage/usr/bin/layerwork-step"
install -Dm644 packaging/layerwork.desktop "$stage/usr/share/applications/layerwork.desktop"
install -Dm644 packaging/layerwork.svg "$stage/usr/share/icons/hicolor/scalable/apps/layerwork.svg"
install -Dm644 packaging/layerwork.png "$stage/usr/share/icons/hicolor/256x256/apps/layerwork.png"
mkdir -p "$stage/DEBIAN"
cat >"$stage/DEBIAN/control" <<CONTROL
Package: layerwork
Version: $version
Architecture: amd64
Maintainer: Layerwork contributors <layerwork@localhost>
Section: graphics
Priority: optional
Depends: ca-certificates, libglib2.0-bin, libsecret-tools, ffmpeg, util-linux, libocct-data-exchange-7.6t64, libstdc++6, libc6 (>= 2.39), libgcc-s1, git, libgl1, libegl1, libgl1-mesa-dri, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libxrandr2, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libwayland-egl1, libwayland-cursor0
Recommends: zenity, gnome-keyring
Description: Local design history and print preparation for makers
 Explore part variants, compare checkpoints and hand an editable plate
 to Bambu Studio for review.
CONTROL
mkdir -p dist
dpkg-deb --root-owner-group --build "$stage" "dist/layerwork_${version}_amd64.deb"
