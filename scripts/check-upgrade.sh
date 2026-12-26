#!/bin/sh
# Run against a previous installed release or a binary extracted from its .deb.
set -eu
cd "$(dirname "$0")/.."
old=${1:?Supply the path to the previous Layerwork executable}
new=${2:-${CARGO_TARGET_DIR:-target}/debug/layerwork}
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
export XDG_DATA_HOME="$scratch/private library"
project="$scratch/Original"
if "$old" test --help >/dev/null 2>&1; then
    "$old" test demo "$project"
    "$old" test five-pins "$project"
else
    "$old" demo "$project"
    "$old" five-pins "$project"
fi
first=$("$old" export "$project" HEAD "$scratch/export")
"$old" backup "$project" "$scratch/backup"
before=$(git -C "$project" rev-parse HEAD)
"$new" inspect "$project"
test "$before" = "$(git -C "$project" rev-parse HEAD)"
"$new" reproduce "$project" "${first%% *}" "$scratch/new"
"$new" restore "$scratch/backup" "$scratch/restore"
"$new" reproduce "$scratch/restore/project" "${first%% *}" "$scratch/restored"
original=$(find "$scratch/export" -name '*.3mf' -type f)
for path in "$scratch/new" "$scratch/restored"; do
    cmp "$original" "$(find "$path" -name '*.3mf' -type f)"
done
printf 'PASS: %s to %s preserved the checkpoint and both exports.\n' "$("$old" --version)" "$("$new" --version)"
