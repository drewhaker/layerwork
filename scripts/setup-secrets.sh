#!/usr/bin/env bash
# Download only during setup. A normal commit never reaches the network.
set -euo pipefail
umask 077
if [[ $# -gt 1 || ( $# -eq 1 && "$1" != --install-only ) ]]; then
    echo "Usage: bash scripts/setup-secrets.sh [--install-only]" >&2
    exit 2
fi
cd "$(git rev-parse --show-toplevel)"
source scripts/pin-secrets.sh

if [[ ! -x "$scanner" ]] || ! matches_sha256 "$scanner" "$binary_hash"; then
    mkdir -p "$tool_dir"
    tmp=$(mktemp -d "$tool_dir/install.XXXXXXXX")
    trap 'rm -r -- "$tmp" </dev/null' EXIT
    if [[ -n "${LAYERWORK_GITLEAKS_SOURCE:-}" ]]; then
        cp "$LAYERWORK_GITLEAKS_SOURCE" "$tmp/$program"
    else
        archive="gitleaks_${version}_${platform}.tar.gz"
        if [[ "$program" == *.exe ]]; then archive="gitleaks_${version}_${platform}.zip"; fi
        curl -q --fail --silent --show-error --location --retry 2 --connect-timeout 15 \
            --max-time 180 --proto '=https' --proto-redir '=https' \
            "https://github.com/gitleaks/gitleaks/releases/download/v$version/$archive" -o "$tmp/$archive"
        matches_sha256 "$tmp/$archive" "$archive_hash" || {
            echo "Gitleaks archive checksum mismatch. Installation stopped." >&2
            exit 2
        }
        if [[ "$archive" == *.zip ]] && command -v unzip >/dev/null; then
            unzip -p "$tmp/$archive" "$program" > "$tmp/$program"
        else
            # macOS and Windows ship bsdtar. Linux tar recognizes gzip on read.
            tar -xOf "$tmp/$archive" "$program" > "$tmp/$program"
        fi
    fi
    matches_sha256 "$tmp/$program" "$binary_hash" || {
        echo "Gitleaks binary checksum mismatch. Installation stopped." >&2
        exit 2
    }
    chmod 755 "$tmp/$program"
    mv "$tmp/$program" "$scanner"
fi
require_scanner
echo "Verified Gitleaks $version for $platform."
if [[ $# -eq 1 ]]; then exit 0; fi

# Avoid silently displacing a separate hook manager or existing local hooks.
if existing=$(git config --get core.hooksPath); then
    if [[ "$existing" != .githooks ]]; then
        echo "An existing hooks path is configured. See docs/secrets.md for integration." >&2
        exit 2
    fi
else
    for hook in "$common"/hooks/*; do
        if [[ -f "$hook" && -x "$hook" && "$hook" != *.sample ]]; then
            echo "Existing local hooks found. See docs/secrets.md for integration." >&2
            exit 2
        fi
    done
fi
[[ -x .githooks/pre-commit ]] || { echo "The checked-in pre-commit hook must be executable." >&2; exit 2; }
git config --local core.hooksPath .githooks
echo "Enabled the staged secret check for this clone."
