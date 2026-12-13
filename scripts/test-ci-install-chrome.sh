#!/usr/bin/env bash
# Shell test for scripts/ci-install-chrome.sh (#1105). Stubs `curl` on PATH, so nothing is
# downloaded, and builds a small zip that holds a fake `chrome-linux64/chrome` which prints the
# pinned banner. Each scenario runs the script in a temp folder and checks that it installs only
# what matches the pinned checksum and version, and that it fails closed on everything else.
#
#   scripts/test-ci-install-chrome.sh              # tests scripts/ci-install-chrome.sh
#   scripts/test-ci-install-chrome.sh <script>     # tests another copy
#
# Leaves nothing behind: the temp folder is removed on exit. Kept to bash 3.2 (macOS).
set -u
SCRIPT="${1:-$(cd "$(dirname "$0")" && pwd)/ci-install-chrome.sh}"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/bin"
failures=0
scenario=""
fail() {
  echo "FAIL [$scenario]: $1" >&2
  echo "--- output ---" >&2
  cat "$T/out" >&2
  echo "--------------" >&2
  failures=$((failures + 1))
}

sha_of() {
  if command -v sha256sum > /dev/null 2>&1; then
    sha256sum "$1" | cut -d' ' -f1
  else
    shasum -a 256 "$1" | cut -d' ' -f1
  fi
}

VERSION="159.0.8154.59"

# A zip with a fake Chrome that prints $1 as its version banner.
make_zip() { # $1 = banner version, $2 = zip path
  rm -rf "$T/zipsrc"
  mkdir -p "$T/zipsrc/chrome-linux64"
  printf '#!/bin/sh\necho "Google Chrome for Testing %s "\n' "$1" > "$T/zipsrc/chrome-linux64/chrome"
  chmod +x "$T/zipsrc/chrome-linux64/chrome"
  rm -f "$2"
  (cd "$T/zipsrc" && zip -q -r "$2" chrome-linux64)
}

make_zip "$VERSION" "$T/good.zip"
make_zip "158.0.1.1" "$T/wrong-version.zip"
GOOD_SHA="$(sha_of "$T/good.zip")"
WRONG_VERSION_SHA="$(sha_of "$T/wrong-version.zip")"

# The stub curl copies $STUB_ZIP to the -o path and counts its calls.
cat > "$T/bin/curl" <<'STUB'
#!/usr/bin/env bash
out=""
while [ "$#" -gt 0 ]; do
  if [ "$1" = "-o" ]; then out="$2"; shift; fi
  shift
done
echo x >> "$STUB_CURL_CALLS"
[ -n "${STUB_CURL_FAIL:-}" ] && exit 22
cp "$STUB_ZIP" "$out"
STUB
chmod +x "$T/bin/curl"

# run <scenario> <zip> <pinned sha> <pinned version>
run() {
  scenario="$1"
  : > "$T/curl-calls"
  : > "$T/github-env"
  CI_CHROME_URL="https://example.invalid/chrome-linux64.zip" \
    CI_CHROME_SHA256="$3" CI_CHROME_VERSION="$4" CI_CHROME_DIR="$T/install" \
    GITHUB_ENV="$T/github-env" STUB_ZIP="$2" STUB_CURL_CALLS="$T/curl-calls" \
    PATH="$T/bin:$PATH" bash "$SCRIPT" > "$T/out" 2>&1
  status=$?
  downloads=$(wc -l < "$T/curl-calls" | tr -d ' ')
}

# 1. A download that matches the pin installs, reports the version and exports CAMERATA_CHROME.
rm -rf "$T/install"
run installs-the-pinned-build "$T/good.zip" "$GOOD_SHA" "$VERSION"
[ "$status" -eq 0 ] || fail "exit $status, want 0"
[ "$downloads" -eq 1 ] || fail "$downloads downloads, want 1"
[ -x "$T/install/$VERSION/chrome-linux64/chrome" ] || fail "no chrome binary under the install folder"
grep -q "^CAMERATA_CHROME=$T/install/$VERSION/chrome-linux64/chrome\$" "$T/github-env" \
  || fail "CAMERATA_CHROME is not exported to GITHUB_ENV: $(cat "$T/github-env")"

# 2. A second run finds the verified install (the cache hit) and downloads nothing.
run reuses-the-cached-install "$T/good.zip" "$GOOD_SHA" "$VERSION"
[ "$status" -eq 0 ] || fail "exit $status, want 0"
[ "$downloads" -eq 0 ] || fail "$downloads downloads on a cache hit, want 0"
grep -q "^CAMERATA_CHROME=" "$T/github-env" || fail "CAMERATA_CHROME is not exported on a cache hit"

# 3. A download that does not match the pin installs nothing, names both sums and fails.
rm -rf "$T/install"
run refuses-a-checksum-mismatch "$T/good.zip" "$(printf '0%.0s' $(seq 1 64))" "$VERSION"
[ "$status" -ne 0 ] || fail "exit 0 on a checksum mismatch"
[ ! -e "$T/install/$VERSION" ] || fail "an install was left after a checksum mismatch"
grep -q "$GOOD_SHA" "$T/out" || fail "the failure does not show the sum it got"
grep -q "pinned" "$T/out" || fail "the failure does not say what the pin is"
[ ! -s "$T/github-env" ] || fail "CAMERATA_CHROME was exported after a failure"

# 4. A zip that matches the pin but holds another Chrome version fails closed.
rm -rf "$T/install"
run refuses-a-version-mismatch "$T/wrong-version.zip" "$WRONG_VERSION_SHA" "$VERSION"
[ "$status" -ne 0 ] || fail "exit 0 when the installed Chrome is not the pinned version"
grep -q "158.0.1.1" "$T/out" || fail "the failure does not show the version it found"
[ ! -s "$T/github-env" ] || fail "CAMERATA_CHROME was exported after a failure"

# 5. A cached install whose recorded checksum is not the pin is not trusted: it is fetched again.
rm -rf "$T/install"
run seed-the-cache "$T/good.zip" "$GOOD_SHA" "$VERSION"
echo "not-the-pinned-sum" > "$T/install/$VERSION/zip.sha256"
run distrusts-a-cache-with-another-sum "$T/good.zip" "$GOOD_SHA" "$VERSION"
[ "$status" -eq 0 ] || fail "exit $status, want 0"
[ "$downloads" -eq 1 ] || fail "$downloads downloads, want 1 (the cache was not trusted)"

# 6. A failed download fails the script and installs nothing.
rm -rf "$T/install"
STUB_CURL_FAIL=1 run download-fails "$T/good.zip" "$GOOD_SHA" "$VERSION"
[ "$status" -ne 0 ] || fail "exit 0 when the download failed"
[ ! -e "$T/install/$VERSION" ] || fail "an install was left after a failed download"

# 7. The pin is the Chrome the baselines were approved with: same version as baselines/CHROME_VERSION.
scenario="pin-matches-the-baselines"
: > "$T/out"
pinned="$(sed -n 's/^VERSION="\${CI_CHROME_VERSION:-\([0-9.]*\)}"$/\1/p' "$SCRIPT")"
approved="$(head -n 1 "$(cd "$(dirname "$0")/.." && pwd)/crates/ui/tests/visual/baselines/CHROME_VERSION")"
[ -n "$pinned" ] || fail "could not read the pinned version from $SCRIPT"
[ "$pinned" = "$approved" ] || fail "the script pins Chrome $pinned but the baselines were approved with $approved"

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "test-ci-install-chrome: all scenarios passed"
