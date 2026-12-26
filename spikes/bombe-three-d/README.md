# three-d spike for issue #1176 (throwaway)

A spotlit machine in a dark room, drawn by the `three-d` crate (0.19.0) compiled to WebAssembly.
Standalone: it has its own `[workspace]` and never builds with the app.
The scene matches a three.js reference page (camera, lights, materials, fog and post settings);
see `src/light.rs` for the surface response that makes the metals and the floor match.

Build (release) with `./build.sh` (cargo, wasm-bindgen, wasm-opt when installed), or by hand:

    cargo build --target wasm32-unknown-unknown --release
    wasm-bindgen --target web --out-dir www/pkg target/wasm32-unknown-unknown/release/bombe_three_d.wasm
    wasm-opt -O3 --enable-bulk-memory --enable-sign-ext --enable-mutable-globals \
      --enable-nontrapping-float-to-int --enable-multivalue --enable-reference-types \
      www/pkg/bombe_three_d_bg.wasm -o www/pkg/bombe_three_d_bg.wasm
    python3 -m http.server 8123 --directory www --bind 127.0.0.1
    node drive.mjs 8123 ./measure.mjs

Where things are:

- `src/scene.rs`: room, machine, drums (instanced cylinders), lamps, beam, render pipeline.
- `src/light.rs`: key spotlight with a soft penumbra and a 16-tap rotated shadow filter (custom `Light`).
- `src/post.rs`: bloom and depth of field. three-d has neither, so these are our own passes.
- `src/dial.rs`: the 26-letter dial, drawn per pixel from a 5x7 bitmap table.
- `src/lib.rs`: the loop, the frame budget (default 30 fps cap, effects drop out when the mean frame
  interval over 30 frames exceeds 40 ms) and the counters that prove the idle state.
