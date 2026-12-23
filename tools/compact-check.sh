#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo clippy --locked --features compact --all-targets -- -D warnings
cargo test --locked --features compact
cargo build --locked --features compact
bin=${CARGO_TARGET_DIR:-target}/debug/ai-native-protocol
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
for fixture in decision:split live:live offer:offer; do
  profile=${fixture%:*}
  input=examples/${fixture#*:}.json
  for mode in json2 packed auto; do
    "$bin" binary hello "$profile" "$mode" > "$dir/peer"
    "$bin" binary pack "$profile" auto "$dir/peer" 42 < "$input" > "$dir/frame"
    "$bin" binary unpack "$profile" "$mode" "$dir/peer" 42 < "$dir/frame" > "$dir/out"
    python3 - "$input" "$dir/out" <<'PY'
import json
import sys
from pathlib import Path
expected, actual = [json.loads(Path(p).read_bytes()) for p in sys.argv[1:]]
if expected != actual:
    raise SystemExit("changed profile data")
PY
  done
done
