#!/usr/bin/env bash
# Run every script test, scripts/test-*.sh, and fail if any one fails (#1022). The "Script tests"
# CI job (.github/workflows/script-tests.yml) runs it on every pull request into
# feat/audit-report-export and main.
#
#   scripts/ci-script-tests.sh            # every test-*.sh next to this file
#   scripts/ci-script-tests.sh <folder>   # every test-*.sh in <folder> (its own test uses this)
#
# The tests are found by the glob, so a new scripts/test-*.sh runs with no workflow edit. A glob
# that finds none fails: an empty run must never read as green. Every test runs, even after one
# fails, so a red run names every failure at once. Each test starts with bash (a test file
# without the executable bit still runs) and with stdin closed (a test that reads a terminal
# fails instead of hanging). The runner downloads nothing; what a test needs, it stubs.
#
# Tested by scripts/test-ci-script-tests.sh. Kept to bash 3.2, the bash macOS ships.

set -u

dir="${1:-$(cd "$(dirname "$0")" && pwd)}"
if [ ! -d "$dir" ]; then
  echo "ci-script-tests: $dir is not a folder, so no script tests were run" >&2
  exit 1
fi

on_actions=0
[ "${GITHUB_ACTIONS:-}" = "true" ] && on_actions=1

tests=()
for t in "$dir"/test-*.sh; do
  [ -f "$t" ] && tests+=("$t")
done
if [ "${#tests[@]}" -eq 0 ]; then
  echo "ci-script-tests: no script tests (test-*.sh) found in $dir; refusing to report a run of none as green" >&2
  exit 1
fi

passed=0
failed=0
summary=()
for t in "${tests[@]}"; do
  name="$(basename "$t")"
  [ "$on_actions" -eq 1 ] && echo "::group::$name"
  echo "==> $name"
  bash "$t" < /dev/null
  status=$?
  [ "$on_actions" -eq 1 ] && echo "::endgroup::"
  if [ "$status" -eq 0 ]; then
    passed=$((passed + 1))
    summary+=("PASS $name")
  else
    failed=$((failed + 1))
    summary+=("FAIL $name (exit $status)")
    [ "$on_actions" -eq 1 ] && echo "::error title=Script test failed::$name exited $status"
  fi
done

echo
echo "Script tests in $dir:"
for line in "${summary[@]}"; do
  echo "  $line"
done
echo "script tests: $passed passed, $failed failed"
[ "$failed" -eq 0 ]
