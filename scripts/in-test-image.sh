#!/usr/bin/env bash
# Run a command, the click-throughs or the visual check inside the pinned test image (#1105).
#
#   scripts/in-test-image.sh clickthrough [scripts/clickthrough.sh arguments]
#   scripts/in-test-image.sh visual [scripts/visual-check.sh arguments]
#   scripts/in-test-image.sh run <command> [arguments]      # any command, from the repo root
#   scripts/in-test-image.sh image                          # build or load the image, nothing else
#   scripts/in-test-image.sh id                             # the image's id (the last line printed)
#   scripts/in-test-image.sh tag                            # print the image tag and stop
#
# The image (ci/test-image/Dockerfile) is Linux arm64: it runs natively on an Apple silicon Mac
# (Docker or Colima) and on GitHub's arm64 Linux runners, and under emulation anywhere else (slow,
# and the visual check there is unproven: docs/UI_TESTING.md, "Test container"). It holds the
# system packages, a pinned Chrome for Testing, the Rust toolchain from rust-toolchain.toml and
# typst, with the locale, the time zone and the Chrome path fixed.
#
# The tag is the hash of every file the image is built from (the Dockerfile, the Chrome wrapper,
# rust-toolchain.toml and the three install scripts), so the image is rebuilt exactly when one of
# them changes. A missing image is built once. After building or loading, the image's own marker
# (CAMERATA_TEST_IMAGE) must equal the version it was built for, or the script fails.
#
# The repository is mounted at /work and the container runs as the host user. Build output goes to
# target/test-image (CARGO_TARGET_DIR), never the host's own target/, so a Mac's artifacts and the
# image's never mix. The visual check's artifacts are under target/test-image too.
#
# CAMERATA_TEST_IMAGE_ARCHIVE_DIR names a folder to keep the image in as a tar archive: a missing
# image is loaded from there before it is built, and a built one is saved there. CI keeps that
# folder in its cache.
#
# One image for every job of a run (#1105, story 2): the image's id is written beside a saved
# archive (`<archive>.id`) and a loaded archive must match it. A job given CAMERATA_TEST_IMAGE_ID
# (the id the run's image job reported) must end up with exactly that image, and never builds one:
# a build is a different image. `id` prints the image's id as its last line: the recorded one when
# the archive is there and the image is not (no load), else the image's own.
#
# Tested by scripts/test-in-test-image.sh, which stubs docker.
# Kept to bash 3.2, the bash macOS ships.

set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
image_dir="${root}/ci/test-image"
platform="linux/arm64"

usage() {
  echo "usage: $0 clickthrough|visual [arguments] | run <command> [arguments] | image | id | tag" >&2
  exit 2
}
[ "$#" -ge 1 ] || usage
mode="$1"
shift
case "$mode" in
  clickthrough | visual | run | image | id | tag) ;;
  *) usage ;;
esac
if [ "$mode" = run ] && [ "$#" -lt 1 ]; then
  usage
fi

sha_of() {
  if command -v sha256sum > /dev/null 2>&1; then
    sha256sum | cut -d' ' -f1
  else
    shasum -a 256 | cut -d' ' -f1
  fi
}

# Every file the image is built from, in a fixed order, each as "<name>\n<bytes>".
image_files=(
  "ci/test-image/Dockerfile"
  "ci/test-image/chrome-in-image"
  "rust-toolchain.toml"
  "scripts/ci-apt-deps.sh"
  "scripts/ci-install-chrome.sh"
  "scripts/ci-install-typst.sh"
)

version() {
  local f
  for f in "${image_files[@]}"; do
    if [ ! -f "${root}/${f}" ]; then
      echo "in-test-image: ${f} is missing, so the image cannot be built" >&2
      exit 1
    fi
    echo "$f"
    cat "${root}/${f}"
  done | sha_of | cut -c1-16
}

ver="$(version)"
tag="camerata-test-image:${ver}"
if [ "$mode" = tag ]; then
  echo "$tag"
  exit 0
fi

# The base image must be pinned by a real digest. A tag alone (or the all-zero placeholder) is
# refused, and today's digest for the tag is printed so the pin can be set from it.
check_base_pin() {
  local from base
  from="$(grep -E '^FROM ' "${image_dir}/Dockerfile" | head -n 1)"
  base="${from#FROM }"
  base="${base%% *}"
  case "$base" in
    *@sha256:*)
      local digest="${base##*@sha256:}"
      if [ "${#digest}" -eq 64 ] && [ -z "${digest//[0-9a-f]/}" ] && [ -n "${digest//0/}" ]; then
        return 0
      fi
      ;;
  esac
  echo "in-test-image: the base image in ci/test-image/Dockerfile is not pinned by a digest: '${base}'." >&2
  local name="${base%%@*}"
  echo "in-test-image: '${name}' resolves today to:" >&2
  # The index digest (what the Dockerfile pins) and every platform manifest inside it, from one
  # registry call (a second one can be refused by the registry's pull rate limit).
  local listing
  listing="$(docker buildx imagetools inspect "$name" 2>&1 || true)"
  printf '%s\n' "$listing" | awk '
    /^Digest:/ && !seen { print "in-test-image:   index digest: " $2; seen = 1 }
    /^ *Name:/ { n = $2 }
    /^ *Platform:/ { print "in-test-image:   " $2 " manifest: " n }
    END { if (!seen) print "in-test-image:   the registry did not answer" }' >&2
  echo "in-test-image: check that the index lists a linux/arm64 manifest, then write the index digest as ${name}@sha256:<digest> in the Dockerfile." >&2
  exit 1
}

# The pinned base must list a linux/arm64 manifest: the digest is the index of the tag, and the
# image is built for arm64. The listing is printed so a reviewer can see what was pinned.
check_base_platform() {
  local from base listing
  from="$(grep -E '^FROM ' "${image_dir}/Dockerfile" | head -n 1)"
  base="${from#FROM }"
  base="${base%% *}"
  listing="$(docker buildx imagetools inspect "$base" 2>&1 || true)"
  printf '%s\n' "$listing" | awk '/^ *Platform:/ { print "in-test-image:   base platform: " $2 }'
  if ! printf '%s\n' "$listing" | grep -Eq '^ *Platform: +linux/arm64'; then
    echo "in-test-image: the base image ${base} lists no linux/arm64 manifest (or the registry did not answer); refusing to build." >&2
    exit 1
  fi
}

archive=""
if [ -n "${CAMERATA_TEST_IMAGE_ARCHIVE_DIR:-}" ]; then
  archive="${CAMERATA_TEST_IMAGE_ARCHIVE_DIR}/camerata-test-image-${ver}.tar"
fi

id_file=""
if [ -n "$archive" ]; then
  id_file="${archive}.id"
fi
image_id() {
  docker image inspect --format '{{.Id}}' "$tag"
}

# `id` with the archive and its recorded id and no image here: the id is known without a load.
if [ "$mode" = id ] && [ -n "$id_file" ] && [ -f "$archive" ] && [ -s "$id_file" ] \
  && ! docker image inspect "$tag" > /dev/null 2>&1; then
  cat "$id_file"
  exit 0
fi

if ! docker image inspect "$tag" > /dev/null 2>&1; then
  if [ -n "$archive" ] && [ -f "$archive" ]; then
    echo "in-test-image: loading ${tag} from ${archive}"
    docker load -i "$archive"
    if [ -s "$id_file" ]; then
      loaded_id="$(image_id)"
      if [ "$loaded_id" != "$(cat "$id_file")" ]; then
        echo "in-test-image: ${archive} holds image ${loaded_id}, but its recorded id is $(cat "$id_file"); refusing to use it." >&2
        exit 1
      fi
    fi
  elif [ -n "${CAMERATA_TEST_IMAGE_ID:-}" ]; then
    echo "in-test-image: ${tag} is not here and CAMERATA_TEST_IMAGE_ID (${CAMERATA_TEST_IMAGE_ID}) is set: the run's image comes from the archive, never from a build here (a build would be a different image)." >&2
    exit 1
  else
    check_base_pin
    check_base_platform
    ctx="$(mktemp -d)"
    trap 'rm -rf "$ctx"' EXIT
    for f in "${image_files[@]}"; do
      cp "${root}/${f}" "${ctx}/$(basename "$f")"
    done
    echo "in-test-image: building ${tag} for ${platform}"
    docker build --platform "$platform" --build-arg "IMAGE_VERSION=${ver}" \
      -t "$tag" -f "${ctx}/Dockerfile" "$ctx"
    if [ -n "$archive" ]; then
      mkdir -p "$(dirname "$archive")"
      docker save -o "$archive" "$tag"
      image_id > "$id_file"
    fi
  fi
fi

# A job given the run's image id must hold that image, whichever way it got it.
if [ -n "${CAMERATA_TEST_IMAGE_ID:-}" ] && [ "$(image_id)" != "$CAMERATA_TEST_IMAGE_ID" ]; then
  echo "in-test-image: ${tag} here is image $(image_id), not the run's image ${CAMERATA_TEST_IMAGE_ID} (CAMERATA_TEST_IMAGE_ID); refusing to run in it." >&2
  exit 1
fi

# The marker the image carries must be the version it was built for.
marker="$(docker run --rm --platform "$platform" "$tag" printenv CAMERATA_TEST_IMAGE 2> /dev/null || true)"
if [ "$marker" != "$ver" ]; then
  echo "in-test-image: ${tag} carries the marker '${marker}', not its own version '${ver}'; refusing to run in it." >&2
  exit 1
fi
# The tools the click-through cleanup tests call must be there: pgrep and pkill come from procps,
# which the Dockerfile lists so the image always has them. A missing one fails here, by name, not
# inside a test.
for tool in pgrep pkill; do
  if ! docker run --rm --platform "$platform" "$tag" sh -c "command -v ${tool}" > /dev/null 2>&1; then
    echo "in-test-image: ${tag} has no ${tool} (procps); refusing to run in it." >&2
    exit 1
  fi
done
if [ "$mode" = image ]; then
  echo "in-test-image: ${tag} is ready"
  exit 0
fi
if [ "$mode" = id ]; then
  image_id
  exit 0
fi

# HOME is a folder of its own, never the temp folder: the server refuses to delete under a test's
# home as a real user location, and a HOME of /tmp swallowed every temp folder the tests make.
mkdir -p "${root}/target/test-image/home"
env_args=(
  -e HOME=/work/target/test-image/home
  -e CARGO_HOME=/work/target/test-image/cargo-home
  -e CARGO_TARGET_DIR=/work/target/test-image
)
for name in RUSTFLAGS CARGO_TERM_COLOR CI CAMERATA_CLICK_CPU_SLOWDOWN CAMERATA_VISUAL_CPU_SLOWDOWN \
  CAMERATA_VISUAL_APPROVE_STATES CAMERATA_VISUAL_APPROVE_FORCE CAMERATA_VISUAL_BASELINES \
  CAMERATA_VISUAL_SHARD CI_VISUAL_APPROVE CI_VISUAL_CHECK; do
  if [ -n "${!name:-}" ]; then
    env_args+=(-e "${name}=${!name}")
  fi
done

case "$mode" in
  clickthrough) cmd=(scripts/clickthrough.sh "$@") ;;
  visual) cmd=(scripts/visual-check.sh "$@") ;;
  run) cmd=("$@") ;;
esac

# -i always: without it stdin is closed, so `run bash` (a shell in the image) exits at once. -t only
# when stdin is a terminal: a CI step has none, and docker refuses -t without one.
# CAMERATA_STDIN_TTY=0|1 is for scripts/test-in-test-image.sh, which has no terminal to give.
tty_args=(-i)
if [ "${CAMERATA_STDIN_TTY:-}" = 1 ] || { [ -z "${CAMERATA_STDIN_TTY:-}" ] && [ -t 0 ]; }; then
  tty_args+=(-t)
fi

exec docker run --rm "${tty_args[@]}" --init --platform "$platform" --shm-size=1g \
  --user "$(id -u):$(id -g)" \
  -v "${root}:/work" -w /work \
  "${env_args[@]}" \
  "$tag" "${cmd[@]}"
