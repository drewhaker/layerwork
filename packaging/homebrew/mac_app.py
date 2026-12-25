"""Use the release metadata and logo while keeping OCCT managed by Homebrew."""

import plistlib
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "macos"))
import build
import smoke


def make_app(prefix):
    app = prefix / "Layerwork.app"
    contents = app / "Contents"
    macos = contents / "MacOS"
    resources = contents / "Resources"
    macos.mkdir(parents=True)
    resources.mkdir()
    (contents / "Info.plist").write_bytes(plistlib.dumps(build.metadata(smoke.crate_version())))
    with tempfile.TemporaryDirectory() as work:
        build.make_icon(Path(work), resources / "Layerwork.icns")
    for name in ("layerwork", "layerwork-step"):
        shutil.move(prefix / "bin" / name, macos / name)
    for target in (macos / "layerwork-step", app):
        subprocess.run(["codesign", "--force", "--sign", "-", "--timestamp=none", target], check=True)


if __name__ == "__main__":
    make_app(Path(sys.argv[1]))
