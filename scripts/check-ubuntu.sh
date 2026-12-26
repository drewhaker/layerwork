#!/bin/bash
# Test one install or a previous → current upgrade. Supply trusted local debs.
# Requires a local amd64 Docker engine, ubuntu:24.04, and Ubuntu mirror access.
set -euo pipefail

if (( $# < 1 || $# > 2 )); then
    echo "Usage: $0 [PREVIOUS.deb] CANDIDATE.deb" >&2
    exit 2
fi
mounts=()
index=0
for deb in "$@"; do
    source_path=$(realpath -e -- "$deb")
    [[ -f "$source_path" && "$source_path" == *.deb && "$source_path" != *[,\"]* ]] || {
        echo 'Choose a regular .deb file with no comma or double quote in its path.' >&2
        exit 2
    }
    (( ++index ))
    mounts+=(--mount "type=bind,source=$source_path,target=/packages/$index.deb,readonly")
done

# Keep user-specific Docker proxy credentials out of the test machine.
guest_env=()
for name in HTTP_PROXY HTTPS_PROXY FTP_PROXY ALL_PROXY NO_PROXY; do
    guest_env+=(--env "$name=" --env "${name,,}=")
done
guest=$(docker run -d --pull never --network bridge "${mounts[@]}" "${guest_env[@]}" \
    --env DEBIAN_FRONTEND=noninteractive ubuntu:24.04 sleep infinity)
trap 'docker rm -f "$guest" >/dev/null' EXIT
trap 'exit 130' INT TERM

docker exec -i "$guest" bash -euo pipefail <<'PREFETCH'
source /etc/os-release
echo "Testing $PRETTY_NAME on $(dpkg --print-architecture)"
[[ $VERSION_ID == 24.04 && $(dpkg --print-architecture) == amd64 ]]
previous=
for file in /packages/*.deb; do
    [[ $(dpkg-deb -f "$file" Package) == layerwork ]]
    [[ $(dpkg-deb -f "$file" Architecture) == amd64 ]]
    version=$(dpkg-deb -f "$file" Version)
    if [[ -n "$previous" ]] && ! dpkg --compare-versions "$previous" lt "$version"; then
        echo "Supply the older release first." >&2
        exit 2
    fi
    previous=$version
    # Simulate a download inside a private home folder and the temporary copy in installation.md.
    install -o ubuntu -g ubuntu -m 0600 "$file" /home/ubuntu/download.deb
    staged=$(runuser -u ubuntu -- bash -eu -c '
        file=$(mktemp /tmp/layerwork.XXXXXXXXXX.deb)
        cp /home/ubuntu/download.deb "$file"
        chmod 0644 "$file"
        echo "$file"
    ')
    runuser -u _apt -- test -r "$staged"
    echo "$staged" >> /tmp/install-order
    echo "Staged Layerwork $version for _apt"
done

# Retain downloaded packages across apt invocations inside this disposable guest.
rm -f /etc/apt/apt.conf.d/docker-clean
apt-get -qq -o APT::Update::Error-Mode=any -o Acquire::Retries=3 update
echo "Downloading signed Ubuntu dependencies and desktop test utilities"
while read -r file; do
    apt-get -qq -y -o Acquire::Retries=3 --no-install-recommends --download-only install \
        "$file" desktop-file-utils libgtk-3-bin dbus-x11 xvfb xauth x11-utils \
        fonts-dejavu-core sqlite3
done < /tmp/install-order
PREFETCH

docker network disconnect bridge "$guest"
docker exec -i "$guest" bash -euo pipefail <<'OFFLINE'
[[ $(ls /sys/class/net) == lo ]]
echo 'Only loopback is available during installation and application tests'
mapfile -t packages < /tmp/install-order
install_deb() {
    local file=$1 version
    version=$(dpkg-deb -f "$file" Version)
    echo "Installing Layerwork $version"
    if ! apt-get -qy --no-install-recommends -o Acquire::Retries=0 install "$file" \
        desktop-file-utils libgtk-3-bin dbus-x11 xvfb xauth x11-utils fonts-dejavu-core sqlite3 \
        >/tmp/install.log 2>&1 || grep -Fiq unsandboxed /tmp/install.log; then
        cat /tmp/install.log >&2
        return 1
    fi
    [[ $(dpkg-query -W -f='${Status} ${Version}' layerwork) == "install ok installed $version" ]]
    [[ $(runuser -u ubuntu -- layerwork --version) == "$version" ]]
    rm -f "$file"
}
maker() {
    runuser -u ubuntu -- env HOME=/home/ubuntu XDG_DATA_HOME='/home/ubuntu/Private library' \
        XDG_CONFIG_HOME='/home/ubuntu/Personal settings' \
        LIBGL_ALWAYS_SOFTWARE=1 bash -euo pipefail
}

install_deb "${packages[0]}"
maker <<'CREATE'
cd "$HOME"
[[ $(id -u) != 0 ]]
config="$XDG_CONFIG_HOME/layerwork"
mkdir -p "$config"
printf '%s\n' '{"directory":"~/Print projects","printer":"A1Mini","profiles":true}' > "$config/settings.json"
printf '%s' "$HOME/Apps/Bambu Studio.AppImage" > "$config/studio-path"
sha256sum "$config/settings.json" "$config/studio-path" > original.preferences
if layerwork test --help >/dev/null 2>&1; then
    layerwork test demo 'Spice rack'
    layerwork test five-pins 'Spice rack'
else
    layerwork demo 'Spice rack'
    layerwork five-pins 'Spice rack'
fi
git -C 'Spice rack' rev-parse HEAD main v2-baseline > original.refs
result=$(layerwork export 'Spice rack' HEAD 'My exports')
echo "${result%% *}" > export.id
layerwork backup 'Spice rack' 'Portable backup'
sqlite3 "$XDG_DATA_HOME/layerwork/library.sqlite3" 'pragma user_version' > original.schema
CREATE

if (( ${#packages[@]} == 2 )); then
    install_deb "${packages[1]}"
fi

maker <<'VERIFY'
cd "$HOME"
sha256sum --check original.preferences
layerwork inspect 'Spice rack'
git -C 'Spice rack' rev-parse HEAD main v2-baseline | cmp - original.refs
db="$XDG_DATA_HOME/layerwork/library.sqlite3"
old=$(cat original.schema)
new=$(sqlite3 "$db" 'pragma user_version')
(( new >= old && old > 0 ))
[[ $(sqlite3 "$db" 'pragma quick_check') == ok ]]
if (( new > old )); then
    snapshot=("$XDG_DATA_HOME"/layerwork/library-v"$old"-*.sqlite3.bak)
    [[ ${#snapshot[@]} == 1 && -s "${snapshot[0]}" ]]
    [[ $(sqlite3 -readonly "${snapshot[0]}" 'pragma user_version') == "$old" ]]
    [[ $(sqlite3 -readonly "${snapshot[0]}" 'pragma quick_check') == ok ]]
fi
echo "Checked library schema $old → $new"
layerwork restore 'Portable backup' Restored
git -C Restored/project rev-parse HEAD main v2-baseline | cmp - original.refs
layerwork reproduce 'Spice rack' "$(cat export.id)" Replay
XDG_DATA_HOME="$HOME/Restored/data-home" layerwork reproduce Restored/project "$(cat export.id)" 'Restored replay'
for dir in Replay 'Restored replay'; do
    cmp "$(find 'My exports' -name '*.3mf')" "$(find "$dir" -name '*.3mf')"
done
echo 'Checked both original and restored checkpoints and identical 3MF exports'

desktop=/usr/share/applications/layerwork.desktop
desktop-file-validate "$desktop"
grep -qx 'Icon=layerwork' "$desktop"
grep -qx 'StartupWMClass=layerwork' "$desktop"
test -s /usr/share/icons/hicolor/scalable/apps/layerwork.svg
test -s /usr/share/icons/hicolor/256x256/apps/layerwork.png
XDG_RUNTIME_DIR=$(mktemp -d)
export XDG_RUNTIME_DIR
timeout 45s xvfb-run -a -s '-noreset -screen 0 1280x800x24' dbus-run-session -- bash -euo pipefail <<'MENU'
xwininfo -root >/dev/null
NO_AT_BRIDGE=1 gtk-launch layerwork
for attempt in {1..100}; do
    window=$(xwininfo -root -tree | awk '/"Layerwork"/ && !found {print $1; found=1}')
    if [[ -n "$window" ]] && xwininfo -id "$window" | grep 'Map State: IsViewable'; then
        xprop -id "$window" WM_CLASS | grep '"layerwork"'
        # Stop the verified process before xvfb-run tears down its display.
        for app in /proc/[0-9]*/exe; do
            if [[ $(readlink "$app") == /usr/bin/layerwork ]]; then
                pid=${app%/exe}
                kill -TERM "${pid##*/}"
                exit 0
            fi
        done
    fi
    sleep 0.2
done
echo 'The installed desktop entry did not open a Layerwork window.' >&2
exit 1
MENU
sha256sum --check original.preferences
VERIFY

apt-get -qq -y -o Acquire::Retries=0 remove layerwork >/dev/null
for path in /usr/bin/layerwork /usr/bin/layerwork-step /usr/share/applications/layerwork.desktop \
    /usr/share/icons/hicolor/{scalable/apps/layerwork.svg,256x256/apps/layerwork.png}; do
    [[ ! -e "$path" ]]
done
maker <<'PRESERVE'
cd "$HOME"
sha256sum --check original.preferences
git -C 'Spice rack' rev-parse HEAD main v2-baseline | cmp - original.refs
test -s 'Portable backup/backup.json'
test -s "$XDG_DATA_HOME/layerwork/library.sqlite3"
PRESERVE
echo 'PASS. Verified offline installation, project recovery, menu launch and retention of preferences and project data after removal.'
OFFLINE
