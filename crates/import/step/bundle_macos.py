"""Bundle Homebrew's arm64 OCCT closure before signing the containing app.

    python3 bundle_macos.py "$APP/Contents/MacOS/layerwork-step" --brew-prefix "$(brew --prefix)"

Run on a fresh staging directory. Prints the source formula, version and
filename of each bundled library for inclusion in the distribution notices.
"""

import argparse
import re
import shutil
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import NamedTuple, Optional


class Commands(NamedTuple):
    loads: list[str]
    rpaths: list[str]
    identity: Optional[str]


def inspect(path: Path) -> Commands:
    data = subprocess.check_output(["otool", "-arch", "arm64", "-l", path], text=True)
    loads, rpaths, identity = [], [], None
    for block in re.split(r"^Load command \d+\s*$", data, flags=re.M)[1:]:
        command = re.search(r"^\s*cmd\s+(\w+)", block, re.M)
        if not command:
            raise ValueError(f"Malformed Mach-O command in {path}")
        kind = command[1]
        if kind != "LC_RPATH" and not kind.endswith("_DYLIB"):
            continue
        field = re.search(r"^\s*(?:name|path) (.+) \(offset \d+\)$", block, re.M)
        if not field:
            raise ValueError(f"Missing {kind} path in {path}")
        if kind == "LC_ID_DYLIB":
            identity = field[1]
        elif kind == "LC_RPATH":
            rpaths.append(field[1])
        else:
            loads.append(field[1])
    if not loads:
        raise ValueError(f"No arm64 dynamic dependencies found in {path}")
    return Commands(loads, rpaths, identity)


def expand(name: str, source: Path, helper: Path) -> Path:
    path = Path(name)
    if path.is_absolute():
        return path
    roots = {"@loader_path": source.parent, "@executable_path": helper.parent}
    if path.parts and path.parts[0] in roots:
        return roots[path.parts[0]].joinpath(*path.parts[1:])
    raise ValueError(f"Unsupported load path {name} in {source}")


def closure(helper: Path, prefix: Path) -> dict:
    """Follow dyld run paths using the original locations before copying."""
    plan, names = {}, {}
    pending = [(helper, [])]
    while pending:
        source, inherited = pending.pop()
        if source in plan:
            continue
        commands = inspect(source)
        # oneTBB includes the ELF-only $ORIGIN. Strip it alongside valid
        # run paths, but never use the build process's current directory.
        runpaths = [
            expand(name, source, helper) for name in commands.rpaths if name != "$ORIGIN"
        ] + inherited
        changes = {}
        for name in commands.loads:
            if name.startswith(("/usr/lib/", "/System/Library/")) and ".." not in Path(name).parts:
                continue
            if name.startswith("@rpath/"):
                candidates = [root / name[len("@rpath/"):] for root in runpaths]
            else:
                candidates = [expand(name, source, helper)]
            library = next((p.resolve(strict=True) for p in candidates if p.is_file()), None)
            if (library is None or library.suffix != ".dylib"
                    or not library.is_relative_to(prefix / "Cellar")):
                raise ValueError(f"Missing or non-Homebrew library {name} in {source}")
            if names.setdefault(library.name.casefold(), library) != library:
                raise ValueError(f"Conflicting library names for {library}")
            pending.append((library, runpaths))
            base = "@loader_path/../Frameworks" if source == helper else "@loader_path"
            changes[name] = f"{base}/{library.name}"
        plan[source] = (commands, changes)
    if not any(p.name.startswith(("libTKDESTEP.", "libTKSTEP.")) for p in plan):
        raise ValueError(f"No OCCT STEP toolkit linked from {helper}")
    return plan


def sign(path: Path) -> None:
    # arm64 binaries need a valid signature after editing load commands.
    subprocess.run(["codesign", "--force", "--sign", "-", "--timestamp=none", path], check=True)
    subprocess.run(["codesign", "--verify", "--strict", path], check=True)


def relocate(source: Path, dest: Path, commands: Commands, changes: dict) -> None:
    shutil.copyfile(source, dest)
    dest.chmod(0o755)
    flags = []
    identity = None
    if source.suffix == ".dylib":
        identity = f"@rpath/{dest.name}"
        flags += ["-id", identity]
    for name, target in changes.items():
        flags += ["-change", name, target]
    for name in dict.fromkeys(commands.rpaths):
        flags += ["-delete_rpath", name]
    subprocess.run(["install_name_tool", *flags, dest], check=True)
    expected = [changes.get(name, name) for name in commands.loads]
    if inspect(dest) != Commands(expected, [], identity):
        raise ValueError(f"Failed to relocate all load paths for {source}")
    sign(dest)


def bundle(helper: Path, prefix: Path) -> None:
    if helper.is_symlink() or not helper.is_file():
        raise ValueError(f"Expected a regular executable at {helper}")
    helper, prefix = helper.resolve(), prefix.resolve(strict=True)
    contents = helper.parent.parent
    if (helper.parts[-3:] != ("Contents", "MacOS", "layerwork-step")
            or contents.parent.suffix != ".app"):
        raise ValueError("Stage the STEP helper inside the app's Contents/MacOS directory")
    frameworks = contents / "Frameworks"
    if frameworks.is_symlink() or not (prefix / "Cellar").is_dir():
        raise ValueError("Check the staging directory and Homebrew prefix")
    plan = closure(helper, prefix)
    main = plan.pop(helper)
    for source in plan:
        dest = frameworks / source.name
        if dest.exists() or dest.is_symlink():
            raise FileExistsError(f"Refusing to replace {dest}")
    with TemporaryDirectory(dir=contents) as temporary:
        stage = Path(temporary)
        for source, details in plan.items():
            relocate(source, stage / source.name, *details)
        relocate(helper, stage / helper.name, *main)
        frameworks.mkdir(exist_ok=True)
        for source in sorted(plan):
            (stage / source.name).replace(frameworks / source.name)
            print(source.relative_to(prefix))
        (stage / helper.name).replace(helper)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("helper", type=Path)
    parser.add_argument("--brew-prefix", type=Path, required=True)
    args = parser.parse_args()
    bundle(args.helper, args.brew_prefix)
