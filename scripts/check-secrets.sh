#!/usr/bin/env bash
# Never echo a finding, matching line, Git author, or commit message.
set -euo pipefail
umask 077
cd "$(git rev-parse --show-toplevel)"
source scripts/pin-secrets.sh
require_scanner

case "${1:-staged}" in
    staged)
        # Force renamed paths to produce additions, including an unchanged
        # blob under a new name. Git still honors the calling hook's index.
        # A caller's git -c settings take precedence over environment pairs.
        unset GIT_CONFIG_PARAMETERS
        n=${GIT_CONFIG_COUNT:-0}
        export "GIT_CONFIG_KEY_$n=diff.renames" "GIT_CONFIG_VALUE_$n=false"
        export GIT_CONFIG_COUNT=$((n + 1))
        options=(--pre-commit --staged) ;;
    history)
        if [[ "$(git rev-parse --is-shallow-repository)" != false ]]; then
            echo "Full history is required. Fetch all commits and tags before scanning." >&2
            exit 2
        fi
        options=(--log-opts="--all --full-history -m --no-renames --no-ext-diff --no-textconv") ;;
    *) echo "Usage: bash scripts/check-secrets.sh [staged|history]" >&2; exit 2 ;;
esac

# Use the pinned built-in rules even when the worktree contains uncommitted
# scanner settings. The report deliberately contains only location and rule.
tmp=$(mktemp -d "${TMPDIR:-/tmp}/layerwork-check.XXXXXXXX")
trap 'rm -r -- "$tmp" </dev/null' EXIT
printf '[extend]\nuseDefault = true\n' > "$tmp/rules.toml"
: > "$tmp/.gitleaksignore"
cat > "$tmp/location.tmpl" <<'EOF'
{{range .}}{{printf "%q" .File}}:{{.StartLine}} {{.RuleID}} {{.Commit}}
{{end}}
EOF
status=0
"$scanner" git "${options[@]}" --no-banner --no-color --redact=100 --exit-code=42 \
    --config "$tmp/rules.toml" --gitleaks-ignore-path "$tmp/.gitleaksignore" \
    --ignore-gitleaks-allow --report-format template --report-template "$tmp/location.tmpl" \
    --report-path "$tmp/report" >/dev/null 2>&1 || status=$?
case "$status" in
    0) exit 0 ;;
    42)
        echo "Possible secret detected. Remove it before committing. See docs/secrets.md." >&2
        if [[ -s "$tmp/report" ]]; then cat "$tmp/report" >&2; fi
        exit 1 ;;
    *) echo "Gitleaks could not complete the scan. Run bash scripts/setup-secrets.sh." >&2; exit 2 ;;
esac
