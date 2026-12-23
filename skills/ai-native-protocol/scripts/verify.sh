#!/usr/bin/env bash
set -euo pipefail
cd "${1:-.}"
test -f sdk/tests/sessions.py && grep -qx 'name = "ai-native-protocol"' Cargo.toml || {
  echo 'Pass the path to the AI Native Protocol checkout' >&2
  exit 2
}
for tool in cargo openssl python3; do command -v "$tool" >/dev/null || { echo "Missing $tool" >&2; exit 2; }; done
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"
cargo test --locked
cargo build --locked
if [[ "${ANP_ALL_SDKS:-0}" == 1 ]]; then
  bash tools/sdk-check.sh
else
  PYTHONPATH=sdk/python python3 -B sdk/tests/sessions.py
  PYTHONPATH=sdk/python python3 -B sdk/tests/recovery.py
fi
