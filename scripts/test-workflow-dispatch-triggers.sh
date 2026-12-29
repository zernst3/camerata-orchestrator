#!/usr/bin/env bash
# script-test-runner: linux
# Agent builds start CI, the UI checks, the script tests and the Red first check with
# `gh workflow run <file> --ref <ref>` (#1345, #1395). GitHub runs the copy of the workflow on that
# ref, and a ref whose copy has no `workflow_dispatch:` trigger refuses the dispatch. CI, the UI
# checks and the script tests run on the agent branch, which starts from this branch. Red first runs
# on the PR's base branch (#1395), so the check that judges a builder's PR is never the builder's
# copy; it takes the PR number and the head sha as inputs. Each of the four workflows here must
# keep the trigger.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
fail() { echo "FAIL: $1" >&2; exit 1; }
for f in ci.yml ui-checks.yml script-tests.yml red-first.yml; do
  p="$here/.github/workflows/$f"
  [ -f "$p" ] || fail "$f is missing"
  # the trigger must sit in the top-level `on:` block, indented two spaces
  awk '/^on:/{on=1; next} on && /^[^ #]/{on=0} on && /^  workflow_dispatch:/{found=1} END{exit !found}' "$p" \
    || fail "$f has no workflow_dispatch trigger in its on: block, so agent builds cannot start it"
done

# red-first.yml takes the two inputs the publish job passes: the PR number and the head sha.
rf="$here/.github/workflows/red-first.yml"
for input in pr head; do
  awk -v want="      $input:" '
    /^on:/ { on = 1; next }
    on && /^[^ #]/ { on = 0 }
    on && /^  workflow_dispatch:/ { disp = 1; next }
    on && disp && /^  [A-Za-z_]+:/ { disp = 0 }
    on && disp && /^    inputs:/ { inp = 1; next }
    on && disp && inp && $0 == want { found = 1 }
    END { exit !found }' "$rf" \
    || fail "red-first.yml workflow_dispatch has no \`$input\` input"
done

# both inputs must be required, so a dispatch with a missing one is refused before a run starts
req="$(awk '
  /^on:/ { on = 1; next }
  on && /^[^ #]/ { on = 0 }
  on && /^  workflow_dispatch:/ { disp = 1; next }
  on && disp && /^  [A-Za-z_]+:/ { disp = 0 }
  on && disp && /^      (pr|head):/ { name = $1 }
  on && disp && /^        required: true/ { n++ }
  END { print n + 0 }' "$rf")"
[ "$req" -eq 2 ] || fail "red-first.yml must mark both dispatch inputs (pr, head) as required, found $req required"
echo "ok: ci.yml, ui-checks.yml, script-tests.yml and red-first.yml can be dispatched; red-first.yml takes pr and head"
