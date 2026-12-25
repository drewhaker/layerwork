"""Build an unsigned, per-user Windows x64 installer with Python 3.10+ and NSIS 3.

Point --input at a dedicated release directory containing layerwork.exe, optional
layerwork-step.exe and its runtime DLLs, and licenses/ with third-party notices.
The same command works on Linux. It never runs the supplied application.
"""

import argparse
import os
from pathlib import Path, PureWindowsPath
import re
import shutil
import struct
import subprocess
import tempfile


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]


def nsis_compiler() -> str:
    found = shutil.which("makensis")
    if found:
        return found
    for var in ("ProgramFiles(x86)", "ProgramFiles"):
        if os.environ.get(var):
            candidate = Path(os.environ[var]) / "NSIS" / "makensis.exe"
            if candidate.is_file():
                return str(candidate)
    raise SystemExit("Install NSIS 3 and make makensis available on PATH.")


def check_binary(source: Path) -> None:
    """A PE32+ AMD64 executable or DLL. The NSIS bootstrapper itself is x86."""
    with source.open("rb") as stream:
        dos = stream.read(64)
        if len(dos) != 64 or dos[:2] != b"MZ":
            raise ValueError(f"Expected a Windows executable at {source}")
        stream.seek(struct.unpack_from("<I", dos, 60)[0])
        pe = stream.read(26)
    if (
        len(pe) != 26
        or pe[:6] != b"PE\x00\x00\x64\x86"
        or pe[24:26] != b"\x0b\x02"
        or bool(pe[23] & 0x20) != (source.suffix.lower() == ".dll")
    ):
        raise ValueError(f"Expected an x86-64 Windows {source.suffix} at {source}")


def payload(input_dir: Path) -> dict[str, Path]:
    """Generate one explicit list for install and uninstall. Exclude build debris."""
    files = {}
    names = set()

    def add(source: Path, name: str) -> None:
        if not source.is_file() or source.is_symlink():
            raise ValueError(f"Expected a regular release file at {source}")
        # Paths are emitted as NSIS source. Admit only simple, literal names.
        dest = PureWindowsPath(name)
        for part in dest.parts:
            if (
                not re.fullmatch(r"[A-Za-z0-9_][A-Za-z0-9_ +.@()-]*", part)
                or part.endswith((" ", "."))
                or re.fullmatch(r"CON|PRN|AUX|NUL|(?:COM|LPT)[0-9]", part.split(".")[0], re.I)
            ):
                raise ValueError(f"Unsupported Windows payload name: {name}")
        if str(dest).casefold() in names:
            raise ValueError(f"Duplicate Windows payload name: {name}")
        names.add(str(dest).casefold())
        files[str(dest)] = source

    def notices(source_dir: Path, destination: str) -> None:
        if not source_dir.is_dir() or source_dir.is_symlink():
            raise ValueError(f"Expected a license directory at {source_dir}")
        for source in sorted(source_dir.rglob("*")):
            if source.is_symlink():
                raise ValueError(f"Unexpected link in third-party notices: {source}")
            if source.is_file():
                add(source, destination + "/" + source.relative_to(source_dir).as_posix())

    add(input_dir / "layerwork.exe", "layerwork.exe")
    helper = input_dir / "layerwork-step.exe"
    if helper.exists():
        add(helper, helper.name)
    for source in sorted(input_dir.iterdir()):
        if source.suffix.lower() == ".dll":
            add(source, source.name)
    for binary in files.values():
        check_binary(binary)
    add(HERE / "layerwork.ico", "layerwork.ico")
    add(ROOT / "LICENSE", "LICENSE.txt")
    if (ROOT / "NOTICE").is_file():
        add(ROOT / "NOTICE", "NOTICE.txt")
    add(ROOT / "docs/dependency-licenses.csv", "docs/dependency-licenses.csv")
    notices(ROOT / "docs/licenses", "docs/licenses")
    if (input_dir / "licenses").exists():
        notices(input_dir / "licenses", "licenses")
    return files


def stage_files(stage: Path, files: dict[str, Path], version: str, setup: str) -> None:
    checks, install, remove = [], [], []
    directories = set()
    size = 0
    for name, source in files.items():
        dest = PureWindowsPath(name)
        local = stage.joinpath("payload", *dest.parts)
        local.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, local)
        size += local.stat().st_size
        path = f"$INSTDIR\\{name}"
        folder = "$INSTDIR"
        if len(dest.parts) > 1:
            folder += "\\" + str(dest.parent)
            directories.update(p for p in dest.parents if p.parts)
        checks.append(f'IfFileExists "{path}" occupied 0')
        install.extend([f'SetOutPath "{folder}"', f'File "payload\\{name}"'])
        remove.extend([f'Delete "{path}"', f'IfFileExists "{path}" locked 0'])
    # Reject a redirected destination before writing or removing any files.
    guards = ['!insertmacro PlainFolder "$LOCALAPPDATA\\Programs"', '!insertmacro PlainFolder "$INSTDIR"']
    for directory in sorted(directories, key=lambda path: (len(path.parts), str(path))):
        guards.append(f'!insertmacro PlainFolder "$INSTDIR\\{directory}"')
    for directory in sorted(directories, key=lambda path: (-len(path.parts), str(path))):
        remove.append(f'RMDir "$INSTDIR\\{directory}"')

    with (stage / "payload.nsh").open("w", encoding="ascii", newline="\n") as header:
        header.write(f'!define VERSION "{version}"\n!define SETUP "{setup}"\n')
        header.write(f"!define INSTALLED_KIB {(size + 1023) // 1024}\n")
        for macro, lines in (
            ("CheckFolders", guards),
            ("RequireFree", checks),
            ("InstallFiles", install),
            ("RemoveFiles", remove),
        ):
            header.write(f"!macro {macro}\n" + "\n".join(lines) + "\n!macroend\n")


def build(input_dir: Path, version: str, output_dir: Path) -> Path:
    if not re.fullmatch(r"(?:0|[1-9][0-9]{0,4})(?:\.(?:0|[1-9][0-9]{0,4})){2}", version) or any(
        int(x) > 65535 for x in version.split(".")
    ):
        raise ValueError("Use a three-part release version, such as 0.9.0")
    files = payload(input_dir.resolve(strict=True))
    setup = f"Layerwork-{version}-windows-x86_64-setup.exe"
    output_dir.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="layerwork-nsis-", dir=output_dir) as work:
        stage = Path(work)
        shutil.copyfile(HERE / "layerwork.nsi", stage / "layerwork.nsi")
        stage_files(stage, files, version, setup)
        switch = "/" if os.name == "nt" else "-"
        flags = [switch + flag for flag in ("NOCONFIG", "WX", "V2")]
        subprocess.run([nsis_compiler(), *flags, "layerwork.nsi"], cwd=stage, check=True)
        os.replace(stage / setup, output_dir / setup)
    return output_dir / setup


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", type=Path, required=True, help="Staged application directory")
    parser.add_argument("--version", required=True, help="Release version, e.g. 0.9.0")
    parser.add_argument("--output-dir", type=Path, default=ROOT / "dist")
    args = parser.parse_args()
    try:
        print(build(args.input, args.version, args.output_dir))
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.error(str(error))
