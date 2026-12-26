"""Make and test a local Apple Silicon disk image and tar archive.

Use macOS 15 with Xcode tools, Homebrew CMake and opencascade installed.

    MACOSX_DEPLOYMENT_TARGET=15.0 python3 packaging/build-release.py
    python3 -B packaging/macos/build.py --binary target/release/layerwork --output dist

Signs ad hoc for local testing. Public distribution still requires Developer ID
signing of all nested code and the container, plus notarization and stapling.
"""

import argparse
import os
import plistlib
import shutil
import subprocess
import tarfile
import tempfile
from contextlib import redirect_stdout
from pathlib import Path

import smoke
from smoke import APP_ID, MIN_OS, NOTICES, ROOT, STEP, bundle_macos, require, run


def metadata(version):
    return dict(
        CFBundleDevelopmentRegion="en",
        CFBundleDisplayName="Layerwork",
        CFBundleName="Layerwork",
        CFBundleExecutable="layerwork",
        CFBundleIdentifier=APP_ID,
        CFBundleIconFile="Layerwork.icns",
        CFBundleInfoDictionaryVersion="6.0",
        CFBundlePackageType="APPL",
        CFBundleShortVersionString=version,
        CFBundleVersion=version,
        LSApplicationCategoryType="public.app-category.graphics-design",
        LSMinimumSystemVersion=MIN_OS,
        NSHighResolutionCapable=True,
        NSLocalNetworkUsageDescription=(
            "Layerwork connects to your phone on the local network when you start a camera session."
        ),
    )


def make_icon(work, icon):
    iconset = work / "Layerwork.iconset"
    iconset.mkdir()
    for size in (16, 32, 128, 256, 512):
        for scale in (1, 2):
            pixels = str(size * scale)
            suffix = "@2x" if scale == 2 else ""
            output = iconset / f"icon_{size}x{size}{suffix}.png"
            run("sips", "-z", pixels, pixels, ROOT / "packaging/macos/layerwork-1024.png", "--out", output)
    run("iconutil", "-c", "icns", "-o", icon, iconset)


def build_step(work, macos, prefix):
    build = work / "step"
    run("cmake", "-S", STEP, "-B", build, "-DCMAKE_BUILD_TYPE=Release",
        "-DCMAKE_OSX_ARCHITECTURES=arm64", f"-DCMAKE_OSX_DEPLOYMENT_TARGET={MIN_OS}",
        f"-DCMAKE_PREFIX_PATH={prefix / 'opt/opencascade'}")
    run("cmake", "--build", build, "--config", "Release", "--parallel")
    run("cmake", "--install", build, "--config", "Release", "--prefix", macos)


def notices(licenses, prefix, manifest):
    # Use the actual linked versions, even when multiple kegs are installed.
    formulas = sorted({Path(*Path(item).parts[:3]) for item in manifest.splitlines()})
    lines = [
        "Layerwork uses Open CASCADE Technology for STEP import.",
        "The STEP helper links to the bundled OCCT libraries under the GNU LGPL 2.1",
        "with the Open CASCADE exception. The libraries are separate replaceable files.",
        "Source and build details are in each formula's Homebrew recipe.",
        "Library load paths and signatures have been adjusted for this app bundle.",
        "",
    ]
    for location in formulas:
        formula = location.parts[1]
        require(formula in NOTICES, f"Add notices for new STEP dependency {formula}")
        source = prefix / location
        folder = licenses / formula
        folder.mkdir()
        for notice in NOTICES[formula]:
            shutil.copyfile(source / notice, folder / Path(notice).name)
        shutil.copyfile(source / ".brew" / f"{formula}.rb", folder / "Homebrew-recipe.rb.txt")
        lines.append(f"{formula} {location.name}")
        if formula == "freetype":
            lines.append("This software is based in part on the work of the FreeType Team.")
            lines.append("https://freetype.org  •  See FreeType-FTL.txt.")
    (licenses / "Third-Party.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
    (licenses / "step-dylibs.txt").write_text(manifest, encoding="utf-8")


def stage(work, binary, helper, prefix, version):
    app = work / "volume/Layerwork.app"
    contents = app / "Contents"
    macos = contents / "MacOS"
    resources = contents / "Resources"
    macos.mkdir(parents=True)
    resources.mkdir()
    (contents / "Info.plist").write_bytes(plistlib.dumps(metadata(version)))
    make_icon(work, resources / "Layerwork.icns")
    shutil.copy(binary, macos / "layerwork")
    if helper:
        shutil.copy(helper, macos / "layerwork-step")
    else:
        build_step(work, macos, prefix)
    licenses = resources / "Licenses"
    shutil.copytree(ROOT / "docs/licenses", licenses)
    for name in ("LICENSE", "NOTICE"):
        shutil.copyfile(ROOT / name, licenses / name)
    shutil.copyfile(ROOT / "docs/dependency-licenses.csv", licenses / "dependency-licenses.csv")
    manifest = work / "manifest"
    with manifest.open("w", encoding="utf-8") as output, redirect_stdout(output):
        bundle_macos.bundle(macos / "layerwork-step", prefix)
    notices(licenses, prefix, manifest.read_text(encoding="utf-8"))
    # The relinker has already signed the helper and its libraries.
    run("codesign", "--force", "--sign", "-", "--timestamp=none", app)
    return app


def archive(app, dest):
    def sanitize(info):
        info.uid = info.gid = 0
        info.uname = info.gname = ""
        require(info.isfile() or info.isdir(), f"Unexpected bundle entry {info.name}")
        return info

    with tarfile.open(dest, "w:gz") as stream:
        stream.add(app, arcname=app.name, filter=sanitize)


def disk_image(app, dest):
    volume = app.parent
    (volume / "Applications").symlink_to("/Applications", target_is_directory=True)
    shutil.copyfile(app / "Contents/Resources/Layerwork.icns", volume / ".VolumeIcon.icns")
    writable = dest.parent / "writable.dmg"
    run("hdiutil", "create", "-quiet", "-volname", "Layerwork", "-srcfolder", volume,
        "-fs", "HFS+", "-format", "UDRW", writable)
    with smoke.mounted(writable, writable=True) as root:
        run("xcrun", "SetFile", "-a", "C", root)
    run("hdiutil", "convert", "-quiet", writable, "-format", "UDZO",
        "-imagekey", "zlib-level=9", "-o", dest)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target"))
    parser.add_argument("--binary", type=Path, default=target / "release/layerwork")
    parser.add_argument("--helper", type=Path, help="Use an existing Homebrew-linked STEP helper")
    parser.add_argument("--output", type=Path, default=ROOT / "dist")
    args = parser.parse_args()
    smoke.native_host()
    prefix = Path(subprocess.check_output(["brew", "--prefix"], text=True).strip()).resolve()
    version = smoke.crate_version()
    basename = f"Layerwork-{version}-macos-arm64"
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output.resolve()) as tmp:
        work = Path(tmp)
        app = stage(work, args.binary, args.helper, prefix, version)
        smoke.check(app, version)
        tarball = work / f"{basename}.tar.gz"
        archive(app, tarball)
        smoke.check(tarball, version)
        dmg = work / f"{basename}.dmg"
        disk_image(app, dmg)
        smoke.check(dmg, version)
        for item in (tarball, dmg):
            print(item.replace(args.output / item.name))
    print("Ad hoc builds for local testing. Developer ID signing and notarization remain pending.")


if __name__ == "__main__":
    main()
