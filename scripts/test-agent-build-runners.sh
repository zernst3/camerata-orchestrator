#!/usr/bin/env bash
# script-test-runner: linux
# Shell test for the runner of each job in .github/workflows/agent-build.yml (#1269): the agent job
# runs the builder's Rust tests in the amd64 test image, so it runs on the x86 pool
# (ubuntu-24.04); the gate, publish and report jobs run no Rust tests and run on ubuntu-latest
# (x64, owner 2026-12-18), so no job of this workflow uses the arm64 pool any more.
# It reads the file only, starts nothing.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
wf="${here}/../.github/workflows/agent-build.yml"
failures=0
fail() { echo "FAIL: $1" >&2; failures=$((failures + 1)); }

# The runs-on value of the job named $1 (a top-level key two spaces in, under `jobs:`).
runner_of() {
  awk -v job="  $1:" '
    $0 == job { in_job = 1; next }
    in_job && /^  [a-z_-]+:$/ { in_job = 0 }
    in_job && /^    runs-on:/ { sub(/^    runs-on: */, ""); sub(/ *#.*$/, ""); print; exit }' "$wf"
}

[ "$(runner_of agent)" = "ubuntu-24.04" ] || fail "the agent job runs on '$(runner_of agent)', want ubuntu-24.04 (x86)"
for job in gate publish report; do
  [ "$(runner_of "$job")" = "ubuntu-latest" ] || fail "the $job job runs on '$(runner_of "$job")', want ubuntu-latest"
done
# No job may use a runner this test does not know: a new job must say where it runs.
[ "$(grep -c '^    runs-on:' "$wf")" -eq 4 ] || fail "the workflow does not have exactly four runs-on lines"

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "test-agent-build-runners: all checks passed"
