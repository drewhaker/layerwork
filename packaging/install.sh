#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
python3 packaging/build-release.py
bin="$HOME/.local/bin"
data="${XDG_DATA_HOME:-$HOME/.local/share}"
install -Dm755 "${CARGO_TARGET_DIR:-target}/release/layerwork" "$bin/layerwork"
./crates/import/step/build.sh "$bin"
for file in LICENSE NOTICE docs/dependency-licenses.csv docs/licenses/*; do
    install -Dm644 "$file" "$data/doc/layerwork/$file"
done
install -Dm644 packaging/layerwork.svg "$data/icons/hicolor/scalable/apps/layerwork.svg"
mkdir -p "$data/applications"
# Desktop launchers need an absolute executable path if the session PATH omits ~/.local/bin.
python3 - "$bin/layerwork" "$data/applications/layerwork.desktop" <<'PY'
import sys
from pathlib import Path
exe = sys.argv[1].replace('\\', '\\\\\\\\').replace('"', '\\\\"').replace('%', '%%').replace('$', '\\\\$').replace('`','\\\\`')
Path(sys.argv[2]).write_text(Path('packaging/layerwork.desktop').read_text().replace('Exec=layerwork', 'Exec="' + exe + '"'))
PY
printf 'Installed %s\n' "$bin/layerwork"
