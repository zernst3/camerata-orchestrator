#!/usr/bin/env bash
# The decision of the `govern` job in .github/workflows/ci.yml (#1047, #1448): which jobs of this CI
# run are blocking, and whether the run is green. Kept in a scripts/ci-* file so a change to it makes
# every CI scope answer the full suite (scripts/ci-scope.sh), and tested with fixtures by
# scripts/test-ci-govern.sh.
#
# Inputs, from the environment:
#   RESULTS  the job results as JSON: toJSON(needs), one `{"result": ...}` object for each job
#   MODE     what the `scope` job answered (light, full or empty when it was skipped)
#   EVENT    github.event_name
#   REF      github.ref
#
# Three sets of blocking jobs:
#   light    MODE is light AND (a push to claude/** or cloud/**, a workflow_dispatch on agent/**, or a
#            pull_request on its merge ref refs/pull/<number>/merge, #1529):
#            paths, ignores, fmt, clippy, scope and changed-crates must succeed; every other job may
#            be skipped (never failed).
#   full     everything else: every job must succeed, except scope and changed-crates, which may be
#            skipped, and except the heavy informational jobs (rehearsal and export-scale) where they
#            are not meant to run, which may be skipped too. A failed job is always red.
# The heavy jobs are meant to run on feat/gate-*, main, a pull request and a workflow_dispatch; a push
# to feat itself and every other branch skips them. The expression is derived here from EVENT and REF
# (the same four terms as the `if:` of those jobs in ci.yml), so a test can pin it.
#
# Exits 0 when green and 1 when a blocking job is not. Kept to bash 3.2.
set -uo pipefail

results="${RESULTS:?RESULTS is not set}"
mode="${MODE:-}"
event="${EVENT:-}"
ref="${REF:-}"

echo "$results" | jq -r 'to_entries[] | "\(.key): \(.value.result)"' || { echo "::error title=Blocking gates not green::the job results are not readable"; exit 1; }

light=false
if [ "$mode" = light ] && [ "$event" = push ]; then
  case "$ref" in refs/heads/claude/?* | refs/heads/cloud/?*) light=true ;; esac
fi
if [ "$mode" = light ] && [ "$event" = workflow_dispatch ]; then
  case "$ref" in refs/heads/agent/?*) light=true ;; esac
fi
if [ "$mode" = light ] && [ "$event" = pull_request ]; then
  case "$ref" in
    refs/pull/*/merge)
      number="${ref#refs/pull/}"; number="${number%/merge}"
      case "$number" in '' | *[!0-9]*) ;; *) light=true ;; esac ;;
  esac
fi

heavy=false
case "$ref" in refs/heads/feat/gate-*) heavy=true ;; esac
[ "$ref" != refs/heads/main ] || heavy=true
[ "$event" != pull_request ] || heavy=true
[ "$event" != workflow_dispatch ] || heavy=true

if [ "$light" = true ]; then
  echo "Light set (#1047): paths, ignores, fmt, clippy, scope and changed-crates are blocking."
  blocking='["paths","ignores","fmt","clippy","scope","changed-crates"]'
else
  echo "Full suite: every job but scope and changed-crates is blocking."
  blocking="$(echo "$results" | jq -c '[keys[] | select(. != "scope" and . != "changed-crates")]')" || blocking=""
  if [ "$heavy" != true ]; then
    echo "Not at the gate: rehearsal and export-scale are skipped by design, not blocking here."
    blocking="$(echo "$blocking" | jq -c '[.[] | select(. != "rehearsal" and . != "export-scale")]')" || blocking=""
  fi
fi
if [ -z "$blocking" ]; then
  echo "::error title=Blocking gates not green::the list of blocking jobs could not be worked out"
  exit 1
fi
failed="$(echo "$results" | jq -r --argjson blocking "$blocking" '[to_entries[]
  | select(if (.key as $k | $blocking | index($k)) then .value.result != "success"
           else (.value.result != "success" and .value.result != "skipped") end)
  | .key] | join(", ")')" || failed="the job results could not be checked"
if [ -n "$failed" ]; then
  echo "::error title=Blocking gates not green::${failed}"
  exit 1
fi
