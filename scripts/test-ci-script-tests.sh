#!/usr/bin/env bash
# script-test-runner: linux
# Shell test for scripts/ci-script-tests.sh (#1022), the runner behind the "Script tests" CI jobs.
# Each case builds a throwaway folder of stand-in script tests and points the runner at it, so
# the real scripts/test-*.sh are never run from here (and this test does not run itself).
#
#   scripts/test-ci-script-tests.sh             # tests scripts/ci-script-tests.sh
#   scripts/test-ci-script-tests.sh <runner>    # tests another copy (e.g. an older one)
#
# Leaves nothing behind: the temp folder is removed on exit.
set -u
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

# stand <dir> <file name> <exit status> [runner]: a stand-in test that declares its runner
# (linux unless a fourth argument says otherwise), records that it ran, then exits.
stand() {
  printf '#!/usr/bin/env bash\n# script-test-runner: %s\necho "ran %s" >> "%s/ran"\necho "output of %s"\nexit %s\n' \
    "${4:-linux}" "$2" "$1" "$2" "$3" > "$1/$2"
  chmod +x "$1/$2"
}

# run <scenario> <dir> [env assignments...]: the runner (as the linux runner) against <dir>,
# stdin closed. RUNNER_KIND overrides the kind; "none" passes no --runner at all.
run() {
  scenario="$1"
  local dir="$2"
  shift 2
  rm -f "$dir/ran"
  if [ "${RUNNER_KIND:-linux}" = none ]; then
    env "$@" bash "$RUNNER" "$dir" > "$T/out" 2>&1 < /dev/null
  else
    env "$@" bash "$RUNNER" --runner "${RUNNER_KIND:-linux}" "$dir" > "$T/out" 2>&1 < /dev/null
  fi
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
printf '#!/usr/bin/env bash\n# script-test-runner: linux\necho "ran test-stdin.sh" >> "%s/ran"\nread -r line || true\necho "read [${line:-}]" >> "%s/ran"\nexit 0\n' \
  "$T/odd" "$T/odd" > "$T/odd/test-stdin.sh"
scenario=odd-files
rm -f "$T/odd/ran"
echo "from the terminal" | GITHUB_ACTIONS= bash "$RUNNER" --runner linux "$T/odd" > "$T/out" 2>&1
status=$?
[ "$status" -eq 0 ] || fail "exit $status, want 0"
[ "$(ran "$T/odd" test-plain.sh)" -eq 1 ] || fail "a test without the executable bit did not run"
[ "$(ran "$T/odd" "test-sp ace.sh")" -eq 1 ] || fail "a test with a space in its name did not run"
[ "$(ran "$T/odd" test-stdin.sh)" -eq 1 ] || fail "a test that reads stdin did not run"
grep -qxF "read []" "$T/odd/ran" 2>/dev/null || fail "a test read the runner's stdin (want it closed)"

# 7. A test that hangs is stopped at the time limit with every process it started, reported as
#    timed out with the processes it left running, and the tests after it still run.
mkdir -p "$T/hang"
printf '#!/usr/bin/env bash\n# script-test-runner: linux\necho "ran test-a-hang.sh" >> "%s/ran"\nsleep 300 &\necho "$!" > "%s/child"\nwait\n' \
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

# 8. Selection by runner: each runner runs only the tests that declare it, and the other
#    runner's tests never start.
mkdir -p "$T/split"
stand "$T/split" test-l1.sh 0 linux
stand "$T/split" test-l2.sh 0 linux
stand "$T/split" test-m1.sh 0 macos
run select-linux "$T/split" GITHUB_ACTIONS=
[ "$status" -eq 0 ] || fail "exit $status for the linux selection, want 0"
[ "$(ran "$T/split" test-l1.sh)" -eq 1 ] || fail "test-l1.sh did not run under --runner linux"
[ "$(ran "$T/split" test-l2.sh)" -eq 1 ] || fail "test-l2.sh did not run under --runner linux"
[ "$(ran "$T/split" test-m1.sh)" -eq 0 ] || fail "the macos test test-m1.sh ran under --runner linux"
grep -q "2 passed, 0 failed" "$T/out" || fail "the linux summary does not read 2 passed, 0 failed"
RUNNER_KIND=macos run select-macos "$T/split" GITHUB_ACTIONS=
[ "$status" -eq 0 ] || fail "exit $status for the macos selection, want 0"
[ "$(ran "$T/split" test-m1.sh)" -eq 1 ] || fail "test-m1.sh did not run under --runner macos"
[ "$(ran "$T/split" test-l1.sh)" -eq 0 ] || fail "a linux test ran under --runner macos"
grep -q "1 passed, 0 failed" "$T/out" || fail "the macos summary does not read 1 passed, 0 failed"

# 9. A test with no declaration, or an unknown one, fails the run (a new test must not run
#    nowhere), and the declared tests still run.
mkdir -p "$T/undeclared"
stand "$T/undeclared" test-ok.sh 0 linux
stand "$T/undeclared" test-mac.sh 0 macos
printf '#!/usr/bin/env bash\necho "ran test-bare.sh" >> "%s/ran"\nexit 0\n' "$T/undeclared" > "$T/undeclared/test-bare.sh"
run no-declaration "$T/undeclared" GITHUB_ACTIONS=
[ "$status" -ne 0 ] || fail "exit 0 although test-bare.sh declares no runner"
grep -q "test-bare.sh" "$T/out" || fail "the test with no declaration is not named"
grep -q "script-test-runner" "$T/out" || fail "the failure does not name the missing header"
[ "$(ran "$T/undeclared" test-ok.sh)" -eq 1 ] || fail "the declared test did not run beside the undeclared one"
mkdir -p "$T/unknown"
stand "$T/unknown" test-ok.sh 0 linux
stand "$T/unknown" test-odd.sh 0 windows
run unknown-declaration "$T/unknown" GITHUB_ACTIONS=
[ "$status" -ne 0 ] || fail "exit 0 although test-odd.sh declares an unknown runner"
grep -q "test-odd.sh" "$T/out" || fail "the test with an unknown runner is not named"
[ "$(ran "$T/unknown" test-odd.sh)" -eq 0 ] || fail "a test with an unknown runner ran"
RUNNER_KIND=macos run undeclared-seen-by-macos "$T/undeclared" GITHUB_ACTIONS=
[ "$status" -ne 0 ] || fail "the macos selection hid the undeclared test-bare.sh"
grep -q "test-bare.sh" "$T/out" || fail "the macos run does not name the undeclared test-bare.sh"
grep -q "script-test-runner" "$T/out" || fail "the macos run does not name the missing header"
[ "$(ran "$T/undeclared" test-mac.sh)" -eq 1 ] || fail "the macos stand-in did not run beside the undeclared test"

# 10. A runner with no tests fails while tests of the other kind exist.
mkdir -p "$T/onlylinux"
stand "$T/onlylinux" test-a.sh 0 linux
RUNNER_KIND=macos run empty-selection "$T/onlylinux" GITHUB_ACTIONS=
[ "$status" -ne 0 ] || fail "exit 0 for a macos run that selected no tests"
grep -q "no script tests declare" "$T/out" || fail "the failure does not say no tests declare the runner"

# 11. --runner is required and must be linux or macos.
RUNNER_KIND=none run no-runner-flag "$T/green" GITHUB_ACTIONS=
[ "$status" -ne 0 ] || fail "exit 0 without --runner"
RUNNER_KIND=windows run bad-runner-flag "$T/green" GITHUB_ACTIONS=
[ "$status" -ne 0 ] || fail "exit 0 for --runner windows"
[ "$(ran "$T/green" test-a.sh)" -eq 0 ] || fail "a test ran although --runner was refused"

# 12. A failure under one runner still runs the rest of that runner's tests.
mkdir -p "$T/mixed"
stand "$T/mixed" test-a.sh 0 linux
stand "$T/mixed" test-b.sh 4 linux
stand "$T/mixed" test-c.sh 0 linux
stand "$T/mixed" test-m.sh 0 macos
run one-fails-selected "$T/mixed" GITHUB_ACTIONS=
[ "$status" -ne 0 ] || fail "exit 0 although test-b.sh failed"
for n in test-a.sh test-b.sh test-c.sh; do
  [ "$(ran "$T/mixed" "$n")" -eq 1 ] || fail "$n did not run once after a failure in the selection"
done
grep -q "2 passed, 1 failed" "$T/out" || fail "the summary does not read 2 passed, 1 failed"

# 13. Every argument branch: the --runner=<kind> form works; a trailing --runner with no value,
#     an unknown flag and a second folder are refused with the usage line, and no test starts.
runraw() {
  scenario="$1"
  shift
  rm -f "$T/mixed/ran" "$T/green/ran"
  env GITHUB_ACTIONS= bash "$RUNNER" "$@" > "$T/out" 2>&1 < /dev/null
  status=$?
}
runraw equals-form --runner=linux "$T/green"
[ "$status" -eq 0 ] || fail "exit $status for --runner=linux, want 0"
[ "$(ran "$T/green" test-a.sh)" -eq 1 ] || fail "test-a.sh did not run under --runner=linux"
runraw equals-form-bad --runner=windows "$T/green"
[ "$status" -ne 0 ] || fail "exit 0 for --runner=windows"
[ "$(ran "$T/green" test-a.sh)" -eq 0 ] || fail "a test ran under --runner=windows"
runraw runner-no-value "$T/green" --runner
[ "$status" -ne 0 ] || fail "exit 0 for a trailing --runner with no value"
grep -q "usage:" "$T/out" || fail "a trailing --runner does not print the usage line"
[ "$(ran "$T/green" test-a.sh)" -eq 0 ] || fail "a test ran after a trailing --runner"
runraw unknown-flag --runner linux --bogus "$T/green"
[ "$status" -ne 0 ] || fail "exit 0 for an unknown flag"
grep -q "usage:" "$T/out" || fail "an unknown flag does not print the usage line"
[ "$(ran "$T/green" test-a.sh)" -eq 0 ] || fail "a test ran after an unknown flag"
runraw second-folder --runner linux "$T/green" "$T/mixed"
[ "$status" -ne 0 ] || fail "exit 0 for two folders"
grep -q "usage:" "$T/out" || fail "a second folder does not print the usage line"
[ "$(ran "$T/green" test-a.sh)" -eq 0 ] || fail "a test ran although two folders were given"
[ "$(ran "$T/mixed" test-a.sh)" -eq 0 ] || fail "a test ran in the second folder"

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "ok: 13 scenarios"
