#!/bin/sh
# Exercise the local project journey in a disposable environment.
set -eu
cd "$(dirname "$0")/.."
cargo build --locked -p layerwork
app="${CARGO_TARGET_DIR:-target}/debug/layerwork"
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
export XDG_DATA_HOME="$scratch/data"
project="$scratch/Spice rack"
"$app" test demo "$project"
base=$(git -C "$project" rev-parse v2-baseline)
"$app" test five-pins "$project"
"$app" compare "$project" v2-baseline HEAD
first=$("$app" export "$project" HEAD "$scratch/exports")
id=${first%% *}
"$app" backup "$project" "$scratch/backup"
"$app" restore "$scratch/backup" "$scratch/restore"
export XDG_DATA_HOME="$scratch/restore/data-home"
restored="$scratch/restore/project"
test "$base" = "$(git -C "$restored" rev-parse v2-baseline)"
"$app" reproduce "$restored" "$id" "$scratch/reproduced"
original=$(find "$scratch/exports" -type f -name '*.3mf')
copy=$(find "$scratch/reproduced" -type f -name '*.3mf')
cmp "$original" "$copy"
printf '%s\n' 'PASS: the restored project reproduced the five-pin plate byte for byte.'
