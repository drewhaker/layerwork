#!/bin/bash
# Integration test with a new Secret Service. Never inherit the desktop bus.
set -euo pipefail
cd "$(dirname "$0")/.."
binary=$(cargo test --locked -p layerwork-chatgpt --lib --no-run --message-format=json |
    python3 -c 'import json,sys
exe, = [p["executable"] for p in map(json.loads, sys.stdin) if p.get("executable") and p["target"]["name"] == "layerwork_chatgpt"]
print(exe)')
exec ./scripts/with-test-keyring.sh "$binary" --ignored --exact store::tests::isolated_secret_service
