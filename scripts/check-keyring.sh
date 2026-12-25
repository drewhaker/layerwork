#!/bin/bash
# Integration test with a new Secret Service. Never inherit the desktop bus.
set -euo pipefail
cd "$(dirname "$0")/.."
binary=$(cargo test --locked -p layerwork-chatgpt --lib --no-run --message-format=json |
    python3 -c 'import json,sys
exe, = [p["executable"] for p in map(json.loads, sys.stdin) if p.get("executable") and p["target"]["name"] == "layerwork_chatgpt"]
print(exe)')
base=$(mktemp -d)
trap 'rm -rf "$base"' EXIT
mkdir -m700 "$base"/{home,run,config,data,cache}
env -i PATH=/usr/bin:/bin HOME="$base/home" XDG_RUNTIME_DIR="$base/run" \
    XDG_CONFIG_HOME="$base/config" XDG_CACHE_HOME="$base/cache" XDG_DATA_HOME="$base/data" \
    LAYERWORK_ISOLATED_KEYRING="$base" dbus-run-session -- bash -euo pipefail -c '
    printf "disposable\n" | gnome-keyring-daemon --foreground --unlock --components=secrets \
        --control-directory="$XDG_RUNTIME_DIR/keyring" >/dev/null &
    daemon_pid=$!
    trap "kill $daemon_pid || true" EXIT
    for i in {1..150}; do
        if test -S "$XDG_RUNTIME_DIR/keyring/control"; then break; fi
        sleep .02
    done
    test -S "$XDG_RUNTIME_DIR/keyring/control"
    "$1" --ignored --exact store::tests::isolated_secret_service
' shell "$binary"
