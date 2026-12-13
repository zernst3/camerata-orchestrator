#!/usr/bin/env bash
# Install the pinned Chrome for Testing build on the Linux CI runner (#1105) and point
# CAMERATA_CHROME at it, for the click-throughs and the visual check.
#
# The pin is an exact version and the SHA-256 of Google's linux64 zip for it. The version is the
# one the visual baselines were approved with (crates/ui/tests/visual/baselines/CHROME_VERSION);
# a test in tests/visual_compare.rs keeps the two equal. The zip is checked against the pinned
# sum before it is unpacked, and the unpacked binary must report the pinned version. Any
# difference fails the job with a plain message and installs nothing: a Chrome that moved under
# the pin is a failure, never a pass on another browser.
#
# The install folder is meant to be cached by the workflow (actions/cache keyed on this file, so
# a new pin starts a fresh cache). A cached install is used only when the sum recorded beside it
# is the pinned one and the binary still reports the pinned version; anything else is fetched
# again.
#
# CI_CHROME_URL, CI_CHROME_SHA256, CI_CHROME_VERSION and CI_CHROME_DIR exist only for the shell
# test (scripts/test-ci-install-chrome.sh), which stubs curl. The workflow sets none of them.
#
# Kept to bash 3.2 and to tools macOS also has, so the script test runs in the Script tests job.

set -euo pipefail

VERSION="${CI_CHROME_VERSION:-159.0.8154.59}"
URL="${CI_CHROME_URL:-https://storage.googleapis.com/chrome-for-testing-public/${VERSION}/linux64/chrome-linux64.zip}"
# SHA-256 of chrome-linux64.zip for the version above. Google does not publish sums for these
# zips, so this is the sum of the zip as first downloaded by the CI job when the pin was set (it
# is not checked against a second source). A mismatch prints the
# sum that was downloaded; moving the pin means reading that, reviewing it and committing it.
PINNED_SHA256="${CI_CHROME_SHA256:-90a50ae501264dcba9ebacf3986475a8ca4fc42c455d06e431da85bea4cca423}"
DIR="${CI_CHROME_DIR:-${HOME}/chrome-for-testing}"

dest="${DIR}/${VERSION}"
bin="${dest}/chrome-linux64/chrome"

sha_of() {
  if command -v sha256sum > /dev/null 2>&1; then
    sha256sum "$1" | cut -d' ' -f1
  else
    shasum -a 256 "$1" | cut -d' ' -f1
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

if ! curl -fsSL --retry 3 -o "${work}/chrome-linux64.zip" "$URL"; then
  echo "ci-install-chrome: could not download ${URL}; nothing was installed" >&2
  exit 1
fi

got="$(sha_of "${work}/chrome-linux64.zip")"
if [ "$got" != "$PINNED_SHA256" ]; then
  echo "ci-install-chrome: the zip's SHA-256 is not the pinned one, so nothing was installed." >&2
  echo "ci-install-chrome:   pinned: ${PINNED_SHA256}" >&2
  echo "ci-install-chrome:   got:    ${got}" >&2
  echo "ci-install-chrome: if the pin is being moved on purpose, review the new sum and set" \
    "PINNED_SHA256 in scripts/ci-install-chrome.sh to it." >&2
  exit 1
fi

mkdir -p "${work}/unpacked"
unzip -q "${work}/chrome-linux64.zip" -d "${work}/unpacked"
unpacked_bin="${work}/unpacked/chrome-linux64/chrome"
found="$(reported_version "$unpacked_bin")"
if [ "$found" != "$VERSION" ]; then
  echo "ci-install-chrome: the unpacked Chrome reports version '${found}', not the pinned ${VERSION}; nothing was installed." >&2
  exit 1
fi

rm -rf "$dest"
mkdir -p "$dest"
mv "${work}/unpacked/chrome-linux64" "${dest}/chrome-linux64"
echo "$PINNED_SHA256" > "${dest}/zip.sha256"
export_chrome
