#!/bin/bash
# Run a test on a private session bus with an unlocked, disposable keyring.
set -euo pipefail
base=$(mktemp -d)
trap 'rm -rf -- "$base"' EXIT
mkdir -m700 "$base"/{home,run,config,data,cache}
# Give the bus and all of its services the same isolated profile.
env -i PATH=/usr/bin:/bin HOME="$base/home" XDG_RUNTIME_DIR="$base/run" \
    XDG_CONFIG_HOME="$base/config" XDG_CACHE_HOME="$base/cache" XDG_DATA_HOME="$base/data" \
    LAYERWORK_ISOLATED_KEYRING="$base" dbus-run-session -- bash -euo pipefail -c '
    cd "$HOME"
    printf "disposable\n" | gnome-keyring-daemon --foreground --unlock --components=secrets \
        --control-directory="$XDG_RUNTIME_DIR/keyring" >/dev/null &
    daemon_pid=$!
    trap "kill $daemon_pid 2>/dev/null || true; wait $daemon_pid 2>/dev/null || true" EXIT
    # A socket can appear before the daemon owns the service. Query the bus
    # without activating a second, locked daemon through secret-tool.
    for i in {1..200}; do
        kill -0 "$daemon_pid"
        if dbus-send --session --print-reply=literal --dest=org.freedesktop.DBus \
            /org/freedesktop/DBus org.freedesktop.DBus.NameHasOwner string:org.freedesktop.secrets \
            | grep -q "boolean true"; then
            test -S "$XDG_RUNTIME_DIR/keyring/control"
            test -d "$XDG_DATA_HOME/keyrings"
            "$@"
            exit 0
        fi
        sleep .025
    done
    echo "The isolated Secret Service did not become ready." >&2
    exit 1
' private-keyring "$@"
