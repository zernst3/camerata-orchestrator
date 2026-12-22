#!/usr/bin/env bash
# Shell test for scripts/ui-build-artifact.sh: the build output of the UI checks travels between
# machines packed, checked by size and digest, with file times kept and no incremental folder.
# Runs against a copy of the script in a temp "repository", so nothing real is touched.
#
#   scripts/test-ui-build-artifact.sh             # tests scripts/ui-build-artifact.sh
#   scripts/test-ui-build-artifact.sh <script>    # tests another copy
#
# Leaves nothing behind. Kept to bash 3.2 (macOS).
set -u
SCRIPT="${1:-$(cd "$(dirname "$0")" && pwd)/ui-build-artifact.sh}"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
failures=0
scenario=""
fail() {
  echo "FAIL [$scenario]: $1" >&2
  [ ! -s "$T/out" ] || { echo "--- output ---" >&2; cat "$T/out" >&2; echo "--------------" >&2; }
  failures=$((failures + 1))
}
if ! command -v zstd > /dev/null 2>&1; then
  echo "FAIL: zstd is not installed, so the test cannot run" >&2
  exit 1
fi

# A repository: the script in scripts/, a build folder with a binary, a deps file, an incremental
# folder that must stay out, and files with an old time that must keep it.
mk_repo() { # folder
  mkdir -p "$1/scripts" "$1/target/test-image/debug/deps" "$1/target/test-image/debug/incremental/x"
  cp "$SCRIPT" "$1/scripts/ui-build-artifact.sh"
  echo "binary" > "$1/target/test-image/debug/deps/clickthrough-abc"
  echo "inc" > "$1/target/test-image/debug/incremental/x/data"
  touch -t 202001010000 "$1/target/test-image/debug/deps/clickthrough-abc"
}
mk_repo "$T/a"
bash "$T/a/scripts/ui-build-artifact.sh" pack "$T/pack.tar.zst" > "$T/out" 2>&1
[ $? -eq 0 ] || fail "pack failed"
size="$(grep '^size=' "$T/out" | cut -d= -f2)"
sha="$(grep '^sha256=' "$T/out" | cut -d= -f2)"
[ "$size" = "$(wc -c < "$T/pack.tar.zst" | tr -d ' ')" ] || fail "pack printed the wrong size"
[ -n "$sha" ] || fail "pack printed no digest"

scenario="unpack: the matching archive extracts, with times kept and no incremental folder"
mk_repo "$T/b"; rm -rf "$T/b/target"
bash "$T/b/scripts/ui-build-artifact.sh" unpack "$T/pack.tar.zst" "$size" "$sha" > "$T/out" 2>&1
[ $? -eq 0 ] || fail "unpack of a matching archive failed"
[ "$(cat "$T/b/target/test-image/debug/deps/clickthrough-abc" 2> /dev/null)" = binary ] || fail "the binary did not come back"
[ ! -e "$T/b/target/test-image/debug/incremental" ] || fail "the incremental folder was packed"
[ -z "$(find "$T/b/target/test-image/debug/deps/clickthrough-abc" -newermt 2020-06-01 2> /dev/null)" ] || fail "the file time was not kept"

scenario="unpack: a wrong size extracts nothing"
rm -rf "$T/b/target"
bash "$T/b/scripts/ui-build-artifact.sh" unpack "$T/pack.tar.zst" "$((size + 1))" "$sha" > "$T/out" 2>&1
[ $? -ne 0 ] || fail "a wrong size was accepted"
[ ! -e "$T/b/target" ] || fail "something was extracted"
grep -q "bytes" "$T/out" || fail "the size difference is not named"

scenario="unpack: a wrong digest extracts nothing"
bash "$T/b/scripts/ui-build-artifact.sh" unpack "$T/pack.tar.zst" "$size" "$(echo "$sha" | tr 0-9a-f a-f0-9)" > "$T/out" 2>&1
[ $? -ne 0 ] || fail "a wrong digest was accepted"
[ ! -e "$T/b/target" ] || fail "something was extracted"

scenario="unpack: a changed archive of the same size is refused"
cp "$T/pack.tar.zst" "$T/changed.tar.zst"
printf 'X' | dd of="$T/changed.tar.zst" bs=1 seek=20 conv=notrunc 2> /dev/null
bash "$T/b/scripts/ui-build-artifact.sh" unpack "$T/changed.tar.zst" "$size" "$sha" > "$T/out" 2>&1
[ $? -ne 0 ] || fail "a changed archive was accepted"
[ ! -e "$T/b/target" ] || fail "something was extracted"

scenario="unpack: a missing archive, and a missing build folder on pack"
bash "$T/b/scripts/ui-build-artifact.sh" unpack "$T/none.tar.zst" "$size" "$sha" > "$T/out" 2>&1
[ $? -ne 0 ] || fail "a missing archive was accepted"
bash "$T/b/scripts/ui-build-artifact.sh" pack "$T/p2.tar.zst" > "$T/out" 2>&1
[ $? -ne 0 ] || fail "packing a missing build folder passed"

if [ "$failures" -ne 0 ]; then
  echo "test-ui-build-artifact: ${failures} failure(s)" >&2
  exit 1
fi
echo "OK: scripts/ui-build-artifact.sh packs and unpacks the build output, checked by size and digest"
