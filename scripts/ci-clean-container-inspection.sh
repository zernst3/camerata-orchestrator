#!/usr/bin/env bash
# Prove that a clean machine completes an inspection, PDF included (#587).
#
# Builds the `camerata` binary and the test `crates/cli/tests/inspect_clean_container_e2e.rs` on
# the runner, then runs that test inside a bare Ubuntu image, which has no python3, node, git,
# typst or ruff. With CAMERATA_CLEAN_CONTAINER=1 the test checks those are absent before it runs
# the inspection over a tooling folder seeded by the fixture source. The PDF is rendered by the
# pinned Typst, installed from the official release file through the real pin and its checksum.
#
# The image's glibc matches the runner's (both Ubuntu 24.04), so binaries built here run there.

set -euo pipefail

# ubuntu:24.04, pinned by the digest Docker Hub served for that tag on 2026-11-30 (a tag can move).
IMAGE="${CLEAN_CONTAINER_IMAGE:-ubuntu:24.04@sha256:562111b88caa79c71391c0c4d3c2114a7d5c35915c20561fd893cb1e07929e6b}"
TEST=inspect_clean_container_e2e
TEST_NAME=a_clean_machine_completes_an_inspection_pdf_included_with_only_the_tooling_folder

# The Typst release CI already pins (version, file name and checksum), for the runner's x86_64.
eval "$(scripts/ci-install-typst.sh --print-pins x86_64)"

exe="$(cargo test -p camerata --test "${TEST}" --locked --no-run --message-format=json \
  | jq -r --arg t "${TEST}" \
      'select(.reason == "compiler-artifact" and .target.name == $t and .profile.test) | .executable' \
  | tail -n 1)"
test -x "${exe}"
echo "test binary: ${exe}"

work="$(mktemp -d)"
curl -fsSL --retry 3 -o "${work}/${TYPST_ARCHIVE}" \
  "https://github.com/typst/typst/releases/download/v${TYPST_VERSION}/${TYPST_ARCHIVE}"
echo "${TYPST_SHA256}  ${work}/${TYPST_ARCHIVE}" | sha256sum -c -

# The workspace is mounted at the same path, so the paths compiled into the test binary (the
# `camerata` binary beside it) resolve inside the container.
docker run --rm \
  -v "${PWD}:${PWD}" \
  -v "${work}:/typst-release:ro" \
  -w "${PWD}" \
  -e CI=true \
  -e CAMERATA_CLEAN_CONTAINER=1 \
  -e "CAMERATA_TEST_TYPST_ARCHIVE=/typst-release/${TYPST_ARCHIVE}" \
  "${IMAGE}" \
  "${exe}" --exact "${TEST_NAME}" --nocapture
