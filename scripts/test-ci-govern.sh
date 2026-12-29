#!/usr/bin/env bash
# Fixture tests for scripts/ci-govern.sh (#1448), the decision of the `govern` job: which jobs of a
# CI run are blocking. Needs jq. The script reads RESULTS (the job results as JSON), MODE (what the
# scope job answered), EVENT and REF from the environment and exits 1 when a blocking job is not green.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
G="$here/ci-govern.sh"
fail() { echo "FAIL: $1" >&2; exit 1; }
[ -f "$G" ] || fail "no scripts/ci-govern.sh"

jobs_list="paths ignores fmt clippy self-measurement build test test-long rehearsal export-scale verify-tests doctests deny clean-container scope changed-crates"
# results [job=result]...: every job green, then the overrides
results() {
  local j r over out="" ov
  for j in $jobs_list; do
    r=success
    for ov in "$@"; do
      case "$ov" in "${j}="*) r="${ov#*=}" ;; esac
    done
    out="${out:+$out,}\"$j\":{\"result\":\"$r\"}"
  done
  printf '{%s}' "$out"
}
# run_govern MODE EVENT REF [job=result]...: sets rc (the exit status) and out (the printed text)
run_govern() {
  local mode="$1" event="$2" ref="$3"; shift 3
  rc=0
  out="$(RESULTS="$(results "$@")" MODE="$mode" EVENT="$event" REF="$ref" bash "$G" 2>&1)" || rc=$?
}
green() { # label, then run_govern's arguments
  local label="$1"; shift
  run_govern "$@"
  [ "$rc" -eq 0 ] || fail "$label: expected green, got red: $out"
}
red() {
  local label="$1"; shift
  run_govern "$@"
  [ "$rc" -ne 0 ] || fail "$label: expected red, got green: $out"
}
# the light set's own results: the test jobs skipped by design, scope and changed-crates ran
LIGHT="build=skipped test=skipped test-long=skipped rehearsal=skipped export-scale=skipped verify-tests=skipped doctests=skipped deny=skipped clean-container=skipped self-measurement=skipped"
# a push to feat: the full suite without the heavy jobs, scope and changed-crates skipped
NOHEAVY="rehearsal=skipped export-scale=skipped scope=skipped changed-crates=skipped"

# --- the full suite
green "a full run, every job green" "" push refs/heads/feat/gate-1
green "a full dispatch, every job green" "" workflow_dispatch refs/heads/main
red "a full run with a failed test job" "" push refs/heads/feat/gate-1 test=failure
red "a full run with a skipped test job" "" push refs/heads/feat/audit-report-export $NOHEAVY test=skipped
red "a full run with a failed scope job" "" push refs/heads/fix/x $NOHEAVY scope=failure

# --- the heavy jobs: blocking where they are meant to run, never blocking elsewhere
for ref in refs/heads/feat/gate-1 refs/heads/main; do
  red "rehearsal skipped on $ref" "" push "$ref" rehearsal=skipped scope=skipped changed-crates=skipped
  red "export-scale skipped on $ref" "" push "$ref" export-scale=skipped scope=skipped changed-crates=skipped
  red "rehearsal failed on $ref" "" push "$ref" rehearsal=failure
done
red "rehearsal skipped on a pull request" "" pull_request refs/pull/9/merge rehearsal=skipped scope=skipped changed-crates=skipped
red "rehearsal skipped on a hand run" "" workflow_dispatch refs/heads/feat/x rehearsal=skipped scope=skipped changed-crates=skipped
red "export-scale skipped on a hand run" "" workflow_dispatch refs/heads/feat/x export-scale=skipped scope=skipped changed-crates=skipped
green "the heavy jobs skipped on a push to feat" "" push refs/heads/feat/audit-report-export $NOHEAVY
green "the heavy jobs skipped on a push to another branch" "" push refs/heads/fix/x $NOHEAVY
red "a failed rehearsal on a push to feat" "" push refs/heads/feat/audit-report-export $NOHEAVY rehearsal=failure
red "a failed export-scale on a push to feat" "" push refs/heads/feat/audit-report-export $NOHEAVY export-scale=failure

# --- every blocking job of the full suite is blocking on its own (#1458): a skipped one is red. A list
# that dropped one job (a `select(. != "...")` with a third name) would let that job be skipped on a green
# run; the loop is the fixture that catches each such drop. scope and changed-crates may be skipped.
for j in paths ignores fmt clippy self-measurement build test test-long rehearsal export-scale verify-tests doctests deny clean-container; do
  red "a full run at the gate with $j skipped" "" push refs/heads/feat/gate-1 scope=skipped changed-crates=skipped "$j=skipped"
done
for j in paths ignores fmt clippy self-measurement build test test-long verify-tests doctests deny clean-container; do
  red "a full run on a push to feat with $j skipped" "" push refs/heads/feat/audit-report-export $NOHEAVY "$j=skipped"
done

# --- the light set on a cloud branch push (#1047)
green "a light cloud push" light push refs/heads/claude/x scope=success changed-crates=success $LIGHT
green "a light cloud/ push" light push refs/heads/cloud/x scope=success changed-crates=success $LIGHT
red "a light cloud push with a failed changed-crates" light push refs/heads/claude/x scope=success changed-crates=failure $LIGHT
red "a light cloud push with a skipped changed-crates" light push refs/heads/claude/x scope=success changed-crates=skipped $LIGHT
red "a light cloud push with a failed clippy" light push refs/heads/claude/x scope=success changed-crates=success $LIGHT clippy=failure

# --- every job of the light list is blocking on its own (#1458): clippy dropped from the list (or any
# other of the six) would let it be skipped on a green run. A skipped one is red, on a push and a dispatch.
for j in paths ignores fmt clippy scope changed-crates; do
  red "a light cloud push with $j skipped" light push refs/heads/claude/x scope=success changed-crates=success $LIGHT "$j=skipped"
  red "a light agent dispatch with $j skipped" light workflow_dispatch refs/heads/agent/7-1 scope=success changed-crates=success $LIGHT "$j=skipped"
done

# --- the light set on an agent dispatch (#1448)
green "a light agent dispatch" light workflow_dispatch refs/heads/agent/7-1 scope=success changed-crates=success $LIGHT
red "a light agent dispatch with a skipped changed-crates" light workflow_dispatch refs/heads/agent/7-1 scope=success changed-crates=skipped $LIGHT
red "a light agent dispatch with a failed changed-crates" light workflow_dispatch refs/heads/agent/7-1 scope=success changed-crates=failure $LIGHT
red "a light agent dispatch with a failed fmt" light workflow_dispatch refs/heads/agent/7-1 scope=success changed-crates=success $LIGHT fmt=failure
red "a light agent dispatch with a failed scope" light workflow_dispatch refs/heads/agent/7-1 scope=failure changed-crates=success $LIGHT
# a full dispatch on an agent branch (scope answered full: no mode) is held to the full rule
red "a full agent dispatch with the test jobs skipped" "" workflow_dispatch refs/heads/agent/7-1 test=skipped test-long=skipped build=skipped scope=skipped changed-crates=skipped
green "a full agent dispatch, every job green" "" workflow_dispatch refs/heads/agent/7-1 scope=skipped changed-crates=skipped

# --- a light answer is honoured only on the refs and events that may have it
red "light on a dispatch on a feat branch" light workflow_dispatch refs/heads/feat/x scope=success changed-crates=success $LIGHT
red "light on a dispatch on main" light workflow_dispatch refs/heads/main scope=success changed-crates=success $LIGHT
red "light on a push to main" light push refs/heads/main scope=success changed-crates=success $LIGHT
red "light on a push to feat" light push refs/heads/feat/audit-report-export scope=success changed-crates=success $LIGHT
red "light on a push to an agent branch" light push refs/heads/agent/7-1 scope=success changed-crates=success $LIGHT
red "light on a pull request" light pull_request refs/pull/9/merge scope=success changed-crates=success $LIGHT
red "light on a claude/ dispatch" light workflow_dispatch refs/heads/claude/x scope=success changed-crates=success $LIGHT
red "light on a cloud/ dispatch" light workflow_dispatch refs/heads/cloud/x scope=success changed-crates=success $LIGHT
red "light on an agent branch with nothing after the prefix" light workflow_dispatch refs/heads/agent/ scope=success changed-crates=success $LIGHT

echo "ci-govern tests passed"
