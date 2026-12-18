#!/usr/bin/env bash
# Shell test for scripts/in-test-image.sh (#1105). `docker` is stubbed on PATH and the script is
# copied into a temp repo, so no image is built and nothing leaves the machine. It proves:
#   - the image tag is the hash of every file the image is built from (one byte changes the tag);
#   - a missing image is built for linux/arm64 with the version passed in, an image that is there
#     is not built again, and a cached archive is loaded instead of a build (and saved after one);
#   - the image's own marker must equal the version it was built for, or the script fails;
#   - a base image that is not pinned by a real digest is refused, with the digest the tag
#     resolves to today printed for review;
#   - the click-throughs and the visual check run in the container with the repo mounted, a
#     separate target folder, the host user, and the pass-through of the runner's flags.
#
#   scripts/test-in-test-image.sh
#
# Leaves nothing behind. Kept to bash 3.2 (macOS).
set -u
SRC="$(cd "$(dirname "$0")" && pwd)"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
failures=0
# The scenarios up to 8 are the arm64 ones, whatever machine runs this; section 9 sets its own.
export CAMERATA_TEST_IMAGE_HOST_ARCH=aarch64
scenario=""
fail() {
  echo "FAIL [$scenario]: $1" >&2
  echo "--- output ---" >&2
  cat "$T/out" >&2
  echo "--- docker calls ---" >&2
  cat "$T/docker.log" >&2
  echo "--------------" >&2
  failures=$((failures + 1))
}

DIGEST="sha256:1111111111111111111111111111111111111111111111111111111111111111"
AMD_MANIFEST="sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
ARM_MANIFEST="sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
make_repo() {
  rm -rf "$T/repo"
  mkdir -p "$T/repo/scripts" "$T/repo/ci/test-image" "$T/bin"
  cp "$SRC/in-test-image.sh" "$T/repo/scripts/"
  printf '# base-manifest linux/amd64 %s\n# base-manifest linux/arm64 %s\nFROM ubuntu:24.04@%s\nARG IMAGE_VERSION\nENV CAMERATA_TEST_IMAGE=$IMAGE_VERSION\n' "$AMD_MANIFEST" "$ARM_MANIFEST" "$DIGEST" > "$T/repo/ci/test-image/Dockerfile"
  echo wrapper > "$T/repo/ci/test-image/chrome-in-image"
  echo 'channel = "1.95.0"' > "$T/repo/rust-toolchain.toml"
  for f in ci-apt-deps.sh ci-install-chrome.sh ci-install-typst.sh; do echo "# $f" > "$T/repo/scripts/$f"; done
}

# The stub docker. State: $T/images (one tag per line), $T/docker.log (every call).
cat > "$T/docker" <<'STUB'
#!/usr/bin/env bash
echo "$*" >> "$STUB_DOCKER_LOG"
case "$1" in
  image)
    # docker image inspect <tag>
    grep -qx "$3" "$STUB_IMAGES" 2>/dev/null && exit 0
    exit 1
    ;;
  build | buildx)
    for a in "$@"; do tag=""; done
    prev=""
    for a in "$@"; do
      if [ "$prev" = "-t" ] || [ "$prev" = "--tag" ]; then echo "$a" >> "$STUB_IMAGES"; fi
      prev="$a"
    done
    if [ "${2:-}" = imagetools ]; then
      echo "Name:      docker.io/library/ubuntu:24.04"
      echo "MediaType: application/vnd.oci.image.index.v1+json"
      echo "Digest:    sha256:2222222222222222222222222222222222222222222222222222222222222222"
      echo "Manifests:"
      echo "  Name:      docker.io/library/ubuntu:24.04@${STUB_AMD_MANIFEST:-sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa}"
      echo "  Platform:  linux/amd64"
      if [ -z "${STUB_NO_ARM:-}" ]; then
        echo "  Name:      docker.io/library/ubuntu:24.04@${STUB_ARM_MANIFEST:-sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb}"
        echo "  Platform:  linux/arm64/v8"
      else
        echo "  Name:      docker.io/library/ubuntu:24.04@sha256:3333"
        echo "  Platform:  linux/riscv64"
      fi
    fi
    exit 0
    ;;
  load) echo "Loaded image" ; sed -n 's/^/loaded /p' /dev/null; echo "$STUB_ARCHIVE_TAG" >> "$STUB_IMAGES"; exit 0 ;;
  save) : > "$3"; exit 0 ;;
  run)
    # The marker check: docker run --rm <tag> printenv CAMERATA_TEST_IMAGE
    case " $* " in
      *"command -v"*)
        # The tools check: the stub image lacks the tool named in STUB_MISSING_TOOL.
        case " $* " in *"command -v ${STUB_MISSING_TOOL:-no-such-tool}"*) echo "${STUB_MISSING_TOOL}"; exit 1 ;; esac
        exit 0
        ;;
      *" printenv CAMERATA_TEST_IMAGE"*)
        echo "${STUB_MARKER:-$(cat "$STUB_EXPECTED_VERSION" 2>/dev/null)}"
        exit 0
        ;;
    esac
    exit "${STUB_RUN_EXIT:-0}"
    ;;
esac
exit 0
STUB
chmod +x "$T/docker"

# run <scenario> <args...>   (environment for the stub is set by the caller)
run() {
  scenario="$1"; shift
  : > "$T/docker.log"
  mkdir -p "$T/bin"
  cp "$T/docker" "$T/bin/docker"
  STUB_DOCKER_LOG="$T/docker.log" STUB_IMAGES="$T/images" PATH="$T/bin:$PATH" \
    bash "$T/repo/scripts/in-test-image.sh" "$@" > "$T/out" 2>&1
  status=$?
}

tag_of_repo() {
  # The script prints the tag it uses for `tag`.
  : > "$T/docker.log"
  PATH="$T/bin:$PATH" bash "$T/repo/scripts/in-test-image.sh" tag 2> /dev/null
}

# 1. The tag is a hash of the image's files: the same files give the same tag, one byte more does not.
make_repo; mkdir -p "$T/bin"; cp "$T/docker" "$T/bin/docker"
tag1="$(tag_of_repo)"; tag2="$(tag_of_repo)"
scenario="tag-is-stable"
[ -n "$tag1" ] || fail "no tag printed"
[ "$tag1" = "$tag2" ] || fail "the tag changed with no change to the files: $tag1 vs $tag2"
for f in ci/test-image/Dockerfile ci/test-image/chrome-in-image rust-toolchain.toml scripts/ci-apt-deps.sh scripts/ci-install-chrome.sh scripts/ci-install-typst.sh; do
  echo "x" >> "$T/repo/$f"
  scenario="tag-changes-with-$f"
  tag3="$(tag_of_repo)"
  [ "$tag3" != "$tag1" ] || fail "the tag did not change when $f changed"
  make_repo; mkdir -p "$T/bin"; cp "$T/docker" "$T/bin/docker"
done

# 2. A missing image is built for arm64 with its version, checked against its marker, then used.
make_repo; : > "$T/images"
version="$(tag_of_repo | sed 's/^camerata-test-image://; s/-arm64$//; s/-amd64$//')"
echo "$version" > "$T/expected-version"
STUB_EXPECTED_VERSION="$T/expected-version" run builds-a-missing-image run echo hello
[ "$status" -eq 0 ] || fail "exit $status, want 0"
grep -q "^build .*--platform linux/arm64" "$T/docker.log" || fail "the image was not built for linux/arm64"
grep -q -- "--build-arg IMAGE_VERSION=$version" "$T/docker.log" || fail "the version was not passed as IMAGE_VERSION"
grep -q -- "-t camerata-test-image:$version-arm64" "$T/docker.log" || fail "the image was not tagged with its version"
grep -q "^run .*camerata-test-image:$version-arm64 echo hello" "$T/docker.log" || fail "the command did not run in the image"

# 3. An image that is there is not built again.
STUB_EXPECTED_VERSION="$T/expected-version" run does-not-rebuild run echo hello
[ "$status" -eq 0 ] || fail "exit $status, want 0"
grep -q "^build " "$T/docker.log" && fail "the image was built although it was there"

# 4. A marker that is not the image's version fails closed.
: > "$T/images"
STUB_MARKER="not-the-version" run refuses-a-wrong-marker run echo hello
[ "$status" -ne 0 ] || fail "exit 0 although the image's marker is not its version"
grep -q "marker" "$T/out" || fail "the failure does not mention the marker"
grep -q "^run .* echo hello" "$T/docker.log" && fail "the command ran in an image with the wrong marker"

# 4b. Tools the click-through cleanup tests use (pgrep, pkill: procps, listed so the image always
# has them) must be in the image, or the script fails closed naming the missing tool.
: > "$T/images"
STUB_MISSING_TOOL=pgrep STUB_EXPECTED_VERSION="$T/expected-version" run refuses-an-image-without-pgrep run echo hello
[ "$status" -ne 0 ] || fail "exit 0 although the image has no pgrep"
grep -q "pgrep" "$T/out" || fail "the failure does not name the missing tool"
grep -q "^run .* echo hello" "$T/docker.log" && fail "the command ran in an image without pgrep"
grep -q "command -v pgrep" "$T/docker.log" || fail "the image was not asked for pgrep"
: > "$T/images"
STUB_MISSING_TOOL=pkill STUB_EXPECTED_VERSION="$T/expected-version" run refuses-an-image-without-pkill run echo hello
[ "$status" -ne 0 ] || fail "exit 0 although the image has no pkill"
grep -q "command -v pkill" "$T/docker.log" || fail "the image was not asked for pkill"

# 5. A cached archive is loaded instead of building, and a build is saved to the archive folder.
: > "$T/images"; mkdir -p "$T/archives"
: > "$T/archives/camerata-test-image-$version-arm64.tar"
STUB_ARCHIVE_TAG="camerata-test-image:$version-arm64" STUB_EXPECTED_VERSION="$T/expected-version" \
  CAMERATA_TEST_IMAGE_ARCHIVE_DIR="$T/archives" run loads-a-cached-archive run echo hello
[ "$status" -eq 0 ] || fail "exit $status, want 0"
grep -q "^load" "$T/docker.log" || fail "the cached archive was not loaded"
grep -q "^build " "$T/docker.log" && fail "the image was built although an archive was cached"
rm -f "$T/archives/"*; : > "$T/images"
STUB_EXPECTED_VERSION="$T/expected-version" CAMERATA_TEST_IMAGE_ARCHIVE_DIR="$T/archives" run saves-a-built-image run echo hello
[ "$status" -eq 0 ] || fail "exit $status, want 0"
grep -q "^save" "$T/docker.log" || fail "the built image was not saved to the archive folder"

# 6. A base image that is not pinned by a real digest is refused, naming today's digest.
make_repo; mkdir -p "$T/bin"; cp "$T/docker" "$T/bin/docker"; : > "$T/images"
printf 'FROM ubuntu:24.04@sha256:%s\n' "$(printf '0%.0s' $(seq 1 64))" > "$T/repo/ci/test-image/Dockerfile"
run refuses-an-unpinned-base run echo hello
[ "$status" -ne 0 ] || fail "exit 0 with the placeholder digest"
grep -q "2222222222222222222222222222222222222222222222222222222222222222" "$T/out" || fail "today's digest is not printed for the pin"
grep -q "^build " "$T/docker.log" && fail "an image was built on an unpinned base"
printf 'FROM ubuntu:24.04\n' > "$T/repo/ci/test-image/Dockerfile"
run refuses-a-tag-only-base run echo hello
[ "$status" -ne 0 ] || fail "exit 0 with a base that has no digest"

# 6b. A pinned base whose index lists no linux/arm64 manifest is refused before any build.
make_repo; mkdir -p "$T/bin"; cp "$T/docker" "$T/bin/docker"; : > "$T/images"
STUB_NO_ARM=1 run refuses-a-base-without-arm64 run echo hello
[ "$status" -ne 0 ] || fail "exit 0 although the base image has no linux/arm64 manifest"
grep -q "linux/arm64" "$T/out" || fail "the failure does not name linux/arm64"
grep -q "^build " "$T/docker.log" && fail "an image was built on a base without linux/arm64"
run accepts-a-base-with-arm64 run echo hello
grep -q "^build " "$T/docker.log" || fail "no build although the base lists linux/arm64"

# 6c. A registry-prefixed base (Google's Docker Hub mirror) pinned by a real digest is accepted, and
# the same base without a digest is still refused.
make_repo; mkdir -p "$T/bin"; cp "$T/docker" "$T/bin/docker"; : > "$T/images"
printf '# base-manifest linux/amd64 %s\n# base-manifest linux/arm64 %s\nFROM mirror.gcr.io/library/ubuntu:24.04@%s\nARG IMAGE_VERSION\nENV CAMERATA_TEST_IMAGE=$IMAGE_VERSION\n' "$AMD_MANIFEST" "$ARM_MANIFEST" "$DIGEST" > "$T/repo/ci/test-image/Dockerfile"
run accepts-a-registry-prefixed-pinned-base run echo hello
grep -q "^build " "$T/docker.log" || fail "no build although the registry-prefixed base is pinned by a digest"
grep -q "imagetools inspect mirror.gcr.io/library/ubuntu:24.04@" "$T/docker.log" || fail "the platform check did not inspect the full registry-prefixed name"
make_repo; mkdir -p "$T/bin"; cp "$T/docker" "$T/bin/docker"; : > "$T/images"
printf 'FROM mirror.gcr.io/library/ubuntu:24.04\n' > "$T/repo/ci/test-image/Dockerfile"
run refuses-a-registry-prefixed-base-without-a-digest run echo hello
[ "$status" -ne 0 ] || fail "exit 0 with a registry-prefixed base that has no digest"
grep -q "^build " "$T/docker.log" && fail "an image was built on a registry-prefixed base without a digest"

# 7. The run: repo mounted, separate target folder, host user, arm64, marker, flags passed through.
make_repo; mkdir -p "$T/bin"; cp "$T/docker" "$T/bin/docker"; : > "$T/images"
version="$(tag_of_repo | sed 's/^camerata-test-image://; s/-arm64$//; s/-amd64$//')"; echo "$version" > "$T/expected-version"
RUSTFLAGS="-D warnings" CAMERATA_CLICK_CPU_SLOWDOWN=6 STUB_EXPECTED_VERSION="$T/expected-version" run clickthrough-mode clickthrough --no-fail-fast
runline="$(grep '^run ' "$T/docker.log" | grep -v printenv | tail -1)"
case "$runline" in *"--platform linux/arm64"*) ;; *) fail "the run is not linux/arm64: $runline" ;; esac
case "$runline" in *"-v $T/repo:/work"*) ;; *) fail "the repo is not mounted at /work: $runline" ;; esac
case "$runline" in *"-w /work"*) ;; *) fail "the working folder is not /work: $runline" ;; esac
case "$runline" in *"--user $(id -u):$(id -g)"*) ;; *) fail "the container does not run as the host user: $runline" ;; esac
case "$runline" in *"CARGO_TARGET_DIR=/work/target/test-image"*) ;; *) fail "the container does not use its own target folder: $runline" ;; esac
# The container's home must not be, or contain, the temp folder: the server refuses to delete under
# a test's own home as "a real user location" (#1105: HOME=/tmp made three click-throughs fail).
case "$runline" in *"-e HOME=/work/target/test-image/home"*) ;; *) fail "HOME is not a folder of its own under target/test-image: $runline" ;; esac
case "$runline" in *"-e HOME=/tmp "*) fail "HOME is the temp folder: $runline" ;; esac
[ -d "$T/repo/target/test-image/home" ] || fail "the home folder was not created before the run"
case "$runline" in *"RUSTFLAGS=-D warnings"*) ;; *) fail "RUSTFLAGS was not passed through: $runline" ;; esac
case "$runline" in *"CAMERATA_CLICK_CPU_SLOWDOWN=6"*) ;; *) fail "the click-through slowdown was not passed through: $runline" ;; esac
case "$runline" in *"scripts/clickthrough.sh --no-fail-fast"*) ;; *) fail "clickthrough did not run scripts/clickthrough.sh with its arguments: $runline" ;; esac
STUB_EXPECTED_VERSION="$T/expected-version" run visual-mode visual
runline="$(grep '^run ' "$T/docker.log" | grep -v printenv | tail -1)"
case "$runline" in *"scripts/visual-check.sh"*) ;; *) fail "visual did not run scripts/visual-check.sh: $runline" ;; esac

# 7b. A shell in the image (`run bash`) needs stdin open: -i always, and -t only when stdin is a
# terminal (a CI step has none, and docker refuses -t without one).
CAMERATA_STDIN_TTY=0 STUB_EXPECTED_VERSION="$T/expected-version" run no-tty run bash -c true
runline="$(grep '^run ' "$T/docker.log" | grep -v printenv | tail -1)"
case "$runline" in *" -i "*) ;; *) fail "no -i without a terminal, so a shell in the image would exit at once: $runline" ;; esac
case "$runline" in *" -t "*) fail "-t without a terminal: $runline" ;; esac
CAMERATA_STDIN_TTY=1 STUB_EXPECTED_VERSION="$T/expected-version" run with-tty run bash
runline="$(grep '^run ' "$T/docker.log" | grep -v printenv | tail -1)"
case "$runline" in *" -i "*) ;; *) fail "no -i with a terminal: $runline" ;; esac
case "$runline" in *" -t "*) ;; *) fail "no -t with a terminal: $runline" ;; esac

# 8. Unknown modes and no arguments are usage errors.
run no-arguments
[ "$status" -eq 2 ] || fail "exit $status with no arguments, want 2"
run unknown-mode frobnicate
[ "$status" -eq 2 ] || fail "exit $status for an unknown mode, want 2"

# 9. The runner's own architecture (CAMERATA_TEST_IMAGE_HOST_ARCH stands in for `uname -m`; #1269).
X86_LINE="Click-throughs and visual checks run only on arm64. CI's UI checks run (ui-checks.yml) checks them for this PR."
fresh_repo() {
  make_repo; mkdir -p "$T/bin"; cp "$T/docker" "$T/bin/docker"; : > "$T/images"
  # The marker the stub image reports: the version, without the arch the tag may end in.
  CAMERATA_TEST_IMAGE_HOST_ARCH=aarch64 tag_of_repo | sed 's/^camerata-test-image://; s/-arm64$//' > "$T/expected-version"
}
export STUB_EXPECTED_VERSION="$T/expected-version"

# 9a. an_amd64_runner_uses_the_amd64_digest: the build is for linux/amd64, and it is the amd64
# manifest in the index that is checked against the amd64 pin (the arm64 one is not looked at).
fresh_repo
CAMERATA_TEST_IMAGE_HOST_ARCH=x86_64 STUB_ARM_MANIFEST="sha256:cccc" run an_amd64_runner_uses_the_amd64_digest run echo hello
[ "$status" -eq 0 ] || fail "exit $status, want 0 (an arm64 manifest that differs from its pin must not matter on x86)"
grep -q "^build .*--platform linux/amd64" "$T/docker.log" || fail "the image was not built for linux/amd64"
grep -q "linux/arm64" "$T/docker.log" && fail "an arm64 platform was used on an amd64 runner"
grep -q "base platform: linux/amd64 ${AMD_MANIFEST}" "$T/out" || fail "the amd64 manifest digest is not printed"
fresh_repo
CAMERATA_TEST_IMAGE_HOST_ARCH=x86_64 STUB_AMD_MANIFEST="sha256:dddd" run an_amd64_digest_mismatch_is_refused run echo hello
[ "$status" -ne 0 ] || fail "exit 0 although the amd64 manifest is not the pinned one"
grep -q "linux/amd64" "$T/out" || fail "the refusal does not name linux/amd64"
grep -q "sha256:dddd" "$T/out" || fail "the refusal does not show the digest the registry gave"
grep -q "^build " "$T/docker.log" && fail "an image was built on a base whose amd64 digest changed"
fresh_repo
CAMERATA_TEST_IMAGE_HOST_ARCH=aarch64 STUB_AMD_MANIFEST="sha256:dddd" run an_arm64_runner_uses_the_arm64_digest run echo hello
[ "$status" -eq 0 ] || fail "exit $status, want 0 (an amd64 manifest that differs from its pin must not matter on arm64)"
grep -q "^build .*--platform linux/arm64" "$T/docker.log" || fail "the image was not built for linux/arm64"
fresh_repo
grep -v 'base-manifest linux/amd64' "$T/repo/ci/test-image/Dockerfile" > "$T/df" && cp "$T/df" "$T/repo/ci/test-image/Dockerfile"
CAMERATA_TEST_IMAGE_HOST_ARCH=x86_64 run a_missing_amd64_pin_is_refused run echo hello
[ "$status" -ne 0 ] || fail "exit 0 although the Dockerfile pins no amd64 manifest"
grep -q "linux/amd64" "$T/out" || fail "the refusal does not name linux/amd64"

# 9b. an_unknown_arch_is_refused, before any docker call that builds or runs.
fresh_repo
CAMERATA_TEST_IMAGE_HOST_ARCH=riscv64 run an_unknown_arch_is_refused run echo hello
[ "$status" -ne 0 ] || fail "exit 0 on an unknown architecture"
grep -q "riscv64" "$T/out" || fail "the refusal does not name the architecture"
grep -q "amd64" "$T/out" && grep -q "arm64" "$T/out" || fail "the refusal does not say which architectures are supported"
grep -q "^build \|^run " "$T/docker.log" && fail "docker built or ran on an unknown architecture"

# 9c. clickthrough_on_x86_refuses_with_the_line, and visual_on_x86_refuses_with_the_line: a
# non-zero exit, the exact line, no docker call that builds or runs, no silent skip.
for m in clickthrough visual; do
  fresh_repo
  CAMERATA_TEST_IMAGE_HOST_ARCH=x86_64 run "${m}_on_x86_refuses_with_the_line" "$m"
  [ "$status" -ne 0 ] || fail "exit 0: $m on x86 was skipped, not refused"
  grep -qxF "in-test-image: ${X86_LINE}" "$T/out" || fail "$m on x86 did not print the exact line"
  grep -q "^build \|^run " "$T/docker.log" && fail "docker built or ran for $m on x86"
done
fresh_repo
CAMERATA_TEST_IMAGE_HOST_ARCH=amd64 run clickthrough_on_amd64_uname_refuses clickthrough
[ "$status" -ne 0 ] || fail "exit 0: clickthrough on an amd64 host was not refused"
fresh_repo
CAMERATA_TEST_IMAGE_HOST_ARCH=aarch64 run clickthrough_on_arm64_is_not_refused run echo hello
grep -qF "$X86_LINE" "$T/out" && fail "the x86 refusal was printed on an arm64 runner"
CAMERATA_TEST_IMAGE_HOST_ARCH=x86_64 run run_on_x86_is_allowed run echo hello
[ "$status" -eq 0 ] || fail "run on x86 exit $status, want 0"
grep -qF "$X86_LINE" "$T/out" && fail "the x86 refusal was printed for run"

# 9d. the_cache_key_includes_the_arch: the tag (the CI cache key reads it) and the archive file
# carry the arch, so an arm64 and an amd64 image never share a key or a file.
fresh_repo
tag_arm="$(CAMERATA_TEST_IMAGE_HOST_ARCH=aarch64 tag_of_repo)"
tag_x86="$(CAMERATA_TEST_IMAGE_HOST_ARCH=x86_64 tag_of_repo)"
scenario="the_cache_key_includes_the_arch"
[ "$tag_arm" != "$tag_x86" ] || fail "the tag is the same on both architectures: $tag_arm"
case "$tag_arm" in *arm64*) ;; *) fail "the arm64 tag does not carry arm64: $tag_arm" ;; esac
case "$tag_x86" in *amd64*) ;; *) fail "the amd64 tag does not carry amd64: $tag_x86" ;; esac
fresh_repo; mkdir -p "$T/archives"; rm -f "$T/archives/"*
CAMERATA_TEST_IMAGE_HOST_ARCH=x86_64 CAMERATA_TEST_IMAGE_ARCHIVE_DIR="$T/archives" run the_archive_name_includes_the_arch run echo hello
ls "$T/archives" | grep -q "amd64" || fail "the saved archive name has no arch: $(ls "$T/archives")"
: > "$T/images"; rm -f "$T/archives/"*; : > "$T/archives/camerata-test-image-$(tag_of_repo | sed 's/^camerata-test-image://; s/-arm64$//; s/-amd64$//').tar"
CAMERATA_TEST_IMAGE_HOST_ARCH=x86_64 CAMERATA_TEST_IMAGE_ARCHIVE_DIR="$T/archives" run an_archive_of_another_arch_is_not_loaded run echo hello
grep -q "^load" "$T/docker.log" && fail "an archive of another arch was loaded"

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "test-in-test-image: all scenarios passed"
