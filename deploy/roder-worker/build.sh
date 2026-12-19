#!/bin/sh
set -eu
cd "$(dirname "$0")"
target_dir=$(cargo metadata --no-deps --format-version 1 | node -p 'JSON.parse(require("fs").readFileSync(0)).target_directory')
cargo rustc --locked --release --lib -p roder-durable --target wasm32-unknown-unknown --crate-type cdylib
wasm-bindgen --target web --out-dir wasm "$target_dir/wasm32-unknown-unknown/release/roder_durable.wasm"
