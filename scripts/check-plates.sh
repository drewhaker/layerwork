#!/bin/sh
# Exercise A01/A06/A09 in a disposable user library. No Studio or printer required.
set -eu
cd "$(dirname "$0")/.."
app=${1:-${CARGO_TARGET_DIR:-target}/debug/layerwork}
exec python3 - "$app" <<'PY'
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
import zipfile

if not __debug__:
    raise SystemExit("Run this test with Python assertions enabled.")


def run(*args):
    return subprocess.check_output([sys.argv[1], *args], text=True).strip()


def artifact(*args):
    export_id, sha, path = run(*args).split(maxsplit=2)
    file = Path(path)
    data = file.read_bytes()
    metadata = json.loads((file.parent / "manifest.json").read_text())
    assert metadata["export_id"] == export_id
    assert hashlib.sha256(data).hexdigest() == sha == metadata["sha256"]
    with zipfile.ZipFile(file) as archive:
        config = ET.fromstring(archive.read("Metadata/model_settings.config"))
        settings = json.loads(archive.read("Metadata/project_settings.config"))
    assert settings["filament_colour"] == [m["color"] for m in metadata["materials"]]
    assert len(config.findall("plate")) == metadata["plate_count"]
    for i, plate in enumerate(config.findall("plate"), start=1):
        entries = [item for item in metadata["assignments"] if item["plate"] == i]
        assert entries
        objs = [int(n.get("value")) for n in plate.findall("model_instance/metadata[@key='object_id']")]
        assert len(objs) == len(set(objs))
        assert {e["object_id"] for e in entries} == set(objs)
        for obj in objs:
            parts = config.findall(f"object[@id='{obj}']/part")
            assert [int(p.find("metadata[@key='extruder']").get("value")) for p in parts] == [
                e["material_index"] for e in entries if e["object_id"] == obj
            ]
    return export_id, metadata, data


with tempfile.TemporaryDirectory(prefix="layerwork-plates-") as scratch:
    root = Path(scratch)
    os.environ["XDG_DATA_HOME"] = str(root / "local data")
    project = root / "Three plates"
    original, info, data = artifact("test", "plates-demo", project, root / "full")
    assert [m["slot"] for m in info["materials"]] == [1, 3]
    assert [p["material_indices"] for p in info["plates"]] == [[1], [1, 2], [2]]
    assert [a["material_index"] for a in info["assignments"]] == [1, 1, 2, 2]
    run("export-plates", project, "HEAD", root / "first", "1")
    assert artifact("export-plates", project, "HEAD", root / "all", "all")[2] == data
    subset, ordered, pair = artifact("export-plates", project, "HEAD", root / "some", "3,1")
    assert ordered["plate_count"] == 2
    assert [a["part"] for a in ordered["assignments"]] == ["clip-1", "pin-3"]
    assert [m["slot"] for m in ordered["materials"]] == [3, 1]
    rejected = root / "invalid"
    for selection in ["", "0", "4", "2,2", "1,3,", "all,2"]:
        proc = subprocess.run([sys.argv[1], "export-plates", project, "HEAD", rejected, selection],
                              capture_output=True)
        assert proc.returncode != 0 and not rejected.exists(), selection
    run("backup", project, root / "backup")
    run("restore", root / "backup", root / "new location")
    restored = root / "new location" / "project"
    os.environ["XDG_DATA_HOME"] = str(root / "unrelated library")
    for export_id, expected in [(original, data), (subset, pair)]:
        assert artifact("reproduce", restored, export_id, root / "replayed")[2] == expected
    print("PASS: full and reordered subset projects retained plates, extruders and exact 3MF bytes after restore.")

    rack = root / "Spice rack"
    export_id, example, data = artifact("test", "spice-demo", rack, root / "example")
    assert [m["slot"] for m in example["materials"]] == [1, 3]
    assert example["plates"][0]["groups"] == [
        [f"pin-{n}", f"pin-{n}-inlay"] for n in range(1, 6)
    ]
    assert [a["material_index"] for a in example["assignments"]] == [1, 2] * 5 + [1] * 6
    assert len({a["object_id"] for a in example["assignments"]}) == 11
    assert artifact("export-plates", rack, "HEAD", root / "again", "all")[2] == data
    run("backup", rack, root / "example-backup")
    run("restore", root / "example-backup", root / "recovered")
    copy = root / "recovered" / "project"
    assert artifact("reproduce", copy, export_id, root / "example-replayed")[2] == data
    print("PASS: five numbered pin pairs and six clips survive backup, restore and byte-identical export.")
PY
