# Sourced from the root of a Layerwork checkout. Never run a binary from PATH.
# https://github.com/gitleaks/gitleaks/releases/tag/v8.30.1
# The first SHA-256 per platform is from gitleaks_8.30.1_checksums.txt.
# The second is the executable extracted from that verified archive.
version=8.30.1
program=gitleaks
case "$(uname -s):$(uname -m)" in
    Linux:x86_64)
        platform=linux_x64
        archive_hash=551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb
        binary_hash=88f91962aa2f93ac6ab281d553b9e125f5197bbbce38f9f2437f7299c32e5509 ;;
    Darwin:x86_64)
        platform=darwin_x64
        archive_hash=dfe101a4db2255fc85120ac7f3d25e4342c3c20cf749f2c20a18081af1952709
        binary_hash=cee01fea7173f1b779dff188e1c26ecbcb4027d394acc573b23aaf0be260e291 ;;
    Darwin:arm64)
        platform=darwin_arm64
        archive_hash=b40ab0ae55c505963e365f271a8d3846efbc170aa17f2607f13df610a9aeb6a5
        binary_hash=ba52fb1bfabbcde42f032afad3d6e0b19dff8ed105229a16e7caa338bbc0e84f ;;
    MINGW*:x86_64|MSYS*:x86_64)
        platform=windows_x64
        program=gitleaks.exe
        archive_hash=d29144deff3a68aa93ced33dddf84b7fdc26070add4aa0f4513094c8332afc4e
        binary_hash=17157e2ee8b76fc8b1d8bee607a250e34b8a8023c8bc81822d4b5ee4d78fcb7c ;;
    *) echo "Use Linux x64, macOS Intel or ARM, or Git Bash on Windows x64." >&2; exit 2 ;;
esac

common=$(git rev-parse --git-common-dir)
tool_dir="$common/layerwork/gitleaks/$version/$platform"
scanner="$tool_dir/$program"

matches_sha256() {
    local actual
    [[ -f "$1" ]] || return 1
    if command -v sha256sum >/dev/null; then
        actual=$(sha256sum < "$1") || return 1
    else
        actual=$(shasum -a 256 < "$1") || return 1
    fi
    [[ "${actual%% *}" == "$2" ]]
}

require_scanner() {
    if [[ ! -x "$scanner" ]] || ! matches_sha256 "$scanner" "$binary_hash"; then
        echo "Gitleaks $version is missing or changed. Run bash scripts/setup-secrets.sh." >&2
        exit 2
    fi
}
