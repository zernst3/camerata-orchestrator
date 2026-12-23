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
# fails instead of hanging). A test still running after CI_SCRIPT_TEST_TIMEOUT_SECS (default 300;
# each test takes seconds) is a hang: the runner lists the processes it left running, stops its
# whole process group, reports it as timed out and goes on, so a hang names its test instead of
# running into the job's limit. The runner downloads nothing; what a test needs, it stubs.
#
# A job may take a part of the tests (main only; the integration branch runs them all in one job):
#   CI_SCRIPT_TEST_ONLY="a.sh b.sh"   run only these (file names in the folder)
#   CI_SCRIPT_TEST_SKIP="a.sh b.sh"   run every test except these
# Both at once, or a name that is not a test of the folder, fails: a typo must never turn a part
# into "everything" or into "nothing". scripts/test-script-tests-workflow.sh proves that the parts
# the workflow runs together are every test, each in exactly one job.
#
# Tested by scripts/test-ci-script-tests.sh. Kept to bash 3.2, the bash macOS ships.

set -u

dir="${1:-$(cd "$(dirname "$0")" && pwd)}"
if [ ! -d "$dir" ]; then
  echo "ci-script-tests: $dir is not a folder, so no script tests were run" >&2
  exit 1
fi

limit="${CI_SCRIPT_TEST_TIMEOUT_SECS:-300}"
case "$limit" in
  '' | *[!0-9]*)
    echo "ci-script-tests: CI_SCRIPT_TEST_TIMEOUT_SECS must be a whole number of seconds, not '$limit'" >&2
    exit 1
    ;;
esac

# Job control: each test runs in a process group of its own, so a hung test is stopped together
# with every process it started (a leftover child would hold the job's log pipe open).
set -m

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

only="${CI_SCRIPT_TEST_ONLY:-}"
skip="${CI_SCRIPT_TEST_SKIP:-}"
if [ -n "$only" ] && [ -n "$skip" ]; then
  echo "ci-script-tests: CI_SCRIPT_TEST_ONLY and CI_SCRIPT_TEST_SKIP are both set; use one" >&2
  exit 1
fi
if [ -n "$only$skip" ]; then
  names="$only$skip"
  for n in $names; do
    found=0
    for t in "${tests[@]}"; do
      [ "$(basename "$t")" = "$n" ] && found=1
    done
    if [ "$found" -eq 0 ]; then
      echo "ci-script-tests: $n is named in CI_SCRIPT_TEST_ONLY or CI_SCRIPT_TEST_SKIP but is not a test (test-*.sh) in $dir" >&2
      exit 1
    fi
  done
  selected=()
  for t in "${tests[@]}"; do
    name="$(basename "$t")"
    listed=0
    for n in $names; do
      [ "$n" = "$name" ] && listed=1
    done
    if [ -n "$only" ] && [ "$listed" -eq 1 ]; then
      selected+=("$t")
    elif [ -n "$skip" ] && [ "$listed" -eq 0 ]; then
      selected+=("$t")
    fi
  done
  tests=("${selected[@]+"${selected[@]}"}")
  if [ -n "$skip" ]; then
    echo "ci-script-tests: not run in this job (CI_SCRIPT_TEST_SKIP; another job runs them): $skip"
  else
    echo "ci-script-tests: only these run in this job (CI_SCRIPT_TEST_ONLY): $only"
  fi
  if [ "${#tests[@]}" -eq 0 ]; then
    echo "ci-script-tests: the selection leaves no test to run in $dir; refusing to report a run of none as green" >&2
    exit 1
  fi
fi

passed=0
failed=0
summary=()
for t in "${tests[@]}"; do
  name="$(basename "$t")"
  [ "$on_actions" -eq 1 ] && echo "::group::$name"
  echo "==> $name"
  bash "$t" < /dev/null &
  pid=$!
  elapsed=0
  timed_out=0
  while kill -0 "$pid" 2>/dev/null; do
    if [ "$elapsed" -ge "$limit" ]; then
      timed_out=1
      break
    fi
    sleep 1
    elapsed=$((elapsed + 1))
  done
  if [ "$timed_out" -eq 1 ]; then
    echo "ci-script-tests: $name is still running after ${limit}s; the processes it left running:"
    ps -axo pid=,ppid=,pgid=,etime=,command= | awk -v g="$pid" '$3 == g'
    kill -TERM -- "-$pid" 2>/dev/null
    sleep 2
    kill -KILL -- "-$pid" 2>/dev/null
  fi
  wait "$pid" 2>/dev/null
  status=$?
  [ "$on_actions" -eq 1 ] && echo "::endgroup::"
  if [ "$timed_out" -eq 1 ]; then
    failed=$((failed + 1))
    summary+=("FAIL $name (timed out after ${limit}s)")
    [ "$on_actions" -eq 1 ] && echo "::error title=Script test failed::$name timed out after ${limit}s"
  elif [ "$status" -eq 0 ]; then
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
