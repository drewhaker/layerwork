#!/bin/sh
# A05/A06. The sample creates an example pair and an advisory slot plan.
set -eu
cd "$(dirname "$0")/.."
app=${1:-${CARGO_TARGET_DIR:-target}/debug/layerwork}
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
export XDG_DATA_HOME="$scratch/private library"
project="$scratch/Joint test"
result=$("$app" test joint-demo "$project" "$scratch/exports")
python3 - "$scratch/exports" <<'PY'
import json, pathlib, sys, zipfile
directory, = pathlib.Path(sys.argv[1]).iterdir()
manifest = json.loads((directory / "manifest.json").read_text())
body, inlay = manifest["materials"]
assert [body["slot"], inlay["slot"]] == [1, 3]
assert [body["nozzle_c"], inlay["nozzle_c"]] == [205, 220]
assert body["bed_c"] == inlay["bed_c"] == 55
one, two = manifest["assignments"]
assert one["object_id"] == two["object_id"]
assert [one["material_index"], two["material_index"]] == [1, 2]
with zipfile.ZipFile(directory / manifest["file"]) as z:
    settings = json.loads(z.read("Metadata/project_settings.config"))
    assert settings["layer_height"] == "0.16"
    assert settings["outer_wall_speed"] == ["40"]
    assert "layer_height" in settings["different_settings_to_system"][0]
PY
"$app" backup "$project" "$scratch/backup"
"$app" restore "$scratch/backup" "$scratch/restore"
"$app" reproduce "$scratch/restore/project" "${result%% *}" "$scratch/reproduced"
cmp "$(find "$scratch/exports" -name '*.3mf')" "$(find "$scratch/reproduced" -name '*.3mf')"
printf '%s\n' 'PASS: restored a multipart 0.16 mm pin with a 55 °C bed, separate nozzle values and an A1/A3 plan.'
