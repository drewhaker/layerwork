#!/usr/bin/env bash
# Test the real hook and pinned scanner exclusively inside disposable clones.
set -euo pipefail
umask 077
root=$(git rev-parse --show-toplevel)
cd "$root"
source scripts/pin-secrets.sh
if [[ -z "${LAYERWORK_GITLEAKS_SOURCE:-}" ]]; then
    require_scanner
    export LAYERWORK_GITLEAKS_SOURCE="$(cd "$tool_dir" && pwd)/$program"
fi
tmp=$(mktemp -d "${TMPDIR:-/tmp}/layerwork-hook-test.XXXXXXXX")
trap 'cd "$root" && rm -r -- "$tmp" </dev/null' EXIT
unset GIT_DIR GIT_COMMON_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY \
    GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_CONFIG_COUNT GIT_CONFIG_PARAMETERS
export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL="$tmp/empty"
: > "$GIT_CONFIG_GLOBAL"

new_repo() {
    git init -q "$tmp/$1"
    cd "$tmp/$1"
    git config --local user.name "Layerwork test"
    git config --local user.email test@example.invalid
    mkdir scripts .githooks
    cp "$root/.githooks/pre-commit" .githooks/
    cp "$root"/scripts/{setup,check,pin}-secrets.sh scripts/
    cp "$root/.gitattributes" .
}

# Build a deterministic noncredential at runtime so the test fixture itself
# never introduces a literal matching token to source or history.
marker="ghp_$(printf 'synthetic Git hook test' | git hash-object --stdin | cut -c1-36)"
expect_block() {
    local expected=$1
    shift
    if "$@" >"$tmp/result" 2>&1; then
        echo "Expected a block for $expected." >&2
        exit 1
    fi
    if grep -Fq -- "$marker" "$tmp/result"; then
        echo "Synthetic value appeared in diagnostics." >&2
        exit 1
    fi
    grep -Fq -- "$expected" "$tmp/result" || { echo "Missing diagnostic for $expected." >&2; exit 1; }
}

new_repo clean
bash scripts/setup-secrets.sh --install-only
if git config --get core.hooksPath >/dev/null; then exit 1; fi
bash scripts/setup-secrets.sh
[[ "$(git config --local --get core.hooksPath)" == .githooks ]]
printf '%s\n' "$marker" > 'spool notes'
git add -A
printf 'clean unstaged version\n' > 'spool notes'
expect_block github-pat git commit -qm 'Staged token hidden by worktree'
grep -Fq 'spool notes' "$tmp/result"
git add 'spool notes'
printf '%s\n' "$marker" > 'spool notes'
git commit -qm 'Clean index with an unstaged test token'
# Explicit paths make Git prepare a temporary index for the hook.
expect_block github-pat git commit -qm 'Git-selected temporary index' -- 'spool notes'
bash scripts/check-secrets.sh history
printf 'clean\n' > 'spool notes'
git add 'spool notes'
source scripts/pin-secrets.sh
mv "$scanner" "$tmp/scanner"
expect_block 'missing or changed' git commit -qm 'No scanner'
printf 'mismatch\n' > "$scanner"
chmod +x "$scanner"
expect_block 'missing or changed' git commit -qm 'Changed scanner'
bash scripts/setup-secrets.sh
git commit -qm 'Repaired scanner'

git clone -q --depth=1 --no-local "$tmp/clean" "$tmp/shallow"
cd "$tmp/shallow"
bash scripts/setup-secrets.sh --install-only
expect_block 'Full history is required' bash scripts/check-secrets.sh history

# A previously committed finding can disappear from HEAD or move unchanged.
new_repo legacy
printf '%s\n' "$marker" > previous
git add previous
git commit -qm 'Synthetic prior history'
prior=$(git rev-parse HEAD)
git config --local diff.renames true
bash scripts/setup-secrets.sh
git mv previous 'renamed file'
expect_block 'renamed file' git commit -qm 'Same blob under a new name'
expect_block 'renamed file' git -c diff.renames=true commit -qm 'Caller enables renames'
printf 'clean replacement\n' > 'renamed file'
git add 'renamed file'
git commit -qm 'Clean tip'
expect_block "$prior" bash scripts/check-secrets.sh history
echo "Passed staged, redaction, rename, scanner integrity and full history checks."
