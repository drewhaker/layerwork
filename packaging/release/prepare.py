"""Stage the six verified packages built by a single release tag workflow.

Usage: python3 packaging/release/prepare.py TAG COMMIT INPUT OUTPUT
The output directory must not exist. The workflow publishes OUTPUT/assets
and uses OUTPUT/notes.md for the private draft.
"""

import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import tomllib

ROOT = Path(__file__).resolve().parents[2]
TAP = "mahaker1219/layerwork/layerwork"
REPO = "https://github.com/mahaker1219/layerwork"
VERSION = r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)"


def require(valid, reason):
    if not valid:
        raise ValueError(reason)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def release_notes(root, version):
    require(re.fullmatch(VERSION, version), "Expected a numeric X.Y.Z release tag")
    manifest = tomllib.loads((root / "crates/app/Cargo.toml").read_text(encoding="utf-8"))
    require(manifest["package"]["version"] == version, "Application and tag versions differ")
    formula = (root / "Formula/layerwork.rb").read_text(encoding="utf-8")
    require(f'url "{REPO}.git", tag: "{version}"' in formula, "Unexpected Homebrew release")
    changelog = (root / "CHANGELOG.md").read_text(encoding="utf-8")
    section = re.split("^## ", changelog, flags=re.MULTILINE)[1]
    heading, _, notes = section.partition("\n")
    require(re.fullmatch(re.escape(version) + r" · \d{4}-\d{2}-\d{2}", heading)
            and notes.strip(), "Add this release at the top of the changelog")
    notes = re.sub(r"\]\((?=docs/|(?:README|installation|quickstart)\.md\b)", f"]({REPO}/blob/{version}/", notes).strip()
    return (
        "**Under construction.** Only Ubuntu 24.04 x64 has been tested on a desktop. "
        "Windows and macOS builds are experimental. The Windows installer is unsigned. "
        "The Mac app is ad hoc signed and has no notarization.\n\n"
        f"{notes}\n\n[Installation]({REPO}/blob/{version}/installation.md) · "
        f"[Quickstart]({REPO}/blob/{version}/quickstart.md) · "
        f"[Testing and limitations]({REPO}/blob/{version}/docs/acceptance.md)\n"
    )


def files(folder, expected):
    require(folder.is_dir() and not folder.is_symlink(), f"Missing directory: {folder.name}")
    paths = sorted(folder.iterdir())
    require({item.name for item in paths} == expected, f"Unexpected contents of {folder.name}")
    for path in paths:
        require(not path.is_symlink() and path.is_file() and path.stat().st_size > 0,
                f"Not a regular nonempty file: {path.name}")
    return paths


def bottle(folder, version, platform, commit):
    stem = f"layerwork--{version}.{platform}.bottle"
    manifest, archive = files(folder, {stem + ".json", stem + ".tar.gz"})
    metadata = json.loads(manifest.read_text(encoding="utf-8"))[TAP]
    formula = metadata["formula"]
    require(formula["name"] == "layerwork" and formula["pkg_version"] == version
            and formula["tap_git_revision"] == commit, "Bottle from a different build")
    details = metadata["bottle"]["tags"][platform]
    name = f"layerwork-{version}.{platform}.bottle.tar.gz"
    require(details["filename"] == name and details["local_filename"] == archive.name
            and details["sha256"] == digest(archive), "Unverified Homebrew bottle")
    # Use the public bottle name. The metadata contains runner-local paths.
    return archive, name


def prepare(root, version, commit, source, destination):
    notes = release_notes(root, version)
    require(re.fullmatch("[0-9a-f]{40}", commit), "Expected a full Git commit SHA")
    native = {
        "ubuntu": {f"layerwork_{version}_amd64.deb"},
        "windows": {f"Layerwork-{version}-windows-x86_64-setup.exe"},
        "macos": {f"Layerwork-{version}-macos-arm64.{ext}" for ext in ("dmg", "tar.gz")},
    }
    items = [(file, file.name) for platform, names in native.items()
             for file in files(source / platform, names)]
    for label, platform in (("linux", "x86_64_linux"), ("macos", "arm64_sequoia")):
        items.append(bottle(source / f"brew-{label}", version, platform, commit))

    destination.mkdir()
    assets = destination / "assets"
    assets.mkdir()
    for file, name in items:
        shutil.copyfile(file, assets / name)
    lines = [f"{digest(file)}  {file.name}\n" for file in sorted(assets.iterdir())]
    (assets / "SHA256SUMS").write_text("".join(lines), encoding="utf-8")
    (destination / "notes.md").write_text(notes, encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tag")
    parser.add_argument("sha")
    parser.add_argument("source", type=Path)
    parser.add_argument("destination", type=Path)
    options = parser.parse_args()
    prepare(ROOT, options.tag, options.sha, options.source, options.destination)
