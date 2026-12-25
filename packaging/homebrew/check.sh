#!/usr/bin/env bash
# Run on disposable GitHub-hosted runners with brew on PATH. Installs a local
# tap, build dependencies and Layerwork. Use --snapshot before a release tag
# exists. No credentials or changes to the checked-out Git repository.
set -euo pipefail

usage() {
    echo "Usage: packaging/homebrew/check.sh [--snapshot] [--bottle OUTPUT_DIRECTORY]"
}

fail() {
    echo "$*" >&2
    exit 1
}

snapshot=false
out=
while (($#)); do
    case "$1" in
        --snapshot) snapshot=true ;;
        --bottle)
            [[ -n "${2:-}" ]] || fail "Specify an output directory for the bottle"
            out=$2
            shift
            ;;
        --help|-h) usage; exit 0 ;;
        *) usage >&2; exit 2 ;;
    esac
    shift
done

export HOMEBREW_NO_AUTO_UPDATE=1 HOMEBREW_NO_ANALYTICS=1 HOMEBREW_NO_INSTALL_CLEANUP=1
export HOMEBREW_DEVELOPER=1 GIT_TERMINAL_PROMPT=0
if [[ "${GITHUB_ACTIONS:-}" != true || "${RUNNER_ENVIRONMENT:-}" != github-hosted ]]; then
    [[ -n "${LAYERWORK_TEST_BREW_PREFIX:-}" && "$LAYERWORK_TEST_BREW_PREFIX" == "$(brew --prefix)" ]] ||
        fail "Use a disposable Homebrew installation and set LAYERWORK_TEST_BREW_PREFIX to its prefix"
fi

root=$(cd "$(dirname "$0")/../.." && pwd -P)
commit=$(git -C "$root" rev-parse HEAD)
version=$(git -C "$root" show HEAD:crates/app/Cargo.toml | sed -n 's/^version = "\([0-9.]*\)"$/\1/p')
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail "Could not read the app version"
url=https://github.com/mahaker1219/layerwork.git
git -C "$root" show HEAD:Formula/layerwork.rb | grep -Fq "url \"$url\", tag: \"$version\"" ||
    fail "The formula must point to the app release tag $version"
if git -C "$root" show-ref --verify --quiet "refs/tags/$version"; then
    [[ "$(git -C "$root" rev-parse "refs/tags/$version^{commit}")" == "$commit" ]] ||
        fail "The release tag $version points to another commit"
elif [[ "$snapshot" != true ]]; then
    fail "Check out tag $version or use --snapshot to test an untagged release candidate"
fi

tap=mahaker1219/layerwork
formula=$tap/layerwork
if brew tap | grep -Fxq "$tap"; then
    fail "Use a clean runner without a pre-existing $tap tap"
fi
work=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/layerwork-brew.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
export XDG_CONFIG_HOME="$work/config"
# Keep the real release URL and tag in the installed formula and bottle.
# Prime Homebrew's Git cache from the same one-commit clone used for the tap.
git init -q -b main "$work/source"
git -C "$work/source" fetch -q --no-tags --depth=1 "$root" HEAD
git -C "$work/source" reset -q --hard FETCH_HEAD
[[ "$(git -C "$work/source" rev-parse HEAD)" == "$commit" ]] || fail "Checkout changed during staging"
git -C "$work/source" -c tag.gpgSign=false tag "$version"
echo "Testing Layerwork $version at $commit"
brew tap "$tap" "file://$work/source"
brew trust --formula "$formula"
cache=$(brew --cache --build-from-source "$formula")
[[ "$cache" == "$(brew --cache)/"* && ! -e "$cache" ]] || fail "Expected a fresh source cache at $cache"
git -c advice.detachedHead=false clone -q --depth=1 --branch "$version" "file://$work/source" "$cache"
[[ "$(git -C "$cache" rev-parse HEAD)" == "$commit" ]] || fail "Unexpected cached release"

if [[ -n "$out" ]]; then
    brew install --build-bottle "$formula"
else
    brew install --build-from-source "$formula"
fi
prefix=$(brew --prefix "$formula")
[[ "$("$prefix/bin/layerwork" --version)" == "$version" ]] || fail "Installed version differs from $version"
brew test "$formula"
if LC_ALL=C grep -aFq "$(brew --cache)/cargo_cache/" "$prefix/bin/layerwork"; then
    fail "The binary contains the build machine's Cargo cache location"
fi
if [[ -n "$out" ]]; then
    mkdir -p "$out"
    (
        cd "$out"
        brew bottle --json --no-rebuild "$formula"
        bottles=(layerwork--*.bottle.tar.gz)
        [[ ${#bottles[@]} == 1 && -s "${bottles[0]}" ]] || fail "Expected a single Layerwork bottle"
        tar -tzf "${bottles[0]}" > "$work/files"
        grep -Eq '/bin/layerwork$' "$work/files"
        grep -Eq '/bin/layerwork-step$' "$work/files"
    )
fi
