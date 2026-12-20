#!/usr/bin/env bash
# When each CI workflow on main runs, and what it runs (#1529). A pull request push runs the light
# set only; the full suite runs after a merge and by hand. main has no ui-checks.yml: the UI checks
# live on the integration branch, whose copy of this test also pins their triggers.
#
#   scripts/test-ci-triggers.sh
#
# The workflow file is read as YAML (ruby, or python3 with yaml), and scripts/workflow-sim.py
# evaluates its `on:` filters, its concurrency block and each job's `if:` for one event at a time,
# the way GitHub does (the subset of the expression language the files use; an expression it cannot
# read fails the test). The rules for ci.yml:
#
#     5. a pull request push (opened, synchronize, reopened) into main starts a run whose `scope`
#        job runs, so scripts/ci-scope.sh can answer light (tested by scripts/test-ci-scope.sh); a
#        newer push cancels the PR's older run;
#     6. a label starts no CI run at all (a run with every job skipped would read as green);
#     7. unchanged: a push to main or fix/** and a run started by hand do not run `scope` (the full
#        suite).
#
# (Rules 1 to 4 are the UI checks rules of the integration branch's copy.) A mutant self-check runs
# too: each rule is checked against a copy of the file with that rule broken, and must fail there.
# Leaves nothing behind. Kept to bash 3.2.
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

PUSH_FEAT='{"event":"push","branch":"feat/audit-report-export"}'
PR_APPROVE='{"event":"pull_request","action":"labeled","pr":7,"base":"main","label":"review:approve","run_id":"501"}'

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
  for ev in '{"event":"push","branch":"main"}' '{"event":"push","branch":"fix/1-x"}' '{"event":"workflow_dispatch","branch":"main"}'; do
    s="$(sim "$f" "$ev")" || { echo "rule 7: the simulation failed"; return 1; }
    [ "$(q "$s" '.starts and (.jobs.scope | not)')" = true ] || { echo "rule 7: $(q "$ev" '.event + " on " + .branch') does not run the full suite"; return 1; }
  done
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

[ -f "$WF/ci.yml" ] || { echo "FAIL: no $WF/ci.yml" >&2; exit 1; }
to_json "$WF/ci.yml" "$T/ci.json" || { echo "FAIL: ci.yml does not parse" >&2; exit 1; }

if why="$(check_ci "$T/ci.json")"; then pass; else fail "ci.yml: $why"; fi

mutant "$WF/ci.yml" "s/    types: \[opened, synchronize, reopened\]/    types: [opened, synchronize, reopened, labeled]/" ci-label check_ci
mutant "$WF/ci.yml" "s/^    if: (github.event_name == 'pull_request')\$/    if: false/" ci-pr-full check_ci

echo "test-ci-triggers: $passes passed, $failures failed"
[ "$failures" -eq 0 ]
