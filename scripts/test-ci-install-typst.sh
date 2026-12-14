#!/usr/bin/env bash
# Shell test for scripts/ci-install-typst.sh (#1105). `curl` is stubbed on PATH to copy a small
# tar.xz that holds a fake `typst`, so nothing is downloaded. It proves the build is chosen by CPU
# (the test image is arm64, a bare runner is x86_64), that the archive is checked against the
# pinned SHA-256 before it is unpacked, and that a mismatch prints the sum it got and installs
# nothing.
#
#   scripts/test-ci-install-typst.sh
#
# Leaves nothing behind. Kept to bash 3.2 (macOS).
set -u
SCRIPT="${1:-$(cd "$(dirname "$0")" && pwd)/ci-install-typst.sh}"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/bin"
failures=0
scenario=""
fail() {
  echo "FAIL [$scenario]: $1" >&2
  cat "$T/out" >&2
  failures=$((failures + 1))
}
sha_of() {
  if command -v sha256sum > /dev/null 2>&1; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi
}

# An archive laid out like typst's release: <name>/typst.
make_archive() { # $1 = folder name, $2 = archive path
  rm -rf "$T/src"
  mkdir -p "$T/src/$1"
  printf '#!/bin/sh\necho "typst 0.0.0"\n' > "$T/src/$1/typst"
  chmod +x "$T/src/$1/typst"
  (cd "$T/src" && tar -cJf "$2" "$1")
}
make_archive typst-x86_64-unknown-linux-musl "$T/x86.tar.xz"
make_archive typst-aarch64-unknown-linux-musl "$T/arm.tar.xz"

cat > "$T/bin/curl" <<'STUB'
#!/usr/bin/env bash
args="$*"
out=""
while [ "$#" -gt 0 ]; do
  if [ "$1" = "-o" ]; then out="$2"; shift; fi
  shift
done
echo "$args" >> "$STUB_CURL_CALLS"
cp "$STUB_ARCHIVE" "$out"
STUB
chmod +x "$T/bin/curl"

# run <scenario> <cpu> <archive> <pinned sha>
run() {
  scenario="$1"
  : > "$T/curl-calls"
  rm -rf "$T/installed"
  mkdir -p "$T/installed"
  CI_TYPST_ARCH="$2" CI_TYPST_SHA256="$4" CI_TYPST_BIN_DIR="$T/installed" \
    STUB_ARCHIVE="$3" STUB_CURL_CALLS="$T/curl-calls" PATH="$T/bin:$PATH" \
    bash "$SCRIPT" > "$T/out" 2>&1
  status=$?
}

run x86-installs x86_64 "$T/x86.tar.xz" "$(sha_of "$T/x86.tar.xz")"
[ "$status" -eq 0 ] || fail "exit $status, want 0"
grep -q "typst-x86_64-unknown-linux-musl.tar.xz" "$T/curl-calls" || fail "x86_64 did not ask for its own archive"
[ -x "$T/installed/typst" ] || fail "typst was not installed"

run arm-installs aarch64 "$T/arm.tar.xz" "$(sha_of "$T/arm.tar.xz")"
[ "$status" -eq 0 ] || fail "exit $status, want 0"
grep -q "typst-aarch64-unknown-linux-musl.tar.xz" "$T/curl-calls" || fail "aarch64 did not ask for its own archive"
[ -x "$T/installed/typst" ] || fail "typst was not installed on arm64"

run mismatch aarch64 "$T/arm.tar.xz" "0000000000000000000000000000000000000000000000000000000000000000"
[ "$status" -ne 0 ] || fail "exit 0 on a checksum mismatch"
[ ! -e "$T/installed/typst" ] || fail "typst was installed after a checksum mismatch"
grep -q "$(sha_of "$T/arm.tar.xz")" "$T/out" || fail "the failure does not show the sum it got"

run unknown-cpu riscv64 "$T/arm.tar.xz" "x"
[ "$status" -ne 0 ] || fail "exit 0 on a CPU with no pinned build"

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "test-ci-install-typst: all scenarios passed"
