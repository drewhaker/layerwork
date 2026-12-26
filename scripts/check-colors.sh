#!/bin/sh
# Verify the generated meshes, Studio settings and replay in a disposable library.
set -eu
cd "$(dirname "$0")/.."
app=${1:-${CARGO_TARGET_DIR:-target}/debug/layerwork}
exec python3 - "$app" <<'PY'
from collections import Counter
import hashlib
import json
import math
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
import zipfile

if not __debug__:
    raise SystemExit("Run this test with Python assertions enabled.")


def run(*args):
    return subprocess.check_output([sys.argv[1], *args], text=True).strip()


def export(*args):
    export_id, digest, path = run(*args).split(maxsplit=2)
    file = Path(path)
    data = file.read_bytes()
    manifest = json.loads((file.parent / "manifest.json").read_text())
    assert manifest["export_id"] == export_id
    assert hashlib.sha256(data).hexdigest() == digest == manifest["sha256"]
    return manifest, file


def check_mesh(mesh, low, high):
    vertices = [tuple(float(v.get(k)) for k in "xyz") for v in mesh.findall("{*}vertices/{*}vertex")]
    faces = [tuple(int(t.get(k)) for k in ("v1", "v2", "v3"))
             for t in mesh.findall("{*}triangles/{*}triangle")]
    edges = Counter(pair for f in faces for pair in zip(f, f[1:] + f[:1]))
    assert edges and all(n == edges[b, a] == 1 for (a, b), n in edges.items()), "open or doubled edge"
    assert min(v[2] for v in vertices) == low and max(v[2] for v in vertices) == high

    def cap(z):
        return {tuple(sorted(vertices[i] for i in f)) for f in faces
                if all(vertices[i][2] == z for i in f)}

    return cap(low), cap(high)


def check_package(manifest, file):
    colors = ["#315AC5", "#388B85", "#F2B950", "#F16A5D"]
    with zipfile.ZipFile(file) as archive:
        model = ET.fromstring(archive.read("3D/3dmodel.model"))
        config = ET.fromstring(archive.read("Metadata/model_settings.config"))
        settings = json.loads(archive.read("Metadata/project_settings.config"))
    materials = manifest["materials"]
    assert [m["color"] for m in materials] == colors
    assert [m["slot"] for m in materials] == [1, 2, 3, 4]
    assert settings["filament_colour"] == [m["color"] for m in materials]
    assert settings["textured_plate_temp"] == ["55"] * 4
    assert len(config.findall("plate")) == manifest["plate_count"] == 2
    bands = manifest["assignments"]
    assert [a["plate"] for a in bands] == [1, 1, 1, 1, 2]
    cup = bands[0]["object_id"]
    assert {a["object_id"] for a in bands[:4]} == {cup}
    objects = [cup, bands[4]["object_id"]]
    assert len(set(objects)) == 2
    assert [int(item.get("objectid")) for item in model.findall("{*}build/{*}item")] == objects
    assert [int(item.get("value")) for item in config.findall(
        "plate/model_instance/metadata[@key='object_id']")] == objects
    resources = model.find("{*}resources")
    members = resources.findall(f"{{*}}object[@id='{cup}']/{{*}}components/{{*}}component")
    assert [int(c.get("objectid")) for c in members] == [a["mesh_id"] for a in bands[:4]]

    last = None
    for a, slot, low, high in zip(bands, [1, 2, 3, 4, 1], [0, 22, 44, 66, 0], [22, 44, 66, 88, 7]):
        obj, mid = a["object_id"], a["mesh_id"]
        part = config.find(f"object[@id='{obj}']/part[@id='{mid}']")
        extruder = int(part.find("metadata[@key='extruder']").get("value"))
        assert 1 <= extruder <= 4 and extruder == a["material_index"]
        assert materials[extruder - 1]["slot"] == slot
        mesh = resources.find(f"{{*}}object[@id='{mid}']/{{*}}mesh")
        bottom, top = check_mesh(mesh, low, high)
        if low:
            assert bottom and bottom == last, "adjacent color bands do not share their interface"
            # A 16-sided ring with a 2.4 mm wall. A sealed bore also has
            # closed edges, so check the area at every shared cross-section.
            area = sum(abs((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2
                       for a, b, c in bottom)
            assert math.isclose(area, 8 * math.sin(math.pi / 8) * (40**2 - 37.6**2))
        last = top


def slots(db):
    return db.execute("SELECT slot,profile_revision_id,color,confirmed_at FROM slot_assignment "
                      "WHERE printer_id='A1' ORDER BY slot").fetchall()


with tempfile.TemporaryDirectory(prefix="layerwork-colors-") as scratch:
    root = Path(scratch)
    os.environ["XDG_DATA_HOME"] = str(root / "local data")
    project = root / "Pencil cup"
    info, file = export("test", "color-demo", project, root / "original")
    check_package(info, file)
    scene = json.loads((project / "models/scene.json").read_text())
    assert scene["active"] == 0 and [p["id"] for p in scene["scene"]["parts"]] == ["cup"]
    tray, _ = export("export-plates", project, "HEAD", root / "tray", "2")
    assert len(tray["materials"]) == 1 and tray["materials"][0]["slot"] == 1
    library = root / "local data/layerwork/library.sqlite3"
    with sqlite3.connect(library) as db:
        rows = slots(db)
        assert len(rows) == 4 and all(r[3].endswith("Z") for r in rows)
        expected = {m["revision"]: m["slot"] for m in info["materials"]}
        assert {r[1]: r[0] for r in rows} == expected
        assert {r[1]: r[2] for r in rows} == {m["revision"]: m["color"] for m in info["materials"]}
        receipt = json.loads(db.execute("SELECT manifest FROM export WHERE export_id=?",
                                        (info["export_id"],)).fetchone()[0])
        assert receipt["studio"] == info and receipt["slot_plan"] == expected
        assert receipt["plates"] == [1, 2] and receipt["printer_snapshot"]["printer_id"] == "A1"
        cup_review, tray_review = receipt["plate_reviews"]
        assert cup_review["color_bands"] == scene["colors"] == {
            "cup": {"axis": "Z", "offsets_mm": [22, 44, 66], "profiles": [r[1] for r in rows]}
        }
        assert tray_review["color_bands"] == {}
        # Simulate empty spools only in the temporary library.
        db.execute("UPDATE filament SET available=0")
    run("backup", project, root / "backup")
    run("restore", root / "backup", root / "restored")
    os.environ["XDG_DATA_HOME"] = str(root / "unrelated library")
    replay, copy = export("reproduce", root / "restored/project", info["export_id"], root / "copy")
    assert copy.read_bytes() == file.read_bytes() and replay["materials"] == info["materials"]
    with sqlite3.connect(root / "restored/data-home/layerwork/library.sqlite3") as db:
        assert slots(db) == rows
        assert not db.execute("SELECT 1 FROM filament WHERE available").fetchone()
    print("PASS · Four closed color bands and a matching tray replayed exactly after stock changes and restore.")
PY
