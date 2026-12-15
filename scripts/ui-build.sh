#!/usr/bin/env bash
# Build once what the UI check shards run, and stage it for them (#1105, story 2). Runs inside the
# test image (scripts/in-test-image.sh run scripts/ui-build.sh ...), in a build job.
#
#   scripts/ui-build.sh server                   camerata and camerata-server
#   scripts/ui-build.sh clickthrough <shards>    the click-through test binaries, the liveview binary,
#                                                and the plan for <shards> shards
#   scripts/ui-build.sh visual <shards>          the visual test binary, the liveview binary of the
#                                                visual feature set and the plan
#
# The shard jobs build nothing: they restore what a stage folder holds. A stage folder
# (<target folder>/stage-<family>) has the layout the shards restore into <target folder>:
#
#   debug/camerata, debug/camerata-server        the server stage
#   debug/camerata-ui                            the liveview binary (a test starts it: its path is
#                                                baked into the test binaries as CARGO_BIN_EXE_camerata-ui)
#   debug/deps/<test binary>-<hash>              the test binaries, where cargo put them
#   ui-shards/{binaries,list,plan}-<family>.tsv  name to path, every test and the shard of each
#
# The click-through and visual families are built with different feature sets, so each has its own
# `camerata-ui`; a shard restores only its own family. The test binaries are found from cargo's own
# "Executable" lines, never by globbing the folder (which can hold stale ones). Every test binary
# is asked for its tests (`--list`), the plan deals them out (scripts/ui-shards.sh plan) and the
# plan is proved to cover the list before anything is uploaded. A test file with no built binary, a
# build with no test binary and a visual binary without its splitter test are failures: each would
# leave tests in no shard.
#
# Tested by scripts/test-ui-build.sh. Kept to bash 3.2 (macOS).
set -uo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root" || exit 1
tdir="${CARGO_TARGET_DIR:-${root}/target}"
tool="${root}/scripts/ui-shards.sh"
splitter=visual_regression_matches_baselines

die() {
  echo "ui-build: $*" >&2
  exit 1
}
usage() {
  echo "usage: $0 server | clickthrough <shards> | visual <shards>" >&2
  exit 2
}

# <source> <destination>: a hard link where the files share a disk (no copy, no extra space).
stage_file() {
  mkdir -p "$(dirname "$2")"
  ln -f "$1" "$2" 2> /dev/null || cp -f "$1" "$2" || die "could not stage $1"
}

# Every path (relative to the repo) in `cargo ... --no-run` output on stdin: " Executable
# tests/x.rs (target/test-image/debug/deps/x-0123456789abcdef)".
executables() {
  sed -n 's/^ *Executable .* (\(.*\))$/\1/p'
}

# <family> <shards> <cargo test arguments...>
build_tests() {
  local family="$1" shards="$2"
  shift 2
  case "$shards" in '' | *[!0-9]*) die "the shard count must be a whole number of 1 or more, got '${shards}'" ;; esac
  [ "$shards" -ge 1 ] || die "the shard count must be 1 or more, got '${shards}'"

  local out="${tdir}/ui-shards" stage="${tdir}/stage-${family}" log
  rm -rf "$stage" "${out}/binaries-${family}.tsv" "${out}/list-${family}.tsv" "${out}/plan-${family}.tsv"
  mkdir -p "$out" "${stage}/ui-shards"
  log="$(mktemp)"
  # --color never: the "Executable" lines are read from this output. cargo's own output still
  # reaches the job log.
  cargo test --locked -p camerata-ui "$@" --no-run --color never 2>&1 | tee "$log"
  [ "${PIPESTATUS[0]}" -eq 0 ] || { rm -f "$log"; die "the ${family} test build failed"; }

  : > "${out}/binaries-${family}.tsv"
  local path name count=0
  while IFS= read -r path; do
    [ -f "$path" ] || { rm -f "$log"; die "cargo names the test binary ${path}, which is not there"; }
    name="$(basename "$path" | sed 's/-[0-9a-f]\{16\}$//')"
    printf '%s\t%s\n' "$name" "$path" >> "${out}/binaries-${family}.tsv"
    count=$((count + 1))
  done < <(executables < "$log")
  rm -f "$log"
  [ "$count" -ge 1 ] || die "cargo built no ${family} test binary (no 'Executable' line in its output)"

  # A test file that no binary was built from would be in no shard.
  if [ "$family" = clickthrough ]; then
    local file base
    for file in crates/ui/tests/clickthrough*.rs; do
      base="$(basename "$file" .rs)"
      awk -F'\t' -v b="$base" '$1 == b { found = 1 } END { exit !found }' "${out}/binaries-${family}.tsv" ||
        die "${file} has no built test binary '${base}': its tests would be in no shard"
    done
  fi

  : > "${out}/list-${family}.tsv"
  while IFS="$(printf '\t')" read -r name path; do
    "$tool" list "$name" "$path" >> "${out}/list-${family}.tsv" || die "could not list the tests of ${name}"
  done < "${out}/binaries-${family}.tsv"
  [ -s "${out}/list-${family}.tsv" ] || die "the ${family} test binaries hold no test"

  local replicate
  replicate=()
  if [ "$family" = visual ]; then
    # The visual check's one big test splits the gallery itself (CAMERATA_VISUAL_SHARD), so it runs
    # in every shard; a binary without it would check nothing in any shard.
    grep -Fq "$(printf 'visual\t%s' "$splitter")" "${out}/list-${family}.tsv" ||
      die "the visual test binary lacks ${splitter}: every shard would check no state"
    replicate=(-e "$splitter")
  fi
  "$tool" plan "$shards" "${out}/list-${family}.tsv" ${replicate[@]+"${replicate[@]}"} > "${out}/plan-${family}.tsv" || die "could not plan the ${family} shards"
  "$tool" cover "$shards" "${out}/list-${family}.tsv" "${out}/plan-${family}.tsv" ${replicate[@]+"${replicate[@]}"} || die "the ${family} plan does not cover its tests"

  # The stage: the test binaries, the liveview binary and the plan.
  local rel="${tdir#"${root}"/}"
  while IFS="$(printf '\t')" read -r name path; do
    case "$path" in
      "${rel}"/debug/*) ;;
      *) die "the test binary ${path} is not under ${rel}/debug, where the shards restore it" ;;
    esac
    stage_file "$path" "${stage}/${path#"${rel}"/}"
  done < "${out}/binaries-${family}.tsv"
  [ -f "${tdir}/debug/camerata-ui" ] || die "${tdir}/debug/camerata-ui was not built: the tests start it"
  stage_file "${tdir}/debug/camerata-ui" "${stage}/debug/camerata-ui"
  for kind in binaries list plan; do
    stage_file "${out}/${kind}-${family}.tsv" "${stage}/ui-shards/${kind}-${family}.tsv"
  done
  echo "ui-build: ${family}: ${count} test binaries, $(wc -l < "${out}/list-${family}.tsv" | tr -d ' ') tests, planned over ${shards} shards, staged in ${stage}"
}

build_server() {
  local stage="${tdir}/stage-server"
  rm -rf "$stage"
  cargo build --locked -p camerata -p camerata-server || die "the server build failed"
  local bin
  for bin in camerata camerata-server; do
    [ -f "${tdir}/debug/${bin}" ] || die "${tdir}/debug/${bin} was not built: the tests start it"
    stage_file "${tdir}/debug/${bin}" "${stage}/debug/${bin}"
  done
  echo "ui-build: server: camerata and camerata-server staged in ${stage}"
}

[ "$#" -ge 1 ] || usage
family="$1"
shift
case "$family" in
  server)
    [ "$#" -eq 0 ] || usage
    build_server
    ;;
  clickthrough)
    [ "$#" -eq 1 ] || usage
    build_tests clickthrough "$1" --features liveview-review --test 'clickthrough*'
    ;;
  visual)
    [ "$#" -eq 1 ] || usage
    build_tests visual "$1" --features visual-baselines --test visual
    ;;
  *) usage ;;
esac
