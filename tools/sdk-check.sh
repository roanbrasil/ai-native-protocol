#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cargo build --locked -j4
(cd sdk/go && go test ./... && go build -o "$tmp/check" ./cmd/check)
javac --release 17 -d "$tmp" sdk/java/AiNative.java sdk/tests/Check.java
npm ci --prefix sdk/typescript --ignore-scripts --no-audit --no-fund
(cd sdk/typescript && node_modules/.bin/tsc --strict --module commonjs --target es2022 --types node --outDir "$tmp" ai-native.ts)
python3 sdk/tests/check.py "$tmp" "${CARGO_TARGET_DIR:-target}/debug/ai-native-protocol"
PYTHONPATH=sdk/python python3 -B sdk/tests/sessions.py
