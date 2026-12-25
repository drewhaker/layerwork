"""Build the native app without embedding the builder's checkout or home in diagnostics."""
import os
from pathlib import Path
import subprocess

root = Path(__file__).resolve().parent.parent
os.chdir(root)
separator = "\x1f"
if "CARGO_ENCODED_RUSTFLAGS" in os.environ:
    flags = [arg for arg in os.environ["CARGO_ENCODED_RUSTFLAGS"].split(separator) if arg]
else:
    flags = os.environ.get("RUSTFLAGS", "").split()

# Rust uses the last matching prefix. Prefer the specific paths below over HOME.
for source, destination in (
    (Path.home(), "/build/home"),
    (Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")), "/build/cargo"),
    (Path(os.environ.get("RUSTUP_HOME", Path.home() / ".rustup")), "/build/rustup"),
    (root, "/build/layerwork"),
):
    for path in dict.fromkeys([source.absolute(), source.resolve()]):
        if path.parent != path:
            flags.append(f"--remap-path-prefix={path}={destination}")

os.environ["CARGO_ENCODED_RUSTFLAGS"] = separator.join(flags)
subprocess.run(["cargo", "build", "--locked", "--release", "-p", "layerwork"], check=True)
