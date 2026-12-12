#!/usr/bin/env bash
# Install the pinned Chrome for Testing build on the macOS UI checks runner (#1035).
#
# The visual baselines are tied to one Chrome major version and platform
# (crates/ui/tests/visual/baselines/CHROME_VERSION). The runner image's own Google Chrome moves
# with the image's weekly updates, on a different day from the owner's Mac, so it is not used.
# This script downloads one Chrome for Testing build from Google's release bucket, checks it
# against the SHA-256 pinned below before unpacking it, checks that it is the major version the
# baselines record, and points CAMERATA_CHROME at it for the later steps (both
# scripts/visual-check.sh and scripts/clickthrough.sh read CAMERATA_CHROME).
#
# Every failure stops the job with a plain sentence: no fallback to another Chrome.
#
# Bump CHROME_VERSION and CHROME_SHA256 together, in the same change that re-approves the
# baselines on a new Chrome major (the camerata-test-env test `ci_workflows` fails on Linux CI
# when the two majors differ). The SHA-256 is of
# https://storage.googleapis.com/chrome-for-testing-public/<version>/mac-arm64/chrome-mac-arm64.zip,
# checked against the MD5 Google's bucket reports for the file (its x-goog-hash header) when the
# pin was taken.

set -euo pipefail

CHROME_VERSION="159.0.8154.59"
CHROME_SHA256="f5ee4cd641f1c3b0b15ec3f5126881fc08a9bf61a35c84b869379c842b6da0b4"

cd "$(git rev-parse --show-toplevel)"

fail() {
  echo "ci-install-chrome: $*" >&2
  echo "::error title=Pinned Chrome::$*"
  exit 1
}

[ "$(uname -s)" = "Darwin" ] || fail "this runner is $(uname -s), not macOS: the baselines are macOS renders."
[ "$(uname -m)" = "arm64" ] || fail "this runner is $(uname -m), not arm64: the baselines are Apple Silicon renders."

recorded="crates/ui/tests/visual/baselines/CHROME_VERSION"
[ -f "$recorded" ] || fail "$recorded is missing, so there is no approved Chrome version to match."
recorded_version="$(sed -n 1p "$recorded" | tr -d '[:space:]')"
recorded_platform="$(sed -n 2p "$recorded" | tr -d '[:space:]')"
[ "$recorded_platform" = "macos-aarch64" ] ||
  fail "the baselines were approved on $recorded_platform, and this runner is macos-aarch64."
[ "${recorded_version%%.*}" = "${CHROME_VERSION%%.*}" ] ||
  fail "the baselines were approved with Chrome $recorded_version and this script pins Chrome for Testing $CHROME_VERSION: pin a ${recorded_version%%.*} build here in the change that re-approved them."

archive="chrome-mac-arm64.zip"
work="${RUNNER_TEMP:-$(mktemp -d)}/chrome-for-testing"
rm -rf "$work"
mkdir -p "$work"
curl -fsSL --retry 3 -o "${work}/${archive}" \
  "https://storage.googleapis.com/chrome-for-testing-public/${CHROME_VERSION}/mac-arm64/${archive}" ||
  fail "could not download Chrome for Testing ${CHROME_VERSION} for mac-arm64."
echo "${CHROME_SHA256}  ${work}/${archive}" | shasum -a 256 -c - ||
  fail "the downloaded Chrome for Testing ${CHROME_VERSION} does not match its pinned SHA-256; nothing was unpacked."
# ditto keeps the app bundle's symbolic links and code signature as macOS expects.
ditto -x -k "${work}/${archive}" "$work"

chrome="${work}/chrome-mac-arm64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing"
[ -x "$chrome" ] || fail "the unpacked archive has no Chrome binary at: $chrome"
reported="$("$chrome" --version)" || fail "the pinned Chrome did not start: $chrome --version failed."
echo "ci-install-chrome: $reported"
case "$reported" in
  *" ${CHROME_VERSION}"*) ;;
  *) fail "the pinned Chrome reports \"$reported\", not ${CHROME_VERSION}." ;;
esac

if [ -n "${GITHUB_ENV:-}" ]; then
  echo "CAMERATA_CHROME=${chrome}" >> "$GITHUB_ENV"
fi
echo "ci-install-chrome: CAMERATA_CHROME=${chrome}"
