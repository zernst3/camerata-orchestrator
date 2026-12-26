#!/usr/bin/env bash
# Rebuild the Bombe background's 3D scene (#1176): crates/ui/bombe-scene (Rust) into the files the
# app embeds, crates/ui/assets/bombe/scene.wasm, scene.js and built.txt.
#
#   scripts/build-bombe-scene.sh           # rebuild the files in place
#   scripts/build-bombe-scene.sh --check   # rebuild elsewhere and compare; changes nothing
#   scripts/build-bombe-scene.sh digest    # print the digest of the sources and stop
#
# Only someone who changes the scene runs this. Building the app and running its tests needs
# neither this script nor the tools below: the built files are checked in, and the test
# `the_built_scene_matches_its_source` (crates/ui/src/bombe_bg/scene_file/tests.rs) fails when the
# sources changed and this was not run.
#
# Tools: the wasm32-unknown-unknown target of the pinned toolchain (added with rustup), and
# wasm-bindgen and wasm-opt at the versions below, installed once from crates.io into
# target/bombe-tools (BOMBE_TOOLS_DIR names another folder). The first run needs the network.
#
# The digest covers every source file, the lock file and this script. It is compiled into
# scene.wasm and named in built.txt beside the digests of the two built files, so neither a changed
# source nor a hand-edited output goes unseen. No path of the building machine ends up in the file:
# they are remapped, and the script checks it.
#
# Kept to bash 3.2, the bash macOS ships.
set -euo pipefail

WASM_BINDGEN=0.2.122 # the version pinned in crates/ui/bombe-scene/Cargo.toml
WASM_OPT=0.133.0

root="$(cd "$(dirname "$0")/.." && pwd -P)"
scene="crates/ui/bombe-scene"
assets="${root}/crates/ui/assets/bombe"
tools="${BOMBE_TOOLS_DIR:-${root}/target/bombe-tools}"
export LC_ALL=C

sha() {
  if command -v sha256sum > /dev/null 2>&1; then sha256sum "$@"; else shasum -a 256 "$@"; fi
}

# The digest of "<digest>  <path>" lines, one for each source, sorted by path.
source_digest() {
  (
    cd "$root"
    sha scripts/build-bombe-scene.sh "$scene/Cargo.toml" "$scene/Cargo.lock" "$scene"/src/*.rs \
      | sort -k 2 | sha | cut -d' ' -f1
  )
}

case "${1:-}" in
  '' | --check) ;;
  digest) source_digest; exit 0 ;;
  *) echo "usage: $0 [--check | digest]" >&2; exit 2 ;;
esac

install_tool() { # crate version binary, and what the binary says its version is
  if ! "$tools/bin/$3" --version 2> /dev/null | grep -q -w -F "$4"; then
    echo "build-bombe-scene: installing $1 $2 into $tools"
    (cd "$root" && cargo install "$1" --version "$2" --locked --force --root "$tools")
  fi
}
(cd "$root" && rustup target add wasm32-unknown-unknown)
install_tool wasm-bindgen-cli "$WASM_BINDGEN" wasm-bindgen "$WASM_BINDGEN"
minor="${WASM_OPT#0.}" # 0.133.0 is Binaryen's version 133
install_tool wasm-opt "$WASM_OPT" wasm-opt "${minor%%.*}"

work="$(mktemp -d "${TMPDIR:-/tmp}/bombe-scene.XXXXXX")"
trap 'rm -rf "$work"' EXIT
digest="$(source_digest)"
registry="${CARGO_HOME:-$HOME/.cargo}"

# The remapping keeps this machine's folders out of the messages in the file.
(
  cd "$root/$scene"
  unset CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_RUSTFLAGS
  CARGO_TARGET_DIR="$root/target/bombe-scene" \
    BOMBE_SCENE_SOURCE="$digest" \
    RUSTFLAGS="--remap-path-prefix=$registry=/cargo --remap-path-prefix=$root=/camerata" \
    cargo build --locked --release --target wasm32-unknown-unknown
)
"$tools/bin/wasm-bindgen" --target no-modules --no-typescript --out-name scene --out-dir "$work" \
  "$root/target/bombe-scene/wasm32-unknown-unknown/release/camerata_bombe_scene.wasm"
"$tools/bin/wasm-opt" -O3 --enable-bulk-memory --enable-sign-ext --enable-mutable-globals \
  --enable-nontrapping-float-to-int --enable-multivalue --enable-reference-types \
  "$work/scene_bg.wasm" -o "$work/scene.wasm"
rm "$work/scene_bg.wasm"

for file in scene.wasm scene.js; do
  for place in "$HOME/" "$root/" "$registry/"; do
    if grep -a -q -F "$place" "$work/$file"; then
      echo "build-bombe-scene: $file names a folder of this machine; not kept" >&2
      exit 1
    fi
  done
done
if ! grep -a -q -F "$digest" "$work/scene.wasm"; then
  echo "build-bombe-scene: scene.wasm does not carry the digest of its source" >&2
  exit 1
fi
{
  echo "source $digest"
  echo "scene.wasm $(sha "$work/scene.wasm" | cut -d' ' -f1)"
  echo "scene.js $(sha "$work/scene.js" | cut -d' ' -f1)"
} > "$work/built.txt"

if [ "${1:-}" = --check ]; then
  for file in scene.wasm scene.js built.txt; do
    cmp "$work/$file" "$assets/$file" || {
      echo "build-bombe-scene: $file is not what this source gives; run scripts/build-bombe-scene.sh" >&2
      exit 1
    }
  done
  echo "build-bombe-scene: the checked-in files are what this source gives"
  exit 0
fi
mkdir -p "$assets"
cp "$work/scene.wasm" "$work/scene.js" "$work/built.txt" "$assets/"
wc -c "$assets/scene.wasm" "$assets/scene.js"
