#!/usr/bin/env bash
# A stand-in for `cargo` in the UI check shard jobs (#1105, story 2).
#
# The click-through harness builds `camerata` and `camerata-server` once per test run, with
# `$CARGO build -p camerata -p camerata-server` (crates/ui/tests/clickthrough/support.rs, `binaries`).
# A shard job builds nothing: the build job built both once, and the shard restored them from the
# run's artifact. scripts/ui-shard-run.sh points CARGO at this script, so the harness's own build
# step becomes a check that the prebuilt binaries are where the tests look for them
# (<target folder>/debug). It answers nothing but `build`, and refuses, naming the file, when a
# binary is missing: a shard never falls back to compiling, and never runs with fewer binaries.
#
# Tested by scripts/test-ui-shard-run.sh (which also checks the harness still reads CARGO).
# Kept to bash 3.2 (macOS).
set -u

if [ "${1:-}" != build ]; then
  echo "ci-prebuilt-cargo: this shard job builds nothing, so it answers only 'cargo build' (asked: ${*:-nothing})" >&2
  exit 1
fi

root="$(cd "$(dirname "$0")/.." && pwd)"
dir="${CARGO_TARGET_DIR:-${root}/target}/debug"
for bin in camerata camerata-server; do
  if [ ! -x "${dir}/${bin}" ]; then
    echo "ci-prebuilt-cargo: ${dir}/${bin} is missing or not executable: the build job's artifact was not restored, so this shard has no server to start" >&2
    exit 1
  fi
done
echo "ci-prebuilt-cargo: camerata and camerata-server were built once by the build job; using them from ${dir}"
