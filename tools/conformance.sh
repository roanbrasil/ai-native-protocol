#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
flags=()
case "$1" in
  core) manifest=Cargo.toml ;;
  evidence) manifest=evidence/Cargo.toml ;;
  p2p) manifest=p2p/Cargo.toml ;;
  combined) manifest=p2p/Cargo.toml; flags+=(--features evidence) ;;
  *) echo 'Expected core, evidence, p2p or combined' >&2; exit 2 ;;
esac
cargo fmt --check --manifest-path "$manifest"
args=(--locked --manifest-path "$manifest" "${flags[@]}")
cargo clippy "${args[@]}" --all-targets -- -D warnings
cargo test "${args[@]}"
if [[ $1 == evidence ]]; then
  block=$(mktemp)
  trap 'rm -f "$block"' EXIT
  cargo run "${args[@]}" --example offline > "$block"
  python3 evidence/examples/check_block.py "$block"
elif [[ $1 == p2p ]]; then
  cargo build "${args[@]}" --example exchange
  python3 p2p/examples/check_exchange.py "${CARGO_TARGET_DIR:-p2p/target}/debug/examples/exchange"
fi
