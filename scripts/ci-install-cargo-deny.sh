#!/usr/bin/env bash
# Install a pinned cargo-deny release binary on the CI runner (#1257).
#
# The `deny` job used EmbarkStudios/cargo-deny-action, which builds a Docker image and pulls its
# base from Docker Hub, where the pull limit turned gates red with no code at fault. This script
# downloads the same cargo-deny release from GitHub instead and checks the archive against a
# pinned SHA-256 before it is unpacked, the way scripts/ci-install-nextest.sh pins nextest. Bump
# the version and the checksum together.
#
# Release page and its published checksum file for this build:
#   https://github.com/EmbarkStudios/cargo-deny/releases/tag/0.20.2
#   cargo-deny-0.20.2-x86_64-unknown-linux-musl.tar.gz.sha256

set -euo pipefail

DENY_VERSION="0.20.2"
DENY_NAME="cargo-deny-${DENY_VERSION}-x86_64-unknown-linux-musl"
DENY_SHA256_DEFAULT="9f12ed4c49936e09b48bf862b595cde2fe64fcbd9d74dfacac6131ca824c8d5f"
# The two overrides exist for scripts/test-ci-install-cargo-deny.sh only.
DENY_SHA256="${CI_DENY_SHA256:-$DENY_SHA256_DEFAULT}"
BIN_DIR="${CI_DENY_BIN_DIR:-${CARGO_HOME:-$HOME/.cargo}/bin}"

sha_of() {
  if command -v sha256sum > /dev/null 2>&1; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi
}

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
archive="${work}/${DENY_NAME}.tar.gz"
curl -fsSL --retry 3 -o "$archive" \
  "https://github.com/EmbarkStudios/cargo-deny/releases/download/${DENY_VERSION}/${DENY_NAME}.tar.gz"
got="$(sha_of "$archive")"
if [ "$got" != "$DENY_SHA256" ]; then
  echo "ci-install-cargo-deny: ${DENY_NAME}.tar.gz has SHA-256 ${got}, the pin is ${DENY_SHA256}; installing nothing." >&2
  exit 1
fi
tar -xzf "$archive" -C "$work"
bin="$(find "$work" -name cargo-deny -type f | head -n 1)"
if [ -z "$bin" ]; then
  echo "ci-install-cargo-deny: the archive holds no cargo-deny binary; installing nothing." >&2
  exit 1
fi
install -d "$BIN_DIR"
install -m 0755 "$bin" "${BIN_DIR}/cargo-deny"
"${BIN_DIR}/cargo-deny" --version
