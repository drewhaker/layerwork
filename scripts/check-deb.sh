#!/bin/sh
# Check the staged Ubuntu package without changing the host installation.
set -eu
cd "$(dirname "$0")/.."
version=$(awk -F '"' '/^version = "/ {print $2; exit}' crates/app/Cargo.toml)
debian_version=$(printf '%s' "$version" | sed 's/-rc/~rc/')
pkg=${1:-"dist/layerwork_${version}_amd64.deb"}
[ "$(dpkg-deb -f "$pkg" Package)" = layerwork ]
[ "$(dpkg-deb -f "$pkg" Version)" = "$debian_version" ]
[ "$(dpkg-deb -f "$pkg" Architecture)" = amd64 ]
root=$(mktemp -d)
trap 'rm -rf -- "$root"' EXIT
dpkg-deb --extract "$pkg" "$root"
test "$(stat -c %a "$root")" = 755
[ "$("$root/usr/bin/layerwork" --version)" = "$version" ]
for exe in layerwork layerwork-step; do
    file="$root/usr/bin/$exe"
    test "$(stat -c %a "$file")" = 755
    for dir in "$(pwd -P)" "${CARGO_HOME:-$HOME/.cargo}" "$HOME"; do
        if [ "${#dir}" -gt 1 ] && LC_ALL=C grep -aqF -- "$dir/" "$file"; then
            echo "$exe contains a local build path" >&2
            exit 1
        fi
    done
done
cmp NOTICE "$root/usr/share/doc/layerwork/copyright"
test ! -e "$root/usr/share/doc/layerwork/docs/design"
test ! -e "$root/usr/share/doc/layerwork/Layerwork-design.pdf"
for file in LICENSE NOTICE README.md quickstart.md installation.md CHANGELOG.md CONTRIBUTING.md CODE_OF_CONDUCT.md SECURITY.md docs/*.md docs/licenses/*.md docs/licenses/*.txt docs/dependency-licenses.csv docs/evidence/*.png packaging/layerwork.svg; do
    cmp "$file" "$root/usr/share/doc/layerwork/$file"
done
# Check the installed copy, where repository-only files aren't available.
python3 - "$root/usr/share/doc/layerwork" <<'PY'
from pathlib import Path
import re
import sys
from urllib.parse import unquote, urlsplit

root = Path(sys.argv[1]).resolve()
broken = []
for guide in root.rglob("*.md"):
    for line in guide.read_text().splitlines():
        for match in re.finditer(r'\]\(([^)\s]+)\)|<img [^>]*src="([^"]+)"', line):
            href = match[1] or match[2]
            url = urlsplit(href)
            if url.scheme or url.netloc:
                continue
            target = (guide.parent / unquote(url.path)).resolve() if url.path else guide
            valid = target.is_relative_to(root) and target.is_file()
            if valid and url.fragment and target.suffix == ".md":
                headings = re.findall(r"^#+ (.+)$", target.read_text(), re.M)
                anchors = {re.sub(r"[^\w -]", "", h.lower()).replace(" ", "-") for h in headings}
                valid = unquote(url.fragment) in anchors
            if not valid:
                broken.append(f"{guide.relative_to(root)} → {href}")
if broken:
    sys.exit("Broken installed guide links\n" + "\n".join(broken))
PY
cmp packaging/layerwork.desktop "$root/usr/share/applications/layerwork.desktop"
cmp packaging/layerwork.png "$root/usr/share/icons/hicolor/256x256/apps/layerwork.png"
cmp packaging/layerwork.svg "$root/usr/share/icons/hicolor/scalable/apps/layerwork.svg"
# Validate release-mode mesh generation and replay from the package itself.
./scripts/check-link.sh "$root/usr/bin/layerwork"
./scripts/check-plates.sh "$root/usr/bin/layerwork"
./scripts/check-colors.sh "$root/usr/bin/layerwork"
echo "Verified Layerwork $version, native launchers, guide, icons and local path remapping."
