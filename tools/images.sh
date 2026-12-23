#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
context=$(mktemp -d)
trap 'rm -rf "$context"' EXIT
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld
for arch in amd64 arm64; do
  triple=x86_64-unknown-linux-musl
  if [[ "$arch" = arm64 ]]; then triple=aarch64-unknown-linux-musl; fi
  cargo build --locked --release --target "$triple" -j 4
  cp "${CARGO_TARGET_DIR:-target}/$triple/release/ai-native-protocol" "$context/ai-native-protocol-$arch"
  tag="${ANP_IMAGE:-ai-native-protocol}:0.1.0-$arch"
  docker buildx build --platform "linux/$arch" --network none --load -t "$tag" -f deploy/Dockerfile "$context"
  timeout 180 docker run --rm --read-only --network none --platform "linux/$arch" "$tag" describe > "$context/$arch.json"
  cmp "$context/$arch.json" "$context/amd64.json"
done
