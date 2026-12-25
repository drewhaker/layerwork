"""Refresh the declared Cargo license inventory of all shipping targets."""

import csv
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
TARGETS = ("x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc", "aarch64-apple-darwin")


def packages(target):
    command = ["cargo", "metadata", "--locked", "--format-version=1", "--filter-platform", target]
    metadata = json.loads(subprocess.check_output(command, cwd=ROOT))
    for package in metadata["packages"]:
        if package["source"]:
            yield (
                package["name"],
                package["version"],
                package["license"] or package.get("license_file") or "See source",
            )


if __name__ == "__main__":
    rows = {row for target in TARGETS for row in packages(target)}
    with (ROOT / "docs/dependency-licenses.csv").open("w", encoding="utf-8", newline="") as stream:
        writer = csv.writer(stream, lineterminator="\n")
        writer.writerow(["crate", "version", "declared license"])
        writer.writerows(sorted(rows))
