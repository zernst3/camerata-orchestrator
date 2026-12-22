#!/usr/bin/env bash
# Shell test for scripts/ci-script-tests.sh (#1022), the runner behind the "Script tests" CI job.
# Each case builds a throwaway folder of stand-in script tests and points the runner at it, so
# the real scripts/test-*.sh are never run from here (and this test does not run itself).
#
#   scripts/test-ci-script-tests.sh             # tests scripts/ci-script-tests.sh
#   scripts/test-ci-script-tests.sh <runner>    # tests another copy (e.g. an older one)
#
# Leaves nothing behind: the temp folder is removed on exit.
set -u
# The job that runs this test sets CI_SCRIPT_TEST_SKIP (or _ONLY) for its own runner; the runners started
# here must not inherit it (they ran no test at all when they did, on the first run of the workflow).
unset CI_SCRIPT_TEST_ONLY CI_SCRIPT_TEST_SKIP CI_SCRIPT_TEST_TIMEOUT_SECS
RUNNER="${1:-$(cd "$(dirname "$0")" && pwd)/ci-script-tests.sh}"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
failures=0
fail() {
  echo "FAIL [$scenario]: $1" >&2
  echo "--- output ---" >&2
  cat "$T/out" >&2 2>/dev/null
  echo "--------------" >&2
  failures=$((failures + 1))
}

# stand <dir> <file name> <exit status>: a stand-in test that records that it ran, then exits.
stand() {
  printf '#!/usr/bin/env bash\necho "ran %s" >> "%s/ran"\necho "output of %s"\nexit %s\n' \
    "$2" "$1" "$2" "$3" > "$1/$2"
  chmod +x "$1/$2"
}

# run <scenario> <dir> [env assignments...]: the runner against <dir>, stdin closed.
run() {
  scenario="$1"
  local dir="$2"
  shift 2
  rm -f "$dir/ran"
  env "$@" bash "$RUNNER" "$dir" > "$T/out" 2>&1 < /dev/null
  status=$?
}
ran() { if [ -f "$1/ran" ]; then grep -cxF "ran $2" "$1/ran" || true; else echo 0; fi; }

# 1. A folder with no script tests fails: a glob that finds nothing must never read as green.
mkdir -p "$T/none"
echo 'exit 0' > "$T/none/helper.sh"
echo 'exit 0' > "$T/none/test-notes.txt"
run no-tests "$T/none" GITHUB_ACTIONS=
[ "$status" -ne 0 ] || fail "exit 0 when no scripts/test-*.sh exists"
grep -q "no script tests" "$T/out" || fail "the failure does not say no script tests were found"

# 2. A folder that does not exist fails.
run missing-folder "$T/does-not-exist" GITHUB_ACTIONS=
[ "$status" -ne 0 ] || fail "exit 0 for a folder that does not exist"

# 3. Every test passes: exit 0, each ran once, files outside the glob never ran.
mkdir -p "$T/green"
stand "$T/green" test-a.sh 0
stand "$T/green" test-b.sh 0
stand "$T/green" helper.sh 0
stand "$T/green" test-b.sh.orig 0
run all-pass "$T/green" GITHUB_ACTIONS=
[ "$status" -eq 0 ] || fail "exit $status with every test green, want 0"
[ "$(ran "$T/green" test-a.sh)" -eq 1 ] || fail "test-a.sh did not run exactly once"
[ "$(ran "$T/green" test-b.sh)" -eq 1 ] || fail "test-b.sh did not run exactly once"
[ "$(ran "$T/green" helper.sh)" -eq 0 ] || fail "helper.sh ran but is not a script test"
[ "$(ran "$T/green" test-b.sh.orig)" -eq 0 ] || fail "test-b.sh.orig ran but is not a script test"
grep -q "output of test-a.sh" "$T/out" || fail "the output of test-a.sh is not in the log"
grep -q "2 passed, 0 failed" "$T/out" || fail "the summary does not read 2 passed, 0 failed"

# 4. One test fails in the middle: every test still runs, the job fails and names the failure
#    with its exit status, and the passing ones are not reported as failed.
mkdir -p "$T/red"
stand "$T/red" test-a.sh 0
stand "$T/red" test-b.sh 3
stand "$T/red" test-c.sh 0
run one-fails "$T/red" GITHUB_ACTIONS=
[ "$status" -ne 0 ] || fail "exit 0 although test-b.sh failed"
for n in test-a.sh test-b.sh test-c.sh; do
  [ "$(ran "$T/red" "$n")" -eq 1 ] || fail "$n did not run exactly once (a failure must not stop the rest)"
done
grep -q "FAIL test-b.sh (exit 3)" "$T/out" || fail "the failure of test-b.sh and its exit status are not named"
grep -q "FAIL test-a.sh" "$T/out" && fail "test-a.sh is reported as failed"
grep -q "FAIL test-c.sh" "$T/out" && fail "test-c.sh is reported as failed"
grep -q "2 passed, 1 failed" "$T/out" || fail "the summary does not read 2 passed, 1 failed"

# 5. On GitHub Actions each test is a log group, and a failure is an error annotation.
run annotations "$T/red" GITHUB_ACTIONS=true
grep -q "^::group::test-a.sh" "$T/out" || fail "no log group for test-a.sh"
grep -q "^::error title=Script test failed::test-b.sh" "$T/out" || fail "no error annotation for test-b.sh"
grep -q "^::error.*test-a.sh" "$T/out" && fail "an error annotation for the passing test-a.sh"

# 6. A test file without the executable bit, a name with a space, and a test that reads stdin
#    all run: the runner starts each with bash and closes stdin, so nothing waits on a terminal.
mkdir -p "$T/odd"
stand "$T/odd" test-plain.sh 0
chmod -x "$T/odd/test-plain.sh"
stand "$T/odd" "test-sp ace.sh" 0
printf '#!/usr/bin/env bash\necho "ran test-stdin.sh" >> "%s/ran"\nread -r line || true\necho "read [${line:-}]" >> "%s/ran"\nexit 0\n' \
  "$T/odd" "$T/odd" > "$T/odd/test-stdin.sh"
scenario=odd-files
rm -f "$T/odd/ran"
echo "from the terminal" | GITHUB_ACTIONS= bash "$RUNNER" "$T/odd" > "$T/out" 2>&1
status=$?
[ "$status" -eq 0 ] || fail "exit $status, want 0"
[ "$(ran "$T/odd" test-plain.sh)" -eq 1 ] || fail "a test without the executable bit did not run"
[ "$(ran "$T/odd" "test-sp ace.sh")" -eq 1 ] || fail "a test with a space in its name did not run"
[ "$(ran "$T/odd" test-stdin.sh)" -eq 1 ] || fail "a test that reads stdin did not run"
grep -qxF "read []" "$T/odd/ran" 2>/dev/null || fail "a test read the runner's stdin (want it closed)"

# 7. A test that hangs is stopped at the time limit with every process it started, reported as
#    timed out with the processes it left running, and the tests after it still run.
mkdir -p "$T/hang"
printf '#!/usr/bin/env bash\necho "ran test-a-hang.sh" >> "%s/ran"\nsleep 300 &\necho "$!" > "%s/child"\nwait\n' \
  "$T/hang" "$T/hang" > "$T/hang/test-a-hang.sh"
stand "$T/hang" test-b-after.sh 0
run hang "$T/hang" GITHUB_ACTIONS=true CI_SCRIPT_TEST_TIMEOUT_SECS=2
[ "$status" -ne 0 ] || fail "exit 0 although test-a-hang.sh hung"
grep -q "FAIL test-a-hang.sh (timed out after 2s)" "$T/out" || fail "the hung test is not reported as timed out"
grep -q "sleep 300" "$T/out" || fail "the processes the hung test left running are not listed"
grep -q "^::error title=Script test failed::test-a-hang.sh" "$T/out" || fail "no error annotation for the hung test"
[ "$(ran "$T/hang" test-b-after.sh)" -eq 1 ] || fail "the test after the hung one did not run"
if [ -s "$T/hang/child" ] && kill -0 "$(cat "$T/hang/child")" 2>/dev/null; then
  fail "the hung test's child process is still running"
  kill "$(cat "$T/hang/child")" 2>/dev/null
fi

# 8. A part of the tests (main's job split). ONLY runs just the named tests; SKIP runs all but them;
#    the two parts together are every test, each once. Both set, a name that is no test, and a
#    selection that leaves nothing all fail, and fail before any test runs.
mkdir -p "$T/part"
stand "$T/part" test-a.sh 0
stand "$T/part" test-b.sh 0
stand "$T/part" test-c.sh 0
run only "$T/part" GITHUB_ACTIONS= CI_SCRIPT_TEST_ONLY="test-b.sh"
[ "$status" -eq 0 ] || fail "exit $status for ONLY=test-b.sh, want 0"
[ "$(ran "$T/part" test-b.sh)" -eq 1 ] || fail "ONLY: test-b.sh did not run"
[ "$(ran "$T/part" test-a.sh)" -eq 0 ] || fail "ONLY: test-a.sh ran but was not named"
[ "$(ran "$T/part" test-c.sh)" -eq 0 ] || fail "ONLY: test-c.sh ran but was not named"
grep -q "1 passed, 0 failed" "$T/out" || fail "ONLY: the summary does not read 1 passed, 0 failed"
run skip "$T/part" GITHUB_ACTIONS= CI_SCRIPT_TEST_SKIP="test-b.sh"
[ "$status" -eq 0 ] || fail "exit $status for SKIP=test-b.sh, want 0"
[ "$(ran "$T/part" test-b.sh)" -eq 0 ] || fail "SKIP: test-b.sh ran but was skipped"
[ "$(ran "$T/part" test-a.sh)" -eq 1 ] || fail "SKIP: test-a.sh did not run"
[ "$(ran "$T/part" test-c.sh)" -eq 1 ] || fail "SKIP: test-c.sh did not run"
run both "$T/part" GITHUB_ACTIONS= CI_SCRIPT_TEST_ONLY="test-a.sh" CI_SCRIPT_TEST_SKIP="test-b.sh"
[ "$status" -ne 0 ] || fail "exit 0 with ONLY and SKIP both set"
[ "$(ran "$T/part" test-a.sh)" -eq 0 ] || fail "a test ran although ONLY and SKIP were both set"
run typo "$T/part" GITHUB_ACTIONS= CI_SCRIPT_TEST_SKIP="test-zzz.sh"
[ "$status" -ne 0 ] || fail "exit 0 for a SKIP name that is no test"
grep -q "test-zzz.sh" "$T/out" || fail "the failure does not name test-zzz.sh"
[ "$(ran "$T/part" test-a.sh)" -eq 0 ] || fail "a typo in SKIP ran the tests anyway"
run typo-only "$T/part" GITHUB_ACTIONS= CI_SCRIPT_TEST_ONLY="helper.sh"
[ "$status" -ne 0 ] || fail "exit 0 for an ONLY name that is no test"
run nothing-left "$T/part" GITHUB_ACTIONS= CI_SCRIPT_TEST_SKIP="test-a.sh test-b.sh test-c.sh"
[ "$status" -ne 0 ] || fail "exit 0 when SKIP leaves no test"
grep -q "no test to run" "$T/out" || fail "the failure does not say no test is left"
run failing-part "$T/red" GITHUB_ACTIONS= CI_SCRIPT_TEST_SKIP="test-a.sh"
[ "$status" -ne 0 ] || fail "exit 0 although test-b.sh failed inside a part"
[ "$(ran "$T/red" test-c.sh)" -eq 1 ] || fail "a failure in a part stopped the rest of the part"

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "ok: 8 scenarios"
