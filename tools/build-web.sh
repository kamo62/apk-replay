#!/bin/sh
set -eu
cd "$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
export CARGO_TARGET_DIR="$PWD/target"
cargo build --locked --lib --release --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/android_runtime_rust.wasm web/runtime.wasm
