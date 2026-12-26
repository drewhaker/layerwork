"""Check local Bambu Studio's CLI or desktop Save Project As against a Layerwork project."""
import argparse
import json
import math
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from xml.etree import ElementTree
from zipfile import ZipFile

CORE_MODEL = "3D/3dmodel.model"
COMPONENT_PATH = "{http://schemas.microsoft.com/3dmanufacturing/production/2015/06}path"


def translation(link):
    # Layerwork bakes geometry into bed coordinates. Studio may recenter the
    # mesh and translate either its build item or its component on save.
    pose = list(map(float, link.get("transform", "1 0 0 0 1 0 0 0 1 0 0 0").split()))
    assert len(pose) == 12 and pose[:9] == [1, 0, 0, 0, 1, 0, 0, 0, 1], pose
    return pose[9:]


def metadata(node):
    return {m.get("key"): m.get("value") for m in node.findall("metadata")}


def plate(archive):
    """Resolve mesh IDs in their own model files, independent of file ordering."""
    config = ElementTree.fromstring(archive.read("Metadata/model_settings.config"))
    main = ElementTree.fromstring(archive.read(CORE_MODEL))
    assert main.get("unit") == "millimeter"
    objects = {o.get("id"): o for o in config.findall("object")}
    items = main.findall("./{*}build/{*}item")
    beds = config.findall("plate")
    assert 1 <= len(beds) <= 36
    membership = {}
    for number, bed in enumerate(beds, start=1):
        data = metadata(bed)
        assert data["plater_id"] == str(number)
        instances = [metadata(i) for i in bed.findall("model_instance")]
        assert instances
        for instance in instances:
            assert instance["instance_id"] == "0"
            oid = instance["object_id"]
            assert oid not in membership
            membership[oid] = (number, data["plater_name"])
    assert len(items) == len(membership) == len(objects)
    assert membership.keys() == objects.keys()
    assert {i.get("objectid") for i in items} == objects.keys()

    resources = {}

    def resource(link):
        path = link.get(COMPONENT_PATH, CORE_MODEL).lstrip("/")
        if path not in resources:
            model = main if path == CORE_MODEL else ElementTree.fromstring(archive.read(path))
            assert model.get("unit") == "millimeter"
            resources[path] = {o.get("id"): o for o in model.findall("./{*}resources/{*}object")}
        return resources[path][link.get("objectid")]

    result = []
    for item in items:
        assert item.get("printable", "1") == "1"
        obj = objects[item.get("objectid")]
        data = metadata(obj)
        links = resource(item).findall("./{*}components/{*}component") or [item]
        parts = obj.findall("part")
        assert len(links) == len(parts)
        for link, part in zip(links, parts):
            assert link.get("objectid") == part.get("id")
            info = metadata(part)
            if len(parts) > 1:
                assert "extruder" in info
            extruder = info.get("extruder", data["extruder"])
            bed, label = membership[item.get("objectid")]
            identity = (bed, label, data["name"], data["extruder"], len(parts), info["name"], extruder)
            mesh = resource(link).find("{*}mesh")
            offset = translation(item)
            if link is not item:
                offset = [a + b for a, b in zip(offset, translation(link))]
            vertices = [
                tuple(float(v.get(key)) + d for key, d in zip("xyz", offset))
                for v in mesh.findall("./{*}vertices/{*}vertex")
            ]
            faces = [
                tuple(int(t.get(key)) for key in ("v1", "v2", "v3"))
                for t in mesh.findall("./{*}triangles/{*}triangle")
            ]
            assert vertices and faces
            result.append((identity, vertices, faces))
    return result


def verify(source, target):
    with ZipFile(source) as before, ZipFile(target) as after:
        original = json.loads(before.read("Metadata/project_settings.config"))
        reopened = json.loads(after.read("Metadata/project_settings.config"))
        for key, value in original.items():
            # Desktop regenerates this internal override list against its
            # installed profiles. Compare the actual settings it applied.
            if key != "different_settings_to_system":
                assert value == reopened[key], (key, value, reopened[key])
        expected, actual = plate(before), plate(after)
        assert len(expected) == len(actual)
        for (part, vertices, faces), (found, points, triangles) in zip(expected, actual):
            assert part == found, (part, found)
            assert len(vertices) == len(points) and faces == triangles, part
            # Studio converts the 3MF's coordinates to single precision.
            error = max(math.dist(a, b) for a, b in zip(vertices, points))
            assert error < 0.00005, (part, error)
            print(f"Plate {part[0]} · {part[5]} · filament {part[6]} · {len(faces)} faces · max error {error:.6f} mm")
        print("Verified", original["printer_model"], source.name)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path, nargs="?", help="Bambu Studio executable")
    modes = parser.add_mutually_exclusive_group()
    modes.add_argument("--catalog", action="store_true", help="test every printer and nozzle combination")
    modes.add_argument("--project", type=Path, help="test a specific Layerwork export")
    modes.add_argument("--compare", type=Path, nargs=2, metavar=("ORIGINAL", "SAVED"),
                       help="compare a desktop Save Project As copy without starting Studio")
    args = parser.parse_args()
    if not __debug__:
        parser.error("Python assertion checks must be enabled")
    if args.compare:
        verify(*args.compare)
        return
    if args.executable is None:
        parser.error("provide the path to Studio, or use --compare")
    with TemporaryDirectory(prefix="layerwork-studio-") as work:
        root = Path(work)
        if args.project:
            sources = [args.project.resolve(strict=True)]
        else:
            fixture = "studio_catalog_plates" if args.catalog else "studio_reference_plates"
            subprocess.run(["cargo", "test", "--locked", "-p", "layerwork-studio",
                            fixture, "--", "--ignored"],
                           env={**os.environ, "LAYERWORK_REFERENCE_DIR": work}, check=True)
            sources = sorted(root.glob("*/plate-*.3mf"))
            assert len(sources) == (64 if args.catalog else 6), len(sources)
        env = {**os.environ, "XDG_CONFIG_HOME": str(root / "config"),
               "XDG_CACHE_HOME": str(root / "cache"), "XDG_DATA_HOME": str(root / "data")}
        for index, source in enumerate(sources):
            output = root / f"run-{index}"
            output.mkdir()
            subprocess.run([args.executable.resolve(strict=True), "--datadir", root / "preferences",
                            "--outputdir", output, "--export-3mf", "reopened.3mf", source],
                           env=env, cwd=output, check=True, timeout=120)
            verify(source, output / "reopened.3mf")


if __name__ == "__main__":
    main()
