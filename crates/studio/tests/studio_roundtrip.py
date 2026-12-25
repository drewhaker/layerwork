"""Exercise the locally installed Bambu Studio CLI using the Rust export fixtures."""
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from xml.etree import ElementTree
from zipfile import ZipFile


def verify(source, target):
    with ZipFile(source) as before, ZipFile(target) as after:
        def settings(archive):
            return json.loads(archive.read("Metadata/project_settings.config"))

        original, reopened = settings(before), settings(after)
        for key in ("printer_model", "nozzle_diameter", "curr_bed_type",
                    "outer_wall_speed", "filament_colour", "filament_settings_id",
                    "nozzle_temperature", "nozzle_temperature_initial_layer",
                    "textured_plate_temp", "textured_plate_temp_initial_layer"):
            assert original[key] == reopened[key], (key, original[key], reopened[key])

        def assignments(archive):
            config = ElementTree.fromstring(archive.read("Metadata/model_settings.config"))
            objects = config.findall("object")
            assert len(config.findall("plate/model_instance")) == len(objects)
            return [(o.find("metadata[@key='name']").get("value"),
                     o.find("metadata[@key='extruder']").get("value")) for o in objects]

        assert assignments(before) == assignments(after)
        models = [n for n in after.namelist() if n.startswith("3D/Objects/") and n.endswith(".model")]
        source_model = ElementTree.fromstring(before.read("3D/3dmodel.model"))
        build = ElementTree.fromstring(after.read("3D/3dmodel.model"))
        items = build.findall(".//{*}item")
        objects = source_model.findall(".//{*}object")
        assert len(items) == len(objects) == len(models)
        for item, filename, original_object in zip(items, sorted(models), objects):
            pose = list(map(float, item.attrib["transform"].split()))
            assert pose[:9] == [1, 0, 0, 0, 1, 0, 0, 0, 1]
            mesh = ElementTree.fromstring(after.read(filename))

            def vertices(node, offset):
                return sorted(tuple(float(v.attrib[key]) + dx for key, dx in zip("xyz", offset))
                              for v in node.findall(".//{*}vertex"))

            assert vertices(mesh, pose[9:]) == vertices(original_object, [0, 0, 0])
            assert len(mesh.findall(".//{*}triangle")) == len(original_object.findall(".//{*}triangle"))


def main(executable):
    with TemporaryDirectory(prefix="layerwork-studio-") as work:
        env = {**os.environ, "LAYERWORK_REFERENCE_DIR": work}
        subprocess.run(["cargo", "test", "-p", "layerwork-studio", "studio_reference_plates",
                        "--", "--ignored"], env=env, check=True)
        sources = sorted(Path(work).glob("*/plate-*.3mf"))
        assert len(sources) == 2
        for source in sources:
            subprocess.run([executable, "--datadir", str(Path(work) / "settings"),
                            "--outputdir", str(source.parent), "--export-3mf",
                            "reopened.3mf", str(source)], cwd=work, check=True)
            verify(source, source.with_name("reopened.3mf"))
            print("Verified", source.name)


if __name__ == "__main__":
    main(str(Path(sys.argv[1]).resolve()))
