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
PYTHONPATH=sdk/python python3 -B sdk/tests/recovery.py
(cd sdk/go && go build -o "$tmp/sessioncheck" ./cmd/sessioncheck)
(cd sdk/typescript && node_modules/.bin/tsc --strict --module commonjs --target es2022 --types node --outDir "$tmp" session.ts market.ts checkpoints.ts)
mvn -q -f sdk/java/pom.xml org.apache.maven.plugins:maven-dependency-plugin:3.8.1:build-classpath -Dmdep.outputFile="$tmp/classpath"
cp_java=$(cat "$tmp/classpath")
javac --release 17 -cp "$cp_java" -d "$tmp" sdk/java/*.java sdk/tests/SessionCheck.java sdk/tests/MarketCheck.java
PYTHONPATH=sdk/python python3 -B sdk/tests/interop_sessions.py "$tmp" "$cp_java"
(cd sdk/go && go build -o "$tmp/marketcheck" ./cmd/marketcheck)
ANP_MARKET_GO="$tmp/marketcheck" ANP_MARKET_JAVA="$tmp:$cp_java" ANP_MARKET_JS="$tmp/market.js" PYTHONPATH=sdk/python python3 -B sdk/tests/market.py
if [[ -n "${AIDE_LIVE_MODULE:-}" ]]; then
  PYTHONPATH=sdk/python python3 -B sdk/tests/studio.py "$AIDE_LIVE_MODULE"
else
  echo "Studio module test skipped. Set AIDE_LIVE_MODULE to packages/studio/dist/live.js."
fi
