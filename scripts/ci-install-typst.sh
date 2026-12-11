#!/usr/bin/env bash
# Install a pinned typst release binary on the CI runner.
#
# Several tests render the audit report to PDF through `typst compile`; without the binary
# they either skip their PDF leg or fail, so the PDF path would go unmeasured. The version
# matches the one used for local development, and the archive is checked against a pinned
# SHA-256 before it is unpacked.

set -euo pipefail

TYPST_VERSION="0.15.0"
TYPST_ARCHIVE="typst-x86_64-unknown-linux-musl.tar.xz"
TYPST_SHA256="59b207df01be2dab9f13e80f73d04d7ff8273ffd46b3dd1b9eef5c60f3eeabea"
SHA256_CHECK=(sha256sum -c -)

# The arm64 macOS runner of ui-macos.yml: its click-through tests export real PDFs (the harness
# seeds the machine's typst as the pinned one). Both checksums are the product's own pins
# (crates/server/src/pinned_tools/pins.rs). The three Linux lines above stay as they are:
# scripts/ci-clean-container-inspection.sh reads them by name.
TYPST_MAC_ARCHIVE="typst-aarch64-apple-darwin.tar.xz"
TYPST_MAC_SHA256="fe53838737abf93a774495952a1a797b4686e9c4a21c2d99b9fdf77f46cc3572"
if [ "$(uname -s)-$(uname -m)" = "Darwin-arm64" ]; then
  TYPST_ARCHIVE="${TYPST_MAC_ARCHIVE}"
  TYPST_SHA256="${TYPST_MAC_SHA256}"
  SHA256_CHECK=(shasum -a 256 -c -)
fi
TYPST_TARGET="${TYPST_ARCHIVE%.tar.xz}"

work="$(mktemp -d)"
curl -fsSL --retry 3 -o "${work}/${TYPST_ARCHIVE}" \
  "https://github.com/typst/typst/releases/download/v${TYPST_VERSION}/${TYPST_ARCHIVE}"
echo "${TYPST_SHA256}  ${work}/${TYPST_ARCHIVE}" | "${SHA256_CHECK[@]}"
tar -xJf "${work}/${TYPST_ARCHIVE}" -C "${work}"
sudo install -m 0755 "${work}/${TYPST_TARGET}/typst" /usr/local/bin/typst
typst --version
