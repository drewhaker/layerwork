#!/bin/sh
# Rebuild the committed platform icons from the same vector master.
# Ubuntu maintainer dependencies are librsvg2-bin and icoutils.
set -eu
cd "$(dirname "$0")"
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
set --
for size in 16 24 32 48 64 128 256 1024; do
    png="$tmp/$size.png"
    rsvg-convert -w "$size" -h "$size" layerwork.svg -o "$png"
    case "$size" in
        1024) install -m644 "$png" macos/layerwork-1024.png ;;
        256) install -m644 "$png" layerwork.png
             set -- "$@" --raw "$png" ;;
        *) set -- "$@" "$png" ;;
    esac
done
icotool --create --output="$tmp/layerwork.ico" "$@"
install -m644 "$tmp/layerwork.ico" windows/layerwork.ico
