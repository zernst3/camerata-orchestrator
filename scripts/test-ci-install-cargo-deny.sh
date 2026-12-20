#!/usr/bin/env bash
# script-test-runner: linux
# Shell test for scripts/ci-install-cargo-deny.sh (#1257). `curl` is stubbed on PATH to copy a
# small tar.gz that holds a fake `cargo-deny`, so nothing is downloaded. It proves the archive is
# checked against the pinned SHA-256 before it is unpacked, that a wrong checksum prints the sum
# it got and installs nothing, and that an archive with no cargo-deny binary fails.
#
#   scripts/test-ci-install-cargo-deny.sh
#
# Leaves nothing behind. Kept to bash 3.2 (macOS).
set -u
SCRIPT="${1:-$(cd "$(dirname "$0")" && pwd)/ci-install-cargo-deny.sh}"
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

if [ ! -f "$SCRIPT" ]; then
  scenario="script-exists"
  : > "$T/out"
  fail "$SCRIPT does not exist"
  echo "$failures failure(s)" >&2
  exit 1
fi

# An archive laid out like cargo-deny's release: <name>/cargo-deny.
make_archive() { # $1 = binary name ("" for none), $2 = archive path
  rm -rf "$T/src"
  mkdir -p "$T/src/cargo-deny-x"
  printf 'readme\n' > "$T/src/cargo-deny-x/README.md"
  if [ -n "$1" ]; then
    printf '#!/bin/sh\necho "cargo-deny 0.0.0"\n' > "$T/src/cargo-deny-x/$1"
    chmod +x "$T/src/cargo-deny-x/$1"
  fi
  (cd "$T/src" && tar -czf "$2" cargo-deny-x)
}
make_archive cargo-deny "$T/good.tar.gz"
make_archive "" "$T/empty.tar.gz"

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

# run <scenario> <archive> <pinned sha>
run() {
  scenario="$1"
  : > "$T/curl-calls"
  rm -rf "$T/installed"
  mkdir -p "$T/installed"
  CI_DENY_SHA256="$3" CI_DENY_BIN_DIR="$T/installed" \
    STUB_ARCHIVE="$2" STUB_CURL_CALLS="$T/curl-calls" PATH="$T/bin:$PATH" \
    bash "$SCRIPT" > "$T/out" 2>&1
  status=$?
}

run installs "$T/good.tar.gz" "$(sha_of "$T/good.tar.gz")"
[ "$status" -eq 0 ] || fail "exit $status, want 0"
grep -q "github.com/EmbarkStudios/cargo-deny/releases/download/" "$T/curl-calls" || fail "did not download from the GitHub release"
[ -x "$T/installed/cargo-deny" ] || fail "cargo-deny was not installed"

run wrong-checksum "$T/good.tar.gz" "0000000000000000000000000000000000000000000000000000000000000000"
[ "$status" -ne 0 ] || fail "exit 0 on a checksum mismatch"
[ ! -e "$T/installed/cargo-deny" ] || fail "cargo-deny was installed after a checksum mismatch"
grep -q "$(sha_of "$T/good.tar.gz")" "$T/out" || fail "the failure does not show the sum it got"

run missing-binary "$T/empty.tar.gz" "$(sha_of "$T/empty.tar.gz")"
[ "$status" -ne 0 ] || fail "exit 0 when the archive holds no cargo-deny"
[ ! -e "$T/installed/cargo-deny" ] || fail "something was installed from an archive with no cargo-deny"

# The pin in the script itself is a version and a 64 hex digit sum.
scenario="pins"
: > "$T/out"
grep -Eq '^DENY_VERSION="[0-9]+\.[0-9]+\.[0-9]+"$' "$SCRIPT" || fail "DENY_VERSION is not a pinned x.y.z"
grep -Eq '^DENY_SHA256_DEFAULT="[0-9a-f]{64}"$' "$SCRIPT" || fail "the default SHA-256 is not 64 hex digits"

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "test-ci-install-cargo-deny: all scenarios passed"
