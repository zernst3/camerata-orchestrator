#!/usr/bin/env bash
# Install a pinned typst release binary on the CI runner and in the test image (#1105).
#
# Several tests render the audit report to PDF through `typst compile`; without the binary
# they either skip their PDF leg or fail, so the PDF path would go unmeasured. The version
# matches the one used for local development, and the archive is checked against a pinned
# SHA-256 (one per CPU: the test image is arm64, a bare runner is x86_64) before it is unpacked.
# A mismatch prints the sum that was downloaded and installs nothing.
#
# The binary goes to /usr/local/bin with sudo, or without it when already root (the image build).
# `ci-install-typst.sh --print-pins [CPU]` prints TYPST_VERSION, TYPST_ARCHIVE and TYPST_SHA256 for
# a CPU (default: this machine's) as shell assignments, downloads nothing and ignores the test
# overrides. Other scripts read the pins through it (scripts/ci-clean-container-inspection.sh),
# never by grepping this file, whose layout is free to change.
# The download is tried four times. Each try has a time limit of its own, so a connection that
# stands still is given up, and every kind of failure is tried again: `--retry` alone gives up on a
# runner that could not connect for a moment ("curl: (7) Failed to connect to github.com port 443
# after 22 ms"), which cost a whole round of the gate.
#
# CI_TYPST_ARCH, CI_TYPST_SHA256, CI_TYPST_BIN_DIR, CI_TYPST_TRY_SECS and CI_TYPST_RETRY_WAIT_SECS
# are for the shell test (scripts/test-ci-install-typst.sh), which stands in for curl.

set -euo pipefail

TYPST_VERSION="0.15.0"
print_pins=0
if [ "${1:-}" = "--print-pins" ]; then
  print_pins=1
  shift
fi
ARCH="${1:-${CI_TYPST_ARCH:-$(uname -m)}}"
case "$ARCH" in
  x86_64 | amd64)
    TYPST_TARGET="x86_64-unknown-linux-musl"
    TYPST_SHA256="59b207df01be2dab9f13e80f73d04d7ff8273ffd46b3dd1b9eef5c60f3eeabea"
    ;;
  aarch64 | arm64)
    TYPST_TARGET="aarch64-unknown-linux-musl"
    # The sum of the archive as first downloaded by the CI job that set this pin.
    TYPST_SHA256="cdf50ffc7b8ba759ed02200632eda3d78eb8b99aacb6611f4f75684990647620"
    ;;
  *)
    echo "ci-install-typst: no typst build is pinned for the CPU '${ARCH}'; nothing was installed." >&2
    exit 1
    ;;
esac
TYPST_ARCHIVE="typst-${TYPST_TARGET}.tar.xz"
if [ "$print_pins" -eq 1 ]; then
  printf 'TYPST_VERSION="%s"\nTYPST_ARCHIVE="%s"\nTYPST_SHA256="%s"\n' \
    "$TYPST_VERSION" "$TYPST_ARCHIVE" "$TYPST_SHA256"
  exit 0
fi
TYPST_SHA256="${CI_TYPST_SHA256:-$TYPST_SHA256}"
BIN_DIR="${CI_TYPST_BIN_DIR:-/usr/local/bin}"

sha_of() {
  if command -v sha256sum > /dev/null 2>&1; then
    sha256sum "$1" | cut -d' ' -f1
  else
    shasum -a 256 "$1" | cut -d' ' -f1
  fi
}

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
# At most four tries of a minute and three waits: under the time limit of the workflow's step.
curl -fsSL --retry 3 --retry-all-errors --retry-delay "${CI_TYPST_RETRY_WAIT_SECS:-5}" \
  --connect-timeout 15 --max-time "${CI_TYPST_TRY_SECS:-60}" -o "${work}/${TYPST_ARCHIVE}" \
  "https://github.com/typst/typst/releases/download/v${TYPST_VERSION}/${TYPST_ARCHIVE}"
got="$(sha_of "${work}/${TYPST_ARCHIVE}")"
if [ "$got" != "$TYPST_SHA256" ]; then
  echo "ci-install-typst: the archive's SHA-256 is not the pinned one, so nothing was installed." >&2
  echo "ci-install-typst:   pinned: ${TYPST_SHA256}" >&2
  echo "ci-install-typst:   got:    ${got}" >&2
  exit 1
fi
tar -xJf "${work}/${TYPST_ARCHIVE}" -C "${work}"

sudo_cmd=""
if [ "$(id -u)" -ne 0 ] && [ -z "${CI_TYPST_BIN_DIR:-}" ]; then
  sudo_cmd="sudo"
fi
$sudo_cmd install -m 0755 "${work}/typst-${TYPST_TARGET}/typst" "${BIN_DIR}/typst"
"${BIN_DIR}/typst" --version
