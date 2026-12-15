#!/usr/bin/env bash
# Run one shard of the UI checks from prebuilt binaries, inside the test image (#1105, story 2).
#
#   scripts/ui-shard-run.sh clickthrough <shard> <of>   the click-throughs this shard's plan gives it
#   scripts/ui-shard-run.sh visual-approve              approve this visual shard's states (Linux set)
#   scripts/ui-shard-run.sh visual-check                check them, plus this shard's other visual tests
#
# Nothing is compiled here. The build jobs compiled the test binaries, the server and the liveview
# binary once, and the shard restored them (with the plan) under <target folder>: the test
# binaries at debug/deps, the other three at debug/, the plan and the name-to-path lists under
# ui-shards/. The target folder is CARGO_TARGET_DIR (target/test-image in the image). Each test
# binary runs from crates/ui as `cargo test` runs it, given its tests by exact name; the harness's
# own `cargo build` of the two server binaries is answered by scripts/ci-prebuilt-cargo.sh (CARGO),
# which checks they are there.
#
# Every binary runs even when an earlier one fails (the click-throughs' --no-fail-fast). Output goes
# to <target folder>/ui-shards/out-<family>/: one log per binary and ran.tsv, the "<binary><TAB>
# <test>" of every test that ran, which the verify job checks against the whole plan. The shard
# fails if a test failed or if a test it was given did not run (a name that matched nothing is a
# test that never ran, not a pass).
#
# The visual shards are told which states to take by CAMERATA_VISUAL_SHARD=<i>/<n> (the harness
# splits the gallery itself, visual.rs), which scripts/in-test-image.sh passes into the container.
#
# Tested by scripts/test-ui-shard-run.sh. Kept to bash 3.2 (macOS).
set -uo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
tdir="${CARGO_TARGET_DIR:-${root}/target}"
dir="${UI_SHARDS_DIR:-${tdir}/ui-shards}"
tool="${root}/scripts/ui-shards.sh"

die() {
  echo "ui-shard-run: $*" >&2
  exit 1
}
usage() {
  echo "usage: $0 clickthrough <shard> <of> | visual-approve | visual-check" >&2
  exit 2
}

whole() { # <what> <value>: a whole number of 1 or more
  case "$2" in
    '' | *[!0-9]*) die "$1 must be a whole number of 1 or more, got '$2'" ;;
  esac
  [ "$2" -ge 1 ] || die "$1 must be 1 or more, got '$2'"
}

# <family> <shard> <of> <extra libtest arguments...>: run the shard's tests of every binary the plan
# names, write the family's ran.tsv and fail unless every planned test ran and passed.
run_plan() {
  local family="$1" shard="$2" of="$3"
  shift 3
  local plan="${dir}/plan-${family}.tsv" bins="${dir}/binaries-${family}.tsv" out="${dir}/out-${family}"
  [ -s "$plan" ] || die "the plan ${plan} is missing or empty: the build job's artifact was not restored"
  [ -s "$bins" ] || die "the binary list ${bins} is missing or empty: the build job's artifact was not restored"
  [ "$shard" -le "$of" ] || die "shard ${shard} is not one of ${of}"
  rm -rf "$out"
  mkdir -p "$out"
  : > "${out}/ran.tsv"
  local mine="${out}/plan.tsv"
  awk -F'\t' -v s="$shard" '$1 == s' "$plan" > "$mine"
  local count
  count="$(wc -l < "$mine" | tr -d ' ')"
  if [ "$count" -eq 0 ]; then
    echo "ui-shard-run: shard ${shard} of ${of} has no tests in the ${family} plan (more shards than tests); nothing to run"
    return 0
  fi

  # An artifact zip drops the mode bits: the binaries are executable again before anything runs.
  local name path
  while IFS="$(printf '\t')" read -r name path; do
    [ -n "$name" ] && [ -f "${root}/${path}" ] && chmod +x "${root}/${path}"
  done < "$bins"
  local extra
  for extra in camerata camerata-server camerata-ui; do
    [ -f "${tdir}/debug/${extra}" ] && chmod +x "${tdir}/debug/${extra}"
  done

  echo "ui-shard-run: shard ${shard} of ${of}: ${count} ${family} tests"
  local status=0 binary names tests rc
  for binary in $(awk -F'\t' '{ print $2 }' "$mine" | sort -u); do
    path="$(awk -F'\t' -v b="$binary" '$1 == b { print $2; exit }' "$bins")"
    [ -n "$path" ] || { echo "ui-shard-run: the binary list names no '${binary}', which the plan uses" >&2; status=1; continue; }
    [ -x "${root}/${path}" ] || { echo "ui-shard-run: the test binary ${path} ('${binary}') is missing: the build job's artifact was not restored" >&2; status=1; continue; }
    names=()
    while IFS= read -r tests; do names+=("$tests"); done < <("$tool" tests-of "$shard" "$binary" "$mine")
    echo "ui-shard-run: ${binary}: ${#names[@]} tests"
    # Run from the package folder, as `cargo test` does; libtest's own order and threads as before.
    ( cd "${root}/crates/ui" && "${root}/${path}" --color never "$@" --exact "${names[@]}" ) 2>&1 | tee "${out}/${binary}.log"
    rc="${PIPESTATUS[0]}"
    "$tool" ran "$binary" < "${out}/${binary}.log" >> "${out}/ran.tsv"
    if [ "$rc" -ne 0 ]; then
      echo "ui-shard-run: ${binary} exited ${rc}" >&2
      status=1
    fi
  done
  # What this shard ran must be what its plan gave it, whether it passed or not.
  "$tool" verify "$mine" "${out}/ran.tsv" || status=1
  return "$status"
}

# CAMERATA_VISUAL_SHARD=<i>/<n>, whole numbers with 1 <= i <= n.
visual_shard() {
  local v="${CAMERATA_VISUAL_SHARD:-}"
  [ -n "$v" ] || die "CAMERATA_VISUAL_SHARD is not set: without it a shard would take the whole gallery"
  case "$v" in */*) ;; *) die "CAMERATA_VISUAL_SHARD must look like 2/3, got '${v}'" ;; esac
  VSHARD="${v%%/*}"
  VOF="${v#*/}"
  whole "the visual shard" "$VSHARD"
  whole "the number of visual shards" "$VOF"
  [ "$VSHARD" -le "$VOF" ] || die "visual shard ${VSHARD} is not one of ${VOF}"
}

prepare() {
  # The harness builds the two server binaries with $CARGO; here that is a check they are there.
  export CARGO="${root}/scripts/ci-prebuilt-cargo.sh"
  if [ -z "${CAMERATA_CHROME:-}" ] || [ ! -x "${CAMERATA_CHROME}" ]; then
    die "Google Chrome is not at: ${CAMERATA_CHROME:-(CAMERATA_CHROME is not set)}. The click-through and visual tests need it and never skip; the test image sets CAMERATA_CHROME"
  fi
}

[ "$#" -ge 1 ] || usage
mode="$1"
shift
case "$mode" in
  clickthrough)
    [ "$#" -eq 2 ] || usage
    whole "the shard number" "$1"
    whole "the number of shards" "$2"
    prepare
    run_plan clickthrough "$1" "$2"
    ;;
  visual-check)
    [ "$#" -eq 0 ] || usage
    visual_shard
    prepare
    # --nocapture: the visual shard prints its "visual-shard:" lines as it goes, and the states job
    # reads them from the log even when the test passes.
    run_plan visual "$VSHARD" "$VOF" --nocapture
    ;;
  visual-approve)
    [ "$#" -eq 0 ] || usage
    visual_shard
    prepare
    bins="${dir}/binaries-visual.tsv"
    [ -s "$bins" ] || die "the binary list ${bins} is missing or empty: the build job's artifact was not restored"
    path="$(awk -F'\t' '$1 == "visual" { print $2; exit }' "$bins")"
    [ -n "$path" ] && [ -f "${root}/${path}" ] || die "the visual test binary is missing: the build job's artifact was not restored"
    chmod +x "${root}/${path}"
    [ -f "${tdir}/debug/camerata-ui" ] && chmod +x "${tdir}/debug/camerata-ui"
    mkdir -p "${dir}/out-visual"
    # visual_approve is #[ignore]d (it rewrites baselines); scripts/visual-approve.sh asks for it the
    # same way, with an empty state list (every state of this shard).
    ( cd "${root}/crates/ui" && CAMERATA_VISUAL_APPROVE_STATES="" "${root}/${path}" --color never --ignored --exact visual_approve --nocapture ) 2>&1 | tee "${dir}/out-visual/visual-approve.log"
    exit "${PIPESTATUS[0]}"
    ;;
  *) usage ;;
esac
