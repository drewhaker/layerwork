#!/bin/sh
# Check the staged Ubuntu package without changing the host installation.
set -eu
cd "$(dirname "$0")/.."
version=$(awk -F '"' '/^version = "/ {print $2; exit}' crates/app/Cargo.toml)
pkg=${1:-"dist/layerwork_${version}_amd64.deb"}
[ "$(dpkg-deb -f "$pkg" Package)" = layerwork ]
[ "$(dpkg-deb -f "$pkg" Version)" = "$version" ]
[ "$(dpkg-deb -f "$pkg" Architecture)" = amd64 ]
root=$(mktemp -d)
trap 'rm -rf -- "$root"' EXIT
dpkg-deb --extract "$pkg" "$root"
test "$(stat -c %a "$root")" = 755
[ "$("$root/usr/bin/layerwork" --version)" = "$version" ]
for exe in layerwork layerwork-step; do
    file="$root/usr/bin/$exe"
    test "$(stat -c %a "$file")" = 755
    for dir in "$(pwd -P)" "${CARGO_HOME:-$HOME/.cargo}" "$HOME"; do
        if [ "${#dir}" -gt 1 ] && LC_ALL=C grep -aqF -- "$dir/" "$file"; then
            echo "$exe contains a local build path" >&2
            exit 1
        fi
    done
done
for file in README.md CHANGELOG.md docs/*.md docs/dependency-licenses.csv docs/evidence/*.png packaging/layerwork.svg; do
    cmp "$file" "$root/usr/share/doc/layerwork/$file"
done
cmp packaging/layerwork.desktop "$root/usr/share/applications/layerwork.desktop"
cmp packaging/layerwork.png "$root/usr/share/icons/hicolor/256x256/apps/layerwork.png"
cmp packaging/layerwork.svg "$root/usr/share/icons/hicolor/scalable/apps/layerwork.svg"
echo "Verified Layerwork $version, native launchers, guide, icons and local path remapping."
