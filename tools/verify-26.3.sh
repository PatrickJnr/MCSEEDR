#!/usr/bin/env bash
set -euo pipefail
if [ -f "$HOME/.cargo/env" ]; then . "$HOME/.cargo/env"; fi
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"
CACHE="${CACHE_DIR:-${MCSEEDR_CACHE_DIR:-/tmp/mcseedr-cache/mcseedr-data}}"
mkdir -p "$CACHE"
cargo build --release -p mcseedr-cli
BIN="$ROOT/target/release/mcseedr"
"$BIN" server-jar --cache-dir "$CACHE" --allow-download
"$BIN" terrain --version 26.3 --seed 20261130 --chunk-x 9 --chunk-z 2 --cache-dir "$CACHE"
"$BIN" terrain --version 26.3 --seed 12345 --dimension nether --chunk-x 0 --chunk-z 0 --cache-dir "$CACHE"
"$BIN" terrain --version 26.3 --seed 12345 --dimension end --chunk-x 0 --chunk-z 0 --cache-dir "$CACHE"
OUT="${OUT_DIR:-$CACHE/render-26.3.png}"
"$BIN" render --version 26.3 --seed 20261130 --chunk-x 9 --chunk-z 2 --chunk-radius 2 --width 960 --height 540 --cache-dir "$CACHE" --out "$OUT"
MCSEEDR_CACHE_DIR="$CACHE" cargo test -p mcseedr-java -- --nocapture
echo "26.3 verification passed. Render: $OUT"
