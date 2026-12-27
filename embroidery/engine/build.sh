#!/usr/bin/env bash
# Builds the engine into ../engine-wasm, which the page loads. Run it after changing src/.
# Needs: rustup target add wasm32-unknown-unknown
#        cargo install wasm-bindgen-cli --version <the wasm-bindgen version in Cargo.lock>
set -euo pipefail
cd "$(dirname "$0")"
cargo build --release --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --out-dir ../engine-wasm \
  target/wasm32-unknown-unknown/release/stitch_engine.wasm
