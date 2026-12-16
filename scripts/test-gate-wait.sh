#!/usr/bin/env bash
# Shell test for scripts/gate-wait.sh. A stub gh on PATH serves the workflow runs for a SHA and
# the jobs of the UI run; no network is used. Ports the UI-mode scenarios of
# scripts/test-full-gate-ui-mode.sh (find the run, wait for both, prove the run) and adds the
# missing proof, the wait cap, the latest run, rerun attempts and the input refusals.
#
#   scripts/test-gate-wait.sh [script]
#
# Leaves nothing behind. Kept to bash 3.2 (macOS).
set -u
SCRIPT="${1:-$(cd "$(dirname "$0")" && pwd)/gate-wait.sh}"
T="$(mktemp -d "${TMPDIR:-/tmp}/gate-wait-test.XXXXXX")"
trap 'rm -rf "$T"' EXIT
failures=0
scenario=""
fail() {
  echo "FAIL [$scenario]: $1" >&2
  echo "--- output ---" >&2
  cat "$T/out" >&2 2>/dev/null
  echo "--------------" >&2
  failures=$((failures + 1))
}

mkdir -p "$T/bin" "$T/runs" "$T/jobs"
cat > "$T/bin/gh" <<'STUB'
#!/usr/bin/env bash
{ printf 'gh'; for a in "$@"; do printf ' [%s]' "$a"; done; echo; } >> "$STUB_GH_LOG"
spec=""
for a in "$@"; do
  case "$a" in repos/*) spec="$a" ;; esac
done
case "$spec" in
  *actions/runs\?head_sha=*)
    [ -z "${STUB_FAIL_RUNS:-}" ] || { echo "stub gh: runs failed" >&2; exit 1; }
    n=0
    [ -f "$STUB_CALLS" ] && n="$(cat "$STUB_CALLS")"
    n=$((n + 1))
    printf '%s\n' "$n" > "$STUB_CALLS"
    f="$STUB_RUNS_SEQ/$n.tsv"
    if [ ! -f "$f" ]; then
      f="$(ls "$STUB_RUNS_SEQ"/*.tsv 2> /dev/null | sort | tail -n 1)"
    fi
    [ -n "$f" ] && [ -f "$f" ] || { echo "stub gh: no runs fixture" >&2; exit 1; }
    cat "$f" ;;
  *actions/runs/*/jobs*)
    [ -z "${STUB_FAIL_JOBS:-}" ] || { echo "stub gh: jobs failed" >&2; exit 1; }
    id="${spec#*actions/runs/}"
    id="${id%%/*}"
    f="$STUB_JOBS_DIR/$id.tsv"
    [ -f "$f" ] || { echo "stub gh: no jobs fixture for $id" >&2; exit 1; }
    cat "$f" ;;
  *)
    echo "stub gh: unexpected: $*" >&2
    exit 9 ;;
esac
STUB
chmod +x "$T/bin/gh"
export PATH="$T/bin:$PATH"
export STUB_RUNS_SEQ="$T/runs"
export STUB_JOBS_DIR="$T/jobs"
export STUB_CALLS="$T/calls"
export STUB_GH_LOG="$T/gh.log"

git init -q "$T/repo"
cd "$T/repo" || exit 1
git config user.email t@example.test
git config user.name t
printf 'base\n' > file.txt
git add file.txt
git commit -q -m base

SHA="0123456789abcdef0123456789abcdef01234567"
OTHER_SHA="fedcba9876543210fedcba9876543210fedcba98"

reset_wait() {
  rm -rf "$T/runs" "$T/jobs" "$T/calls"
  mkdir -p "$T/runs" "$T/jobs"
  : > "$T/gh.log"
  unset CAP POLL STUB_FAIL_RUNS STUB_FAIL_JOBS
}

run_line() { # id workflow status conclusion created attempt [sha]
  printf '%s\t.github/workflows/%s.yml\t%s\t%s\t%s\t%s\t%s\n' \
    "$1" "$2" "$3" "$4" "$5" "$6" "${7:-$SHA}"
}

job_line() { # job job-status job-conclusion step step-status step-conclusion
  printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$1" "$2" "$3" "$4" "$5" "$6"
}

proved_jobs() { # run id
  {
    job_line ui-checks completed success "Build the server, the liveview binary and the test binaries" completed success
    job_line ui-checks completed success "Click-throughs" completed success
    job_line ui-checks completed success "Visual check (report only)" completed success
  } > "$T/jobs/$1.tsv"
}

green_runs() { # output file
  {
    run_line 101 ci completed success 2026-12-16T00:00:00Z 1
    run_line 202 ui-checks completed success 2026-12-16T00:00:00Z 1
    run_line 303 script-tests completed success 2026-12-16T00:00:00Z 1
    run_line 404 mac-checks completed success 2026-12-16T00:00:00Z 1
  } > "$1"
}

pending_runs() { # output file
  {
    run_line 101 ci in_progress "" 2026-12-16T00:00:00Z 1
    run_line 202 ui-checks in_progress "" 2026-12-16T00:00:00Z 1
    run_line 303 script-tests in_progress "" 2026-12-16T00:00:00Z 1
    run_line 404 mac-checks in_progress "" 2026-12-16T00:00:00Z 1
  } > "$1"
}

run_wait() {
  rm -f "$T/calls"
  ( cd "$T/repo" && env REPO=o/r GATE_WAIT_CAP_SECS="${CAP:-30}" GATE_WAIT_POLL_SECS="${POLL:-0}" \
      "$SCRIPT" "$@" ) > "$T/out" 2>&1
  status=$?
}

# 1. Every run green and the UI run proves its checks ran: pass.
scenario="all_four_green_and_ui_proof_passes"
reset_wait
green_runs "$T/runs/1.tsv"
proved_jobs 202
run_wait "$SHA"
[ "$status" -eq 0 ] || fail "exit $status, want 0"
grep -q "actions/runs?head_sha=$SHA" "$T/gh.log" || fail "runs were not asked for the SHA"
grep -q "actions/runs/202/jobs" "$T/gh.log" || fail "the UI run's jobs were not read"
grep -qi 'pass' "$T/out" || fail "no pass message"

# 2. Pending runs are waited on until they turn green (the wait-both behavior).
scenario="waits_for_pending_runs_until_green"
reset_wait
pending_runs "$T/runs/1.tsv"
green_runs "$T/runs/2.tsv"
proved_jobs 202
run_wait "$SHA"
[ "$status" -eq 0 ] || fail "exit $status, want 0 after the runs turned green"
[ "$(cat "$T/calls")" -ge 2 ] || fail "did not wait for the pending runs"

# 3. A red run fails the wait and names the workflow and its conclusion.
scenario="a_failed_run_fails_the_wait"
reset_wait
{
  run_line 101 ci completed failure 2026-12-16T00:00:00Z 1
  run_line 202 ui-checks completed success 2026-12-16T00:00:00Z 1
  run_line 303 script-tests completed success 2026-12-16T00:00:00Z 1
  run_line 404 mac-checks completed success 2026-12-16T00:00:00Z 1
} > "$T/runs/1.tsv"
proved_jobs 202
run_wait "$SHA"
[ "$status" -ne 0 ] || fail "failed run passed"
grep -q 'ci' "$T/out" || fail "failure does not name ci"
grep -q 'failure' "$T/out" || fail "failure does not name the conclusion"

# 4. A cancelled or skipped run is not green.
scenario="a_cancelled_or_skipped_run_fails"
for conclusion in cancelled skipped; do
  reset_wait
  {
    run_line 101 ci completed success 2026-12-16T00:00:00Z 1
    run_line 202 ui-checks completed success 2026-12-16T00:00:00Z 1
    run_line 303 script-tests completed "$conclusion" 2026-12-16T00:00:00Z 1
    run_line 404 mac-checks completed success 2026-12-16T00:00:00Z 1
  } > "$T/runs/1.tsv"
  proved_jobs 202
  run_wait "$SHA"
  [ "$status" -ne 0 ] || fail "conclusion $conclusion passed"
  grep -q 'script-tests' "$T/out" || fail "conclusion $conclusion: script-tests not named"
done

# 5. A green UI run without the click-through proof fails the wait.
scenario="a_missing_ui_proof_fails_the_wait"
reset_wait
green_runs "$T/runs/1.tsv"
{
  job_line ui-checks completed success "Build the server, the liveview binary and the test binaries" completed success
  job_line ui-checks completed success "Visual check (report only)" completed success
} > "$T/jobs/202.tsv"
run_wait "$SHA"
[ "$status" -ne 0 ] || fail "UI run without click-through proof passed"
grep -qi 'proof' "$T/out" || fail "failure does not say the proof is missing"
grep -q 'Click-throughs' "$T/out" || fail "failure does not name the Click-throughs step"

# 6. A skipped click-through step, a missing visual step and an empty jobs list are not proof.
scenario="a_skipped_or_missing_ui_step_is_not_proof"
for mode in skipped missing visual_empty; do
  reset_wait
  green_runs "$T/runs/1.tsv"
  case "$mode" in
    skipped)
      {
        job_line ui-checks completed success "Click-throughs" completed skipped
        job_line ui-checks completed success "Visual check (report only)" completed success
      } > "$T/jobs/202.tsv" ;;
    missing)
      {
        job_line ui-checks completed success "Click-throughs" completed success
        job_line ui-checks completed success "Something else" completed success
      } > "$T/jobs/202.tsv" ;;
    visual_empty)
      : > "$T/jobs/202.tsv" ;;
  esac
  run_wait "$SHA"
  [ "$status" -ne 0 ] || fail "mode $mode passed without proof"
  grep -qi 'proof' "$T/out" || fail "mode $mode: failure does not say proof"
done

# 7. A failed UI run fails before its jobs are read.
scenario="a_failed_ui_run_fails_the_wait"
reset_wait
{
  run_line 101 ci completed success 2026-12-16T00:00:00Z 1
  run_line 202 ui-checks completed failure 2026-12-16T00:00:00Z 1
  run_line 303 script-tests completed success 2026-12-16T00:00:00Z 1
  run_line 404 mac-checks completed success 2026-12-16T00:00:00Z 1
} > "$T/runs/1.tsv"
run_wait "$SHA"
[ "$status" -ne 0 ] || fail "failed UI run passed"
grep -q 'ui-checks' "$T/out" || fail "failure does not name ui-checks"
if grep -q 'actions/runs/202/jobs' "$T/gh.log"; then fail "jobs read for a failed UI run"; fi

# 8. The wait cap ends red, never green, and names the workflows still not green.
scenario="the_wait_cap_ends_red_not_green"
reset_wait
pending_runs "$T/runs/1.tsv"
proved_jobs 202
CAP=1 POLL=1 run_wait "$SHA"
[ "$status" -ne 0 ] || fail "wait cap ended green"
grep -qi 'cap\|timed out' "$T/out" || fail "the cap is not named in the failure"
grep -q 'ci' "$T/out" || fail "the pending workflow is not named"
[ "$(cat "$T/calls")" -ge 2 ] || fail "the wait did not poll before the cap"

# 9. A run that never appears fails at the cap, naming the missing workflow.
scenario="a_missing_run_fails_at_the_cap"
reset_wait
{
  run_line 101 ci completed success 2026-12-16T00:00:00Z 1
  run_line 202 ui-checks completed success 2026-12-16T00:00:00Z 1
  run_line 303 script-tests completed success 2026-12-16T00:00:00Z 1
} > "$T/runs/1.tsv"
proved_jobs 202
CAP=1 POLL=1 run_wait "$SHA"
[ "$status" -ne 0 ] || fail "missing mac-checks run passed"
grep -q 'mac-checks' "$T/out" || fail "missing workflow not named"
grep -qi 'missing\|no run' "$T/out" || fail "failure does not say the run is missing"

# 10. The latest run for the SHA wins: an older green run does not mask a newer red one.
scenario="the_latest_run_for_the_sha_wins"
reset_wait
{
  run_line 100 ci completed success 2026-12-16T00:00:00Z 1
  run_line 101 ci completed failure 2026-12-16T01:00:00Z 1
  run_line 202 ui-checks completed success 2026-12-16T00:00:00Z 1
  run_line 303 script-tests completed success 2026-12-16T00:00:00Z 1
  run_line 404 mac-checks completed success 2026-12-16T00:00:00Z 1
} > "$T/runs/1.tsv"
proved_jobs 202
run_wait "$SHA"
[ "$status" -ne 0 ] || fail "an older green run masked the latest red run"
grep -q 'ci' "$T/out" || fail "latest red run does not name ci"
reset_wait
{
  run_line 100 ci completed failure 2026-12-16T00:00:00Z 1
  run_line 101 ci completed success 2026-12-16T01:00:00Z 1
  run_line 202 ui-checks completed success 2026-12-16T00:00:00Z 1
  run_line 303 script-tests completed success 2026-12-16T00:00:00Z 1
  run_line 404 mac-checks completed success 2026-12-16T00:00:00Z 1
} > "$T/runs/1.tsv"
proved_jobs 202
run_wait "$SHA"
[ "$status" -eq 0 ] || fail "the newer green run did not pass"

# 11. A rerun attempt is read: a later green attempt passes and a later red attempt fails.
scenario="a_rerun_attempt_is_read"
reset_wait
{
  run_line 101 ci completed failure 2026-12-16T00:00:00Z 1
  run_line 101 ci completed success 2026-12-16T00:00:00Z 2
  run_line 202 ui-checks completed success 2026-12-16T00:00:00Z 1
  run_line 303 script-tests completed success 2026-12-16T00:00:00Z 1
  run_line 404 mac-checks completed success 2026-12-16T00:00:00Z 1
} > "$T/runs/1.tsv"
proved_jobs 202
run_wait "$SHA"
[ "$status" -eq 0 ] || fail "a green rerun attempt did not pass"
reset_wait
{
  run_line 101 ci completed success 2026-12-16T00:00:00Z 1
  run_line 101 ci completed failure 2026-12-16T00:00:00Z 2
  run_line 202 ui-checks completed success 2026-12-16T00:00:00Z 1
  run_line 303 script-tests completed success 2026-12-16T00:00:00Z 1
  run_line 404 mac-checks completed success 2026-12-16T00:00:00Z 1
} > "$T/runs/1.tsv"
proved_jobs 202
run_wait "$SHA"
[ "$status" -ne 0 ] || fail "a red rerun attempt passed"

# 12. Runs for another SHA or another workflow do not count.
scenario="a_run_for_another_sha_or_workflow_does_not_count"
reset_wait
{
  run_line 100 other completed success 2026-12-16T01:00:00Z 1
  run_line 101 ci completed success 2026-12-16T01:00:00Z 1 "$OTHER_SHA"
  run_line 102 ui-checks-extra completed success 2026-12-16T01:00:00Z 1
  run_line 202 ui-checks completed success 2026-12-16T00:00:00Z 1
  run_line 303 script-tests completed success 2026-12-16T00:00:00Z 1
  run_line 404 mac-checks completed success 2026-12-16T00:00:00Z 1
} > "$T/runs/1.tsv"
proved_jobs 202
CAP=0 POLL=0 run_wait "$SHA"
[ "$status" -ne 0 ] || fail "a run for another SHA counted as ci"
grep -q 'ci' "$T/out" || fail "missing ci run not named"
reset_wait
{
  run_line 101 ci completed success 2026-12-16T00:00:00Z 1
  run_line 102 ui-checks-extra completed success 2026-12-16T01:00:00Z 1
  run_line 303 script-tests completed success 2026-12-16T00:00:00Z 1
  run_line 404 mac-checks completed success 2026-12-16T00:00:00Z 1
} > "$T/runs/1.tsv"
CAP=0 POLL=0 run_wait "$SHA"
[ "$status" -ne 0 ] || fail "a look-alike workflow run counted as ui-checks"
grep -q 'ui-checks' "$T/out" || fail "missing ui-checks run not named"

# 13. A gh failure and an empty jobs list fail closed.
scenario="gh_failure_and_empty_jobs_fail_closed"
reset_wait
STUB_FAIL_RUNS=1 CAP=0 POLL=0 run_wait "$SHA"
[ "$status" -ne 0 ] || fail "gh runs failure passed"
grep -qi 'runs\|gh\|api' "$T/out" || fail "gh runs failure not named"
reset_wait
green_runs "$T/runs/1.tsv"
STUB_FAIL_JOBS=1 run_wait "$SHA"
[ "$status" -ne 0 ] || fail "gh jobs failure passed"
grep -qi 'proof' "$T/out" || fail "gh jobs failure does not say proof"

# 14. Bad inputs are refused before gh is called.
scenario="invalid_inputs_are_refused"
reset_wait
green_runs "$T/runs/1.tsv"
proved_jobs 202
run_wait
[ "$status" -ne 0 ] || fail "no SHA accepted"
run_wait abc
[ "$status" -ne 0 ] || fail "non-hex SHA accepted"
run_wait 1234
[ "$status" -ne 0 ] || fail "short SHA accepted"
CAP=abc run_wait "$SHA"
[ "$status" -ne 0 ] || fail "non-numeric cap accepted"
CAP=-1 run_wait "$SHA"
[ "$status" -ne 0 ] || fail "negative cap accepted"
POLL=abc run_wait "$SHA"
[ "$status" -ne 0 ] || fail "non-numeric poll accepted"
if grep -q 'actions/runs' "$T/gh.log"; then fail "gh was called for invalid inputs"; fi

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "test-gate-wait: all scenarios passed"
