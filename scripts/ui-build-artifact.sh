#!/usr/bin/env bash
# Pack the UI checks' build output on one machine and unpack it, checked, on the others.
#
#   scripts/ui-build-artifact.sh pack <archive.tar.zst>
#       Archive target/test-image (the build folder of the test image: the server, the app, the
#       test binaries, their fingerprints and the cargo home the harness's own `cargo build` reads)
#       without its incremental folder, with every file's time kept. Prints
#       "size=<bytes>" and "sha256=<hex>" of the archive on two lines: the workflow keeps them as
#       job outputs, a channel apart from the archive itself.
#   scripts/ui-build-artifact.sh unpack <archive.tar.zst> <size> <sha256>
#       Check the archive against the size and the digest FIRST, and extract it into the repository
#       root only when both match; any difference fails and extracts nothing.
#
# Why the times are kept and the files stay at the same path (docs/UI_TESTING.md, "UI checks on
# four machines"): the click-through harness runs `cargo build` itself, and cargo rebuilds what its
# fingerprints call stale; the test binaries also hold absolute paths (`env!("CARGO_BIN_EXE_*")`),
# and the image mounts the checkout at /work on every machine, so they run where they were built.
# The archive is a workflow artifact of the same run with a short retention, never an Actions
# cache entry (the repository's caches are near GitHub's limit).
#
# Tested by scripts/test-ui-build-artifact.sh. Kept to bash 3.2, the bash macOS ships.

# pipefail: a failing tar or zstd fails the pipeline it is in.
set -uo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
folder="target/test-image"

usage() {
  echo "usage: $0 pack <archive.tar.zst> | unpack <archive.tar.zst> <size> <sha256>" >&2
  exit 2
}

sha_of() {
  if command -v sha256sum > /dev/null 2>&1; then
    sha256sum "$1" | cut -d' ' -f1
  else
    shasum -a 256 "$1" | cut -d' ' -f1
  fi
}

size_of() {
  wc -c < "$1" | tr -d ' '
}

[ "$#" -ge 2 ] || usage
mode="$1"
archive="$2"
case "$mode" in
  pack)
    [ "$#" -eq 2 ] || usage
    [ -d "${root}/${folder}" ] || { echo "ui-build-artifact: ${folder} is missing, so there is nothing to pack" >&2; exit 1; }
    # Absolute so the archive lands where the caller said, whatever the folder it runs from.
    case "$archive" in /*) ;; *) archive="$(pwd)/${archive}" ;; esac
    (
      cd "$root" || exit 1
      tar --exclude="${folder}/debug/incremental" --exclude="${folder}/release" \
        -cf - "$folder" | zstd -T0 -3 -q -f -o "$archive"
    ) || { echo "ui-build-artifact: packing ${folder} failed" >&2; exit 1; }
    echo "size=$(size_of "$archive")"
    echo "sha256=$(sha_of "$archive")"
    ;;
  unpack)
    [ "$#" -eq 4 ] || usage
    want_size="$3"
    want_sha="$4"
    [ -f "$archive" ] || { echo "ui-build-artifact: ${archive} is missing" >&2; exit 1; }
    case "$want_size" in '' | *[!0-9]*) echo "ui-build-artifact: the expected size '${want_size}' is not a number" >&2; exit 1 ;; esac
    case "$want_sha" in
      [0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f]*) ;;
      *) echo "ui-build-artifact: the expected digest '${want_sha}' is not a digest" >&2; exit 1 ;;
    esac
    got_size="$(size_of "$archive")"
    if [ "$got_size" != "$want_size" ]; then
      echo "ui-build-artifact: ${archive} is ${got_size} bytes, the build job packed ${want_size}; nothing extracted" >&2
      exit 1
    fi
    got_sha="$(sha_of "$archive")"
    if [ "$got_sha" != "$want_sha" ]; then
      echo "ui-build-artifact: ${archive} has digest ${got_sha}, the build job packed ${want_sha}; nothing extracted" >&2
      exit 1
    fi
    echo "ui-build-artifact: ${archive} matches the build job (${got_size} bytes, sha256 ${got_sha})"
    (
      cd "$root" || exit 1
      zstd -d -q -c "$archive" | tar -xpf -
    ) || { echo "ui-build-artifact: extracting ${archive} failed" >&2; exit 1; }
    echo "ui-build-artifact: extracted into ${root}/${folder}"
    ;;
  *) usage ;;
esac
