#!/usr/bin/env bash
# Verify a separately launched examples/session.py server. Never start a remote process.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ $# != 4 && $# != 5 ]]; then
  echo "usage: $0 host ca.pem client.pem client.key [port]" >&2
  exit 2
fi
cargo build --locked
PYTHONPATH=sdk/python python3 examples/session.py read "$1" "$2" "$3" "$4" --port "${5:-9443}" |
  "${CARGO_TARGET_DIR:-target}/debug/ai-native-protocol" inspect-run
