#!/usr/bin/env bash
# Launch a local Ubuntu candidate without installing it or opening the usual library.
set -euo pipefail
umask 077
here=$(cd -- "$(dirname -- "$0")" && pwd)
version=${1:-}
if [[ -z "$version" ]]; then
    for dir in "$here" "$here/../dist" "$PWD"; do
        latest=$(printf '%s\n' "$dir"/layerwork_*-rc*_amd64.deb | sort -V | tail -1)
        if [[ -f "$latest" ]]; then
            version=${latest##*/layerwork_}
            version=${version%_amd64.deb}
            break
        fi
    done
fi
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+-rc[1-9][0-9]*$ ]] || {
    echo 'Usage: try-candidate.sh [0.33.0-rc1]' >&2
    exit 2
}
pkg="layerwork_${version}_amd64.deb"
for dir in "$here" "$here/../dist" "$PWD"; do
    if [[ -f "$dir/$pkg" ]]; then
        cd "$dir"
        break
    fi
done
if [[ -f "$pkg.sha256" ]]; then
    sha256sum --check "$pkg.sha256"
elif [[ -f SHA256SUMS ]]; then
    sha256sum --check SHA256SUMS
else
    echo "Missing $pkg or its checksum. Keep the two together." >&2
    exit 1
fi
test "$(dpkg-deb -f "$pkg" Package)" = layerwork
test "$(dpkg-deb -f "$pkg" Version)" = "${version/-/\~}"
profile="${XDG_STATE_HOME:-$HOME/.local/state}/layerwork-candidates/$version"
mkdir -p "$profile/home"
app=$(mktemp -d)
trap 'rm -rf -- "$app"' EXIT
dpkg-deb -x "$pkg" "$app"
echo "Layerwork $version · Test profile at $profile"
# Keep the original display authorization when switching HOME.
export XAUTHORITY="${XAUTHORITY:-$HOME/.Xauthority}"
export HOME="$profile/home" XDG_DATA_HOME="$profile/data" XDG_CONFIG_HOME="$profile/config"
export XDG_CACHE_HOME="$profile/cache" XDG_STATE_HOME="$profile/state"
export DBUS_SESSION_BUS_ADDRESS=unix:path=/dev/null
cd "$HOME"
"$app/usr/bin/layerwork" gui
