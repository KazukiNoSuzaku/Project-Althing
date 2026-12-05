#!/usr/bin/env bash
# Compiles the althing-wasm crate to WebAssembly and generates its JS/TS
# bindings into web/src/wasm/pkg (imported lazily by the frontend).
#
# Requires: rustup target add wasm32-unknown-unknown
#           cargo install wasm-bindgen-cli --version <version in Cargo.lock>
set -euo pipefail
cd "$(dirname "$0")/.."

cargo build -p althing-wasm --target wasm32-unknown-unknown --release
wasm-bindgen target/wasm32-unknown-unknown/release/althing_wasm.wasm \
  --target web \
  --out-dir web/src/wasm/pkg \
  --typescript
