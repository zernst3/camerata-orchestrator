#!/usr/bin/env bash
# Install the pinned Chrome for Testing build (#1105) and point CAMERATA_CHROME at it, for the
# click-throughs and the visual check. It runs in the test image's build (ci/test-image/Dockerfile,
# Linux arm64) and on a bare Linux x86_64 machine.
#
# The pin is an exact version and, for each CPU, two checksums of Google's zip for it: the
# SHA-256 and the MD5. The MD5 is the hash Google's own storage reports for the object
# (`x-goog-hash`, read with a HEAD request), so it is a second source that no download of ours
# produced; the SHA-256 is the sum of the zip as first downloaded by CI. Both must match before
# the zip is unpacked, and the unpacked binary must report the pinned version. Any difference
# fails with a plain message and installs nothing: a Chrome that moved under the pin is a
# failure, never a pass on another browser. The version is the one the visual baselines were
# approved with (crates/ui/tests/visual/baselines/CHROME_VERSION); scripts/test-ci-install-chrome.sh
# keeps the two equal.
#
# Layout: the unpacked folder is kept as <DIR>/<version>/browser/, so the binary is
# <DIR>/<version>/browser/chrome on either CPU.
#
# A cached install is used only when the SHA-256 recorded beside it is the pinned one and the
# binary still reports the pinned version; anything else is fetched again.
#
# CI_CHROME_URL, CI_CHROME_SHA256, CI_CHROME_MD5, CI_CHROME_VERSION, CI_CHROME_DIR and
# CI_CHROME_ARCH exist only for the shell test (scripts/test-ci-install-chrome.sh), which stubs
# curl. Nothing else sets them.
#
# Kept to bash 3.2 and to tools macOS also has, so the script test runs in the Script tests job.

set -euo pipefail

VERSION="${CI_CHROME_VERSION:-159.0.8154.59}"
ARCH="${CI_CHROME_ARCH:-$(uname -m)}"

# Per-CPU pins: the platform name in Google's storage, the zip's name, its SHA-256 and its MD5.
# Google publishes no SHA-256 for these zips, so the SHA-256 is the sum of the zip as first
# downloaded by the CI job when the pin was set. The MD5 is Google's own (the object's
# x-goog-hash header, 2026-12-14). A mismatch prints the sums that were downloaded; moving a pin
# means reading them, reviewing them and committing them here.
case "$ARCH" in
  x86_64 | amd64)
    PLATFORM="linux64"
    ZIP="chrome-linux64.zip"
    SHA256="90a50ae501264dcba9ebacf3986475a8ca4fc42c455d06e431da85bea4cca423"
    MD5="4380465c0721b2d9fb805e79538a9726"
    ;;
  aarch64 | arm64)
    PLATFORM="linux-arm64"
    ZIP="chrome-linux-arm64.zip"
    SHA256="fe56e982b4c76a71884a0ebc624ad8c0e47a8b64675bca90e588036adfac3fe9"
    MD5="7b4c33435fe90173e68d9ef878c51dcf"
    ;;
  *)
    echo "ci-install-chrome: no Chrome for Testing build is pinned for the CPU '${ARCH}'; nothing was installed." >&2
    exit 1
    ;;
esac
URL="${CI_CHROME_URL:-https://storage.googleapis.com/chrome-for-testing-public/${VERSION}/${PLATFORM}/${ZIP}}"
PINNED_SHA256="${CI_CHROME_SHA256:-$SHA256}"
PINNED_MD5="${CI_CHROME_MD5:-$MD5}"
DIR="${CI_CHROME_DIR:-${HOME}/chrome-for-testing}"

dest="${DIR}/${VERSION}"
bin="${dest}/browser/chrome"

sha_of() {
  if command -v sha256sum > /dev/null 2>&1; then
    sha256sum "$1" | cut -d' ' -f1
  else
    shasum -a 256 "$1" | cut -d' ' -f1
  fi
}

md5_of() {
  if command -v md5sum > /dev/null 2>&1; then
    md5sum "$1" | cut -d' ' -f1
  else
    md5 -q "$1"
  fi
}

# The version Chrome reports: the first run of digits and dots in its banner.
reported_version() {
  "$1" --version 2> /dev/null | grep -Eo '[0-9]+(\.[0-9]+){3}' | head -n 1 || true
}

export_chrome() {
  echo "ci-install-chrome: Chrome for Testing ${VERSION} at ${bin}"
  if [ -n "${GITHUB_ENV:-}" ]; then
    echo "CAMERATA_CHROME=${bin}" >> "$GITHUB_ENV"
  fi
}

# A cache hit: the recorded sum is the pinned one and the binary reports the pinned version.
if [ -x "$bin" ] && [ "$(cat "${dest}/zip.sha256" 2> /dev/null || true)" = "$PINNED_SHA256" ] \
  && [ "$(reported_version "$bin")" = "$VERSION" ]; then
  echo "ci-install-chrome: using the cached, verified install"
  export_chrome
  exit 0
fi

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

if ! curl -fsSL --retry 3 -o "${work}/${ZIP}" "$URL"; then
  echo "ci-install-chrome: could not download ${URL}; nothing was installed" >&2
  exit 1
fi

got_sha="$(sha_of "${work}/${ZIP}")"
got_md5="$(md5_of "${work}/${ZIP}")"
if [ "$got_md5" != "$PINNED_MD5" ]; then
  echo "ci-install-chrome: the zip's MD5 is not the pinned one (Google's own hash of the object), so nothing was installed." >&2
  echo "ci-install-chrome:   pinned MD5: ${PINNED_MD5}" >&2
  echo "ci-install-chrome:   got MD5:    ${got_md5}" >&2
  echo "ci-install-chrome:   got SHA-256: ${got_sha}" >&2
  exit 1
fi
if [ "$got_sha" != "$PINNED_SHA256" ]; then
  echo "ci-install-chrome: the zip's SHA-256 is not the pinned one, so nothing was installed." >&2
  echo "ci-install-chrome:   pinned SHA-256: ${PINNED_SHA256}" >&2
  echo "ci-install-chrome:   got SHA-256:    ${got_sha}" >&2
  echo "ci-install-chrome: if the pin is being moved on purpose, review the new sum and set" \
    "it for '${ARCH}' in scripts/ci-install-chrome.sh." >&2
  exit 1
fi

mkdir -p "${work}/unpacked"
unzip -q "${work}/${ZIP}" -d "${work}/unpacked"
# The zip holds one folder (chrome-linux64 or chrome-linux-arm64); keep it as `browser`.
count="$(find "${work}/unpacked" -mindepth 1 -maxdepth 1 | wc -l | tr -d ' ')"
if [ "$count" != 1 ]; then
  echo "ci-install-chrome: the zip holds ${count} top-level entries, not one folder; nothing was installed." >&2
  exit 1
fi
top="$(find "${work}/unpacked" -mindepth 1 -maxdepth 1)"
found="$(reported_version "${top}/chrome")"
if [ "$found" != "$VERSION" ]; then
  echo "ci-install-chrome: the unpacked Chrome reports version '${found}', not the pinned ${VERSION}; nothing was installed." >&2
  exit 1
fi

rm -rf "$dest"
mkdir -p "$dest"
mv "$top" "${dest}/browser"
echo "$PINNED_SHA256" > "${dest}/zip.sha256"
export_chrome
