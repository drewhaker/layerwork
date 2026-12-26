# Secret checks for contributors

Run this once per clone from the repository root. Use Bash on Linux x64 or macOS (Intel or Apple silicon), or Git Bash on Windows x64. Setup needs Git, curl, tar and either `sha256sum` or `shasum`. Windows can use unzip or its built-in tar.

```bash
bash scripts/setup-secrets.sh
bash scripts/check-secrets.sh staged
```

Setup verifies the [Gitleaks 8.30.1 release](https://github.com/gitleaks/gitleaks/releases/tag/v8.30.1) archive and extracted executable against the SHA-256 values in `scripts/pin-secrets.sh`. It stores the scanner in the clone’s shared Git directory and sets the clone’s `core.hooksPath` to `.githooks`. Each worktree needs a branch containing that hook. If you already manage hooks, use `--install-only` and call `bash scripts/check-secrets.sh staged` from your existing pre-commit hook, propagating its exit status.

[Git’s pre-commit hook](https://git-scm.com/docs/githooks#_pre_commit) checks added lines in the actual index, including renamed files. It runs offline and blocks commits if the scanner is missing or changed. Rerun setup to repair it. For offline setup, set `LAYERWORK_GITLEAKS_SOURCE` to the absolute path of the matching release executable. The same hash check applies.

## If a commit is blocked

Debug logs can include messages and replies in plain text. Keep the local `debug-logs/` directory out of Git. For a reproduction, use synthetic messages and screenshots from an isolated profile. [How to test logging](testing.md#check-debug-logging)

Use the reported path, line and rule to find the value locally. Remove it, stage the correction and retry. Never paste credentials into logs or an issue. Revoke or rotate any exposed credential immediately. Protect local configuration and review staged changes yourself. A pattern scanner can miss secrets, and local hooks can be skipped.

## Test or scan history

GitHub Actions runs the history scan on every branch push, on pull requests and on version tags. Pull requests and version tags also exercise the hook in disposable repositories. Use a full checkout in CI with `fetch-depth: 0`. The history check scans all locally available refs and rejects shallow clones.

```bash
bash scripts/setup-secrets.sh --install-only
bash scripts/test-secrets.sh
bash scripts/check-secrets.sh history
```

The tests use synthetic values and temporary repositories. They cover partial staging, renames, redaction, scanner integrity and a finding removed from the latest commit.
