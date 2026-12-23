#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
(cd interop/go && go mod verify && go vet ./... && go test -mod=readonly ./... && go build -mod=readonly -o "$tmp/peer" .)
cargo build --locked --manifest-path p2p/Cargo.toml --example interop
timeout 300 python3 interop/check.py "$tmp/peer" "${CARGO_TARGET_DIR:-p2p/target}/debug/examples/interop"
