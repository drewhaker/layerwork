#!/bin/sh
set -eu
umask 022
cd "$(dirname "$0")/.."
[ "$(dpkg --print-architecture)" = amd64 ] || { echo "This build targets Ubuntu amd64." >&2; exit 1; }
# UTC release day by default. Respect a reproducible-build environment.
if [ -z "${SOURCE_DATE_EPOCH:-}" ]; then
    day=$(awk '/^## [0-9]+\.[0-9]+\.[0-9]+ / { print $NF; exit }' CHANGELOG.md)
    SOURCE_DATE_EPOCH=$(date -u -d "$day 00:00:00" +%s)
    export SOURCE_DATE_EPOCH
fi
python3 packaging/build-release.py
version=$(cargo metadata --locked --no-deps --format-version=1 | python3 -c 'import json,sys; print(next(p["version"] for p in json.load(sys.stdin)["packages"] if p["name"]=="layerwork"))')
# Debian orders a tilde prerelease before the corresponding stable build.
debian_version=$(printf '%s' "$version" | sed 's/-rc/~rc/')
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
stage=$tmp/package
mkdir "$stage"
install -Dm755 "${CARGO_TARGET_DIR:-target}/release/layerwork" "$stage/usr/bin/layerwork"
./crates/import/step/build.sh "$stage/usr/bin"
strip --strip-unneeded "$stage/usr/bin/layerwork" "$stage/usr/bin/layerwork-step"
install -Dm644 packaging/layerwork.desktop "$stage/usr/share/applications/layerwork.desktop"
install -Dm644 packaging/layerwork.svg "$stage/usr/share/icons/hicolor/scalable/apps/layerwork.svg"
install -Dm644 packaging/layerwork.png "$stage/usr/share/icons/hicolor/256x256/apps/layerwork.png"
install -Dm644 README.md "$stage/usr/share/doc/layerwork/README.md"
install -Dm644 CHANGELOG.md "$stage/usr/share/doc/layerwork/CHANGELOG.md"
install -Dm644 NOTICE "$stage/usr/share/doc/layerwork/copyright"
for file in LICENSE NOTICE quickstart.md installation.md CONTRIBUTING.md CODE_OF_CONDUCT.md SECURITY.md docs/*.md docs/licenses/*.md docs/licenses/*.txt docs/dependency-licenses.csv docs/evidence/*.png packaging/layerwork.svg; do
    install -Dm644 "$file" "$stage/usr/share/doc/layerwork/$file"
done
mkdir -p "$stage/DEBIAN"
cat >"$stage/DEBIAN/control" <<CONTROL
Package: layerwork
Version: $debian_version
Architecture: amd64
Maintainer: Layerwork contributors <layerwork@localhost>
Section: graphics
Priority: optional
Depends: ca-certificates, libglib2.0-bin, ffmpeg, util-linux, libocct-data-exchange-7.6t64, libstdc++6, libc6 (>= 2.39), libgcc-s1, git (>= 1:2.28), libgl1, libegl1, libgl1-mesa-dri, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libxrandr2, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libwayland-egl1, libwayland-cursor0
Recommends: zenity, gnome-keyring
Description: Local design history and print preparation for makers
 Explore part variants, compare checkpoints and open editable build plates
 in Bambu Studio for review.
CONTROL
mkdir -p dist
dpkg-deb --root-owner-group --build "$stage" "dist/layerwork_${version}_amd64.deb"
