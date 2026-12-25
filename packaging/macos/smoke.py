"""Verify a trusted local Layerwork .app, .tar.gz or .dmg on Apple Silicon.

This runs the packaged executable. Only use packages you built or verified.
"""

import argparse
import os
import platform
import plistlib
import re
import subprocess
import sys
import tarfile
import tempfile
from contextlib import contextmanager
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
STEP = ROOT / "crates/import/step"
sys.path.insert(0, str(STEP))
import bundle_macos

APP_ID = "org.layerwork.Layerwork"
MIN_OS = "15.0"
NOTICES = {
    "opencascade": (
        "share/doc/opencascade/LICENSE_LGPL_21.txt",
        "share/doc/opencascade/OCCT_LGPL_EXCEPTION.txt",
    ),
    "tbb": ("LICENSE.txt",),
    "freetype": ("LICENSE.TXT",),
    "libpng": ("LICENSE",),
    "brotli": ("LICENSE",),
}


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def native_host():
    require(platform.system() == "Darwin" and platform.machine() == "arm64",
            "Run on an Apple Silicon Mac with native arm64 tools")
    require(int(platform.mac_ver()[0].split(".")[0]) >= 15, "macOS 15 or later is required")


def crate_version():
    cargo = (ROOT / "crates/app/Cargo.toml").read_text(encoding="utf-8")
    version = re.search(r'^version\s*=\s*"(\d+\.\d+\.\d+)"\s*$', cargo, re.M)
    require(version, "Expected a numeric app version in crates/app/Cargo.toml")
    return version[1]


def run(*args):
    subprocess.run(args, check=True)


@contextmanager
def mounted(image, *, writable=False):
    # Keep mounts outside the build tree. Never delete files on a busy volume.
    path = Path(tempfile.mkdtemp(prefix="Layerwork-mount-"))
    try:
        mode = "-readwrite" if writable else "-readonly"
        run("hdiutil", "attach", "-quiet", "-nobrowse", "-noautoopen", mode,
            "-mountpoint", path, image)
        try:
            yield path
        finally:
            run("hdiutil", "detach", "-quiet", path)
    finally:
        if path.is_dir() and not path.is_mount():
            path.rmdir()


def exercise(binary, version):
    with tempfile.TemporaryDirectory(prefix="Layerwork Test ") as work:
        root = Path(work).resolve()
        env = dict(HOME=str(root), XDG_DATA_HOME=str(root / "Library"), TMPDIR=str(root),
                   PATH="/usr/bin:/bin:/usr/sbin:/sbin", LANG="en_US.UTF-8",
                   GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)

        def cli(*args):
            return subprocess.check_output(
                [binary, *args], text=True, cwd=root, env=env, timeout=60
            ).strip()

        require(cli("--version") == version, "The executable version differs from the package")
        require("Layerwork" in cli("--help"), "The CLI help failed")
        project = root / "Two parts · 部品"
        cli("new", project)
        result = cli("import", project, STEP.parent / "tests/fixtures/blocks.step", "1", "--apply")
        require("2 parts" in result and "76.20 × 38.10 × 6.35 mm" in result,
                f"Unexpected STEP dimensions or solid count in {result}")
        cli("commit", project, "Check packaged STEP import")
        require("2 parts" in cli("inspect", project), "Reopening the imported project failed")


def verify_links(contents):
    frameworks = contents / "Frameworks"
    libraries = set(frameworks.glob("*.dylib"))
    require(any(p.name.startswith(("libTKDESTEP.", "libTKSTEP.")) for p in libraries),
            "Missing OCCT STEP library")
    app = contents / "MacOS/layerwork"
    helper = contents / "MacOS/layerwork-step"
    binaries = [app, helper, *libraries]
    headers = subprocess.check_output(["otool", "-arch", "arm64", "-l", *binaries], text=True)
    for value in re.findall(r"^\s*minos\s+([\d.]+)", headers, re.M):
        require(tuple(map(int, value.split(".")[:2])) <= (15, 0),
                f"A packaged binary needs macOS {value}, above the declared minimum")
    for binary in binaries:
        require(not binary.is_symlink(), f"Unexpected binary symlink {binary}")
        deps = bundle_macos.inspect(binary)
        require(not deps.rpaths, f"Unexpected runtime search paths in {binary}")
        for name in deps.loads:
            if name.startswith(("/System/Library/", "/usr/lib/")):
                continue
            expected = "@loader_path/../Frameworks/" if binary == helper else "@loader_path/"
            require(binary != app and name == expected + Path(name).name
                    and frameworks / Path(name).name in libraries,
                    f"Unbundled or missing dependency {name} in {binary}")


def verify_app(app, version):
    contents = app / "Contents"
    resources = contents / "Resources"
    run("plutil", "-lint", contents / "Info.plist")
    info = plistlib.loads((contents / "Info.plist").read_bytes())
    expected = dict(CFBundleIdentifier=APP_ID, CFBundleExecutable="layerwork",
                    CFBundleShortVersionString=version, CFBundleVersion=version,
                    CFBundleIconFile="Layerwork.icns", LSMinimumSystemVersion=MIN_OS)
    require(expected.items() <= info.items(), "Unexpected Layerwork bundle metadata")
    require((resources / "Layerwork.icns").read_bytes().startswith(b"icns"), "Missing app icon")
    run("codesign", "--verify", "--deep", "--strict", app)
    verify_links(contents)
    licenses = resources / "Licenses"
    for name in ("LICENSE", "NOTICE", "dependency-licenses.csv", "FreeType-FTL.txt", "Third-Party.txt"):
        require((licenses / name).stat().st_size > 0, f"Empty distribution notice {name}")
    manifest = (licenses / "step-dylibs.txt").read_text(encoding="utf-8").splitlines()
    libraries = {p.name for p in (contents / "Frameworks").glob("*.dylib")}
    require({Path(line).name for line in manifest} == libraries,
            "The STEP dependency list differs from the shipped libraries")
    for formula in {Path(line).parts[1] for line in manifest}:
        for name in NOTICES[formula]:
            require((licenses / formula / Path(name).name).stat().st_size > 0,
                    f"Missing {formula} notice")
    exercise(contents / "MacOS/layerwork", version)


def check(package, version):
    package = package.resolve(strict=True)
    if package.suffix == ".dmg":
        run("hdiutil", "verify", "-quiet", package)
        with mounted(package) as root:
            require(os.readlink(root / "Applications") == "/Applications", "Missing Applications link")
            app = root / "Layerwork.app"
            require((root / ".VolumeIcon.icns").read_bytes()
                    == (app / "Contents/Resources/Layerwork.icns").read_bytes(),
                    "Unexpected disk image icon")
            verify_app(app, version)
    elif package.name.endswith(".tar.gz"):
        with tempfile.TemporaryDirectory() as root, tarfile.open(package, "r:gz") as archive:
            for member in archive.getmembers():
                path = Path(member.name)
                require((member.isfile() or member.isdir()) and ".." not in path.parts
                        and path.parts[:1] == ("Layerwork.app",), f"Unexpected entry {member.name}")
            # Python 3.9 on older Xcode installations lacks extraction filters.
            # The checks above allow only files and directories within the app.
            filters = {"filter": "data"} if hasattr(tarfile, "data_filter") else {}
            archive.extractall(root, **filters)
            verify_app(Path(root) / "Layerwork.app", version)
    elif package.suffix == ".app":
        verify_app(package, version)
    else:
        raise ValueError(f"Expected a Layerwork .app, .tar.gz or .dmg, got {package}")
    print(f"Verified {package.name} for macOS arm64")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("packages", nargs="+", type=Path)
    parser.add_argument("--version", help="Expected app version, defaults to the checked-out crate")
    args = parser.parse_args()
    native_host()
    for artifact in args.packages:
        check(artifact, args.version or crate_version())
