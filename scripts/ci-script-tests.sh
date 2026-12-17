#!/usr/bin/env bash
# Run the script tests, scripts/test-*.sh, that declare a runner, and fail if any one fails
# (#1022). The "Script tests" CI jobs (.github/workflows/script-tests.yml) run it on every pull
# request into feat/audit-report-export and main, one job per runner.
#
#   scripts/ci-script-tests.sh --runner linux|macos            # the tests next to this file
#   scripts/ci-script-tests.sh --runner linux|macos <folder>   # the tests in <folder> (its own test uses this)
#   scripts/ci-script-tests.sh --runner=linux|macos [<folder>] # the same, with the value joined by =
#
# Each test declares where it runs in a header line near its top: `# script-test-runner: linux`
# or `# script-test-runner: macos`. --runner picks the tests that declare that runner. A test
# with no declaration or an unknown one fails the run under either runner (a new test cannot
# silently run nowhere), and a runner that selects no tests fails while tests of the other kind
# exist.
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
# Tested by scripts/test-ci-script-tests.sh. Kept to bash 3.2, the bash macOS ships.

set -u

usage() {
  echo "usage: ci-script-tests.sh --runner linux|macos [<folder>] (or --runner=linux|macos)" >&2
  exit 1
}

runner=""
dir=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    --runner)
      [ "$#" -ge 2 ] || usage
      runner="$2"
      shift 2
      ;;
    --runner=*)
      runner="${1#--runner=}"
      shift
      ;;
    -*) usage ;;
    *)
      [ -z "$dir" ] || usage
      dir="$1"
      shift
      ;;
  esac
done
case "$runner" in
  linux | macos) ;;
  *)
    echo "ci-script-tests: --runner must be linux or macos, not '$runner'" >&2
    usage
    ;;
esac
dir="${dir:-$(cd "$(dirname "$0")" && pwd)}"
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

# The runner a test declares: the value of its first `# script-test-runner:` line in the top 30
# lines, trimmed. Empty when it declares none.
declared_runner() {
  head -n 30 "$1" | sed -n 's/^# script-test-runner:[[:space:]]*//p' | head -n 1 | sed 's/[[:space:]]*$//'
}

passed=0
failed=0
summary=()
selected=()
for t in "${tests[@]}"; do
  name="$(basename "$t")"
  kind="$(declared_runner "$t")"
  case "$kind" in
    linux | macos)
      [ "$kind" = "$runner" ] && selected+=("$t")
      ;;
    *)
      failed=$((failed + 1))
      if [ -z "$kind" ]; then
        reason="declares no runner: add a '# script-test-runner: linux' or '# script-test-runner: macos' header line"
      else
        reason="declares the unknown runner '$kind' (script-test-runner must be linux or macos)"
      fi
      echo "ci-script-tests: $name $reason" >&2
      summary+=("FAIL $name ($reason)")
      [ "$on_actions" -eq 1 ] && echo "::error title=Script test failed::$name $reason"
      ;;
  esac
done
if [ "${#selected[@]}" -eq 0 ]; then
  echo "ci-script-tests: no script tests declare the $runner runner in $dir; refusing to report a run of none as green" >&2
  exit 1
fi

for t in "${selected[@]}"; do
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
echo "Script tests ($runner runner) in $dir:"
for line in "${summary[@]}"; do
  echo "  $line"
done
echo "script tests: $passed passed, $failed failed"
[ "$failed" -eq 0 ]
