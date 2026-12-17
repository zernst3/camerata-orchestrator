#!/usr/bin/env bash
# Agent builds start CI, the UI checks and the script tests on their own branch with
# `gh workflow run <file> --ref <agent branch>` (#1345). GitHub runs the copy of the workflow on that
# ref, and a ref whose copy has no `workflow_dispatch:` trigger refuses the dispatch. Agent branches
# start from this branch, so each of the three workflows here must keep the trigger.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
fail() { echo "FAIL: $1" >&2; exit 1; }
for f in ci.yml ui-checks.yml script-tests.yml; do
  p="$here/.github/workflows/$f"
  [ -f "$p" ] || fail "$f is missing"
  # the trigger must sit in the top-level `on:` block, indented two spaces
  awk '/^on:/{on=1; next} on && /^[^ #]/{on=0} on && /^  workflow_dispatch:/{found=1} END{exit !found}' "$p" \
    || fail "$f has no workflow_dispatch trigger in its on: block, so agent builds cannot start it"
done
echo "ok: ci.yml, ui-checks.yml and script-tests.yml can be dispatched on an agent branch"
