#!/bin/sh
# Release build, bindgen glue and wasm-opt (if the local copy is installed).
set -e
cd "$(dirname "$0")"
cargo build --target wasm32-unknown-unknown --release
wasm-bindgen --target web --out-dir www/pkg target/wasm32-unknown-unknown/release/bombe_three_d.wasm
OPT=../../.tools/bin/wasm-opt
if [ -x "$OPT" ]; then
  "$OPT" -O3 --enable-bulk-memory --enable-sign-ext --enable-mutable-globals \
    --enable-nontrapping-float-to-int --enable-multivalue --enable-reference-types \
    www/pkg/bombe_three_d_bg.wasm -o www/pkg/bombe_three_d_bg.wasm
fi
ls -l www/pkg/bombe_three_d_bg.wasm
