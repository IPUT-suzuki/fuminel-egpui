#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="$PWD/target"
out="$PWD/target/site"
cargo build --locked --profile preview --target wasm32-unknown-unknown
mkdir -p "$out"
wasm-bindgen --target web --no-typescript --out-dir "$out" target/wasm32-unknown-unknown/preview/egpui_web.wasm
cp public/* ../LICENSE* "$out/"
python3 collect.py "$out"
