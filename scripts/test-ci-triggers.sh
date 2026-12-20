#!/usr/bin/env bash
# When each CI workflow runs, and what it runs (#1529). A pull request push runs the light set
# only; the full UI checks run once a head is approved and again at the merge gate.
#
#   scripts/test-ci-triggers.sh
#
# Each workflow file is read as YAML (ruby, or python3 with yaml), and scripts/workflow-sim.py
# evaluates its `on:` filters, its `run-name:`, its concurrency block and each job's `if:` for one
# event at a time, the way GitHub does (the subset of the expression language the files use; an
# expression it cannot read fails the test). The rules:
#
#   ui-checks.yml
#     1. a pull request opened, pushed to (synchronize) or reopened starts no run;
#     2. a pull request labeled review:approve runs the UI checks job, in the PR's own concurrency
#        group with cancel-in-progress (a newer approval replaces an older run of the same PR);
#     3. any other label starts a run that runs no job, named `UI checks not run: ...` (the prefix
#        the review gate and the autopilot on main leave out of their count), in a group of its own,
#        so it can never cancel a running approval run;
#     4. a push to main or the integration branch and a run started by hand still run the job; a
#        push to any other branch starts nothing.
#   ci.yml
#     5. a pull request push (opened, synchronize, reopened) into main starts a run whose `scope`
#        job runs, so scripts/ci-scope.sh can answer light (tested by scripts/test-ci-scope.sh); a
#        newer push cancels the PR's older run;
#     6. a label starts no CI run at all (a run with every job skipped would read as green);
#     7. unchanged: a push to claude/** and a dispatch with scope=light on agent/** run `scope`; a
#        push to fix/** and a dispatch on main do not (the full suite).
#
# A mutant self-check runs first: each rule is checked against a copy of the file with that rule
# broken, and must fail there. Leaves nothing behind. Kept to bash 3.2.
set -u
export PYTHONDONTWRITEBYTECODE=1
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"
SIM="$here/workflow-sim.py"
WF="${WORKFLOW_DIR:-$root/.github/workflows}"
T="$(mktemp -d "${TMPDIR:-/tmp}/ci-triggers.XXXXXX")"
trap 'rm -rf "$T"' EXIT
failures=0
passes=0
fail() { echo "FAIL: $1" >&2; failures=$((failures + 1)); }
pass() { passes=$((passes + 1)); }
NOT_RUN='UI checks not run: '

to_json() { # yaml-file json-file
  if command -v ruby > /dev/null 2>&1; then
    ruby -ryaml -rjson -e 'puts JSON.dump(YAML.load_file(ARGV[0]))' "$1" > "$2"
  elif command -v python3 > /dev/null 2>&1 && python3 -c 'import yaml' > /dev/null 2>&1; then
    python3 -c 'import json, sys, yaml; print(json.dumps(yaml.safe_load(open(sys.argv[1]))))' "$1" > "$2"
  else
    echo "no YAML parser: install ruby or python3 with yaml" >&2
    return 99
  fi
}
command -v python3 > /dev/null 2>&1 || { echo "FAIL: python3 is needed for scripts/workflow-sim.py" >&2; exit 1; }
command -v jq > /dev/null 2>&1 || { echo "FAIL: jq is needed" >&2; exit 1; }

sim() { # json-file event-json -> the simulation, or exit status 1 with the error
  python3 "$SIM" "$1" "$2"
}
q() { # simulation jq-filter
  printf '%s' "$1" | jq -r "$2"
}

PR_SYNC='{"event":"pull_request","action":"synchronize","pr":7,"base":"feat/audit-report-export"}'
PR_OPEN='{"event":"pull_request","action":"opened","pr":7,"base":"feat/audit-report-export"}'
PR_REOPEN='{"event":"pull_request","action":"reopened","pr":7,"base":"feat/audit-report-export"}'
PR_APPROVE='{"event":"pull_request","action":"labeled","pr":7,"base":"feat/audit-report-export","label":"review:approve","run_id":"501"}'
PR_OTHER='{"event":"pull_request","action":"labeled","pr":7,"base":"feat/audit-report-export","label":"autopilot-hold","run_id":"502"}'
PUSH_FEAT='{"event":"push","branch":"feat/audit-report-export"}'
PUSH_AGENT='{"event":"push","branch":"agent/12-345"}'
DISPATCH_AGENT='{"event":"workflow_dispatch","branch":"agent/12-345"}'

# ---- ui-checks.yml: returns non-zero (and says which rule) when a rule does not hold
check_ui() { # json-file
  local f="$1" s a o
  for ev in "$PR_SYNC" "$PR_OPEN" "$PR_REOPEN"; do
    s="$(sim "$f" "$ev")" || { echo "rule 1: the simulation failed"; return 1; }
    [ "$(q "$s" .starts)" = false ] || { echo "rule 1: a pull request $(q "$ev" .action) starts a UI checks run"; return 1; }
  done
  a="$(sim "$f" "$PR_APPROVE")" || { echo "rule 2: the simulation failed"; return 1; }
  [ "$(q "$a" .starts)" = true ] || { echo "rule 2: the review:approve label starts no UI checks run"; return 1; }
  [ "$(q "$a" '.jobs["ui-checks"]')" = true ] || { echo "rule 2: the review:approve label does not run the UI checks job"; return 1; }
  case "$(q "$a" '.run_name // ""')" in "$NOT_RUN"*) echo "rule 2: an approval run is named as not run"; return 1 ;; esac
  [ "$(q "$a" .group)" = "ui-checks-refs/pull/7/merge" ] || { echo "rule 2: the approval run's group is $(q "$a" .group), not the PR's own"; return 1; }
  [ "$(q "$a" .cancel)" = true ] || { echo "rule 2: a newer approval run does not cancel an older one of the same PR"; return 1; }
  o="$(sim "$f" "$PR_OTHER")" || { echo "rule 3: the simulation failed"; return 1; }
  if [ "$(q "$o" .starts)" = true ]; then
    [ "$(q "$o" '[.jobs[] | select(. == true)] | length')" = 0 ] || { echo "rule 3: another label runs a job"; return 1; }
    case "$(q "$o" '.run_name // ""')" in "$NOT_RUN"*) ;; *) echo "rule 3: a run started by another label is not named '${NOT_RUN}...' (it is '$(q "$o" '.run_name // ""')')"; return 1 ;; esac
    [ "$(q "$o" .group)" != "$(q "$a" .group)" ] || { echo "rule 3: a run started by another label shares the approval run's group and would cancel it"; return 1; }
  fi
  s="$(sim "$f" "$PUSH_FEAT")" || { echo "rule 4: the simulation failed"; return 1; }
  [ "$(q "$s" '.starts and .jobs["ui-checks"]')" = true ] || { echo "rule 4: a push to the integration branch does not run the UI checks"; return 1; }
  [ "$(q "$s" .cancel)" = false ] || { echo "rule 4: a push to the integration branch can be cancelled"; return 1; }
  case "$(q "$s" '.run_name // ""')" in "$NOT_RUN"*) echo "rule 4: a push run is named as not run"; return 1 ;; esac
  s="$(sim "$f" "$DISPATCH_AGENT")" || { echo "rule 4: the simulation failed"; return 1; }
  [ "$(q "$s" '.starts and .jobs["ui-checks"]')" = true ] || { echo "rule 4: a run started by hand (or by the autopilot) does not run the UI checks"; return 1; }
  case "$(q "$s" '.run_name // ""')" in "$NOT_RUN"*) echo "rule 4: a dispatched run is named as not run"; return 1 ;; esac
  s="$(sim "$f" "$PUSH_AGENT")" || { echo "rule 4: the simulation failed"; return 1; }
  [ "$(q "$s" .starts)" = false ] || { echo "rule 4: a push to an agent branch starts the UI checks"; return 1; }
  return 0
}

# ---- ci.yml
CI_PR_SYNC='{"event":"pull_request","action":"synchronize","pr":9,"base":"main"}'
CI_PR_OPEN='{"event":"pull_request","action":"opened","pr":9,"base":"main"}'
CI_PR_REOPEN='{"event":"pull_request","action":"reopened","pr":9,"base":"main"}'
CI_PR_LABEL='{"event":"pull_request","action":"labeled","pr":9,"base":"main","label":"review:approve"}'
check_ci() { # json-file
  local f="$1" s
  for ev in "$CI_PR_SYNC" "$CI_PR_OPEN" "$CI_PR_REOPEN"; do
    s="$(sim "$f" "$ev")" || { echo "rule 5: the simulation failed"; return 1; }
    [ "$(q "$s" .starts)" = true ] || { echo "rule 5: a pull request $(q "$ev" .action) into main starts no CI run"; return 1; }
    [ "$(q "$s" '.jobs.scope')" = true ] || { echo "rule 5: a pull request $(q "$ev" .action) does not run the scope job, so it can only be the full suite"; return 1; }
    [ "$(q "$s" .group)" = "ci-CI-refs/pull/9/merge" ] && [ "$(q "$s" .cancel)" = true ] \
      || { echo "rule 5: a newer push to the PR does not cancel its older CI run (group $(q "$s" .group), cancel $(q "$s" .cancel))"; return 1; }
  done
  s="$(sim "$f" "$CI_PR_LABEL")" || { echo "rule 6: the simulation failed"; return 1; }
  [ "$(q "$s" .starts)" = false ] || { echo "rule 6: a label starts a CI run"; return 1; }
  s="$(sim "$f" '{"event":"push","branch":"claude/x-1"}')" || { echo "rule 7: the simulation failed"; return 1; }
  [ "$(q "$s" '.starts and .jobs.scope')" = true ] || { echo "rule 7: a push to claude/** no longer runs scope"; return 1; }
  s="$(sim "$f" '{"event":"workflow_dispatch","branch":"agent/12-345","inputs":{"scope":"light"}}')" || { echo "rule 7: the simulation failed"; return 1; }
  [ "$(q "$s" '.starts and .jobs.scope')" = true ] || { echo "rule 7: a dispatch with scope=light on agent/** no longer runs scope"; return 1; }
  s="$(sim "$f" '{"event":"push","branch":"fix/1-x"}')" || { echo "rule 7: the simulation failed"; return 1; }
  [ "$(q "$s" '.starts and (.jobs.scope | not)')" = true ] || { echo "rule 7: a push to fix/** runs scope (it must stay the full suite)"; return 1; }
  s="$(sim "$f" '{"event":"workflow_dispatch","branch":"main","inputs":{"scope":"full"}}')" || { echo "rule 7: the simulation failed"; return 1; }
  [ "$(q "$s" '.starts and (.jobs.scope | not)')" = true ] || { echo "rule 7: a hand run on main runs scope (it must stay the full suite)"; return 1; }
  return 0
}

# ---- the simulator itself: an expression it cannot read is an error, never a pass
printf '{"on":{"push":null},"jobs":{"a":{"if":"github.event_name =~ 1"}}}' > "$T/bad.json"
if sim "$T/bad.json" "$PUSH_FEAT" > /dev/null 2>&1; then fail "the simulator accepted an expression it cannot read"; else pass; fi
printf '{"on":{"pull_request":{"types":["labeled"]}},"jobs":{"a":{"if":"${{ github.event.label.name == '"'"'Review:Approve'"'"' }}"}}}' > "$T/case.json"
[ "$(q "$(sim "$T/case.json" "$PR_APPROVE")" '.jobs.a')" = true ] && pass || fail "the simulator does not compare strings case-insensitively (GitHub does)"

# ---- mutants: each rule must catch a copy of the file with that rule broken
mutant() { # yaml-in sed-expression name checker
  local out="$T/mutant-$3.yml"
  sed -e "$2" "$1" > "$out"
  if cmp -s "$1" "$out"; then fail "mutant $3 changed nothing (the file no longer has the line it edits)"; return; fi
  to_json "$out" "$out.json" || { fail "mutant $3 does not parse"; return; }
  if "$4" "$out.json" > /dev/null; then fail "mutant $3 passed its check"; else pass; fi
}

[ -f "$WF/ui-checks.yml" ] || { echo "FAIL: no $WF/ui-checks.yml" >&2; exit 1; }
[ -f "$WF/ci.yml" ] || { echo "FAIL: no $WF/ci.yml" >&2; exit 1; }
to_json "$WF/ui-checks.yml" "$T/ui.json" || { echo "FAIL: ui-checks.yml does not parse" >&2; exit 1; }
to_json "$WF/ci.yml" "$T/ci.json" || { echo "FAIL: ci.yml does not parse" >&2; exit 1; }

if why="$(check_ui "$T/ui.json")"; then pass; else fail "ui-checks.yml: $why"; fi
if why="$(check_ci "$T/ci.json")"; then pass; else fail "ci.yml: $why"; fi

mutant "$WF/ui-checks.yml" 's/types: \[labeled\]/types: [opened, synchronize, reopened, labeled]/' ui-push check_ui
mutant "$WF/ui-checks.yml" "s/github.event.label.name == 'review:approve'/github.event.label.name != ''/" ui-any-label check_ui
mutant "$WF/ui-checks.yml" "s/format('-not-run-{0}', github.run_id)/''/" ui-shared-group check_ui
mutant "$WF/ui-checks.yml" "s/UI checks not run: /UI checks skipped: /" ui-name check_ui
mutant "$WF/ci.yml" "s/    types: \[opened, synchronize, reopened\]/    types: [opened, synchronize, reopened, labeled]/" ci-label check_ci
mutant "$WF/ci.yml" "s/ || (github.event_name == 'pull_request')//" ci-pr-full check_ci

echo "test-ci-triggers: $passes passed, $failures failed"
[ "$failures" -eq 0 ]
