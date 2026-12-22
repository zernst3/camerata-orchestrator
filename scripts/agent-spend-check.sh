#!/usr/bin/env bash
# The spend cap check of the gates: refuses a run that would pass a cap, before any paid session starts.
#
# Environment (set by the gate step of a workflow, never interpolated into a shell line there):
#   PROVIDER                      anthropic or openrouter
#   MODELS                        space separated: every model the run can use (builder, critic, reviewer)
#   SPEND_LEDGER_DEPLOY_KEY       the read and write key of the private ledger repository; missing or empty refuses
#   AGENT_SPEND_CAP_<ANTHROPIC|OPENROUTER>_<DAY|WEEK>   the dollar caps (repository secrets); unset or not a positive
#                                 number with at most two decimals refuses. There is no default.
#   AGENT_SUBSCRIPTION_REVIEW_CAP the count cap (repository variable); empty means 25
#   SUBSCRIPTION_AUTH_PRESENT     true when this run is authenticated with the owner's subscription (presence only)
#   GITHUB_OUTPUT                 optional: receives spend_alerts=<title;title> when a cap is reached
#
# Every refusal prints one line to stderr and exits 1. A cap refusal reads
# `spend cap reached: <provider> <day|week>, resets at <UTC time>` (or `subscription count`): the cap and the time,
# never a total or a cap value. A refusal writes nothing else: no ledger entry, no file, no label.
#
# "Would pass the cap": the window total so far plus the largest single run's cost for the provider in the last
# 7 days (zero with no history) is above the cap. Subscription runs are capped by the count of their sessions in the
# last 24 hours only, never in dollars. Order: inputs, price rows, key, caps, then the ledger is read.
# Tested by scripts/test-agent-spend-check.sh. Kept to bash 3.2.

set -uo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=scripts/agent-spend-lib.sh
. "${here}/agent-spend-lib.sh"
prices="${here}/../ci/spend/prices.json"

work=""
cleanup() { spend_key_cleanup; [ -z "$work" ] || rm -rf "$work"; }
trap cleanup EXIT
refuse() { echo "agent-spend-check: refused: $1" >&2; exit 1; }

PROVIDER="${PROVIDER:-}"; MODELS="${MODELS:-}"
case "$PROVIDER" in anthropic | openrouter) ;; *) refuse "provider must be anthropic or openrouter" ;; esac
[ -n "$MODELS" ] || refuse "no model to check"
for m in $MODELS; do
  [[ "$m" =~ ^[A-Za-z0-9._/:-]{1,80}$ ]] || refuse "a model name is not a plain name"
  jq -e --arg p "$PROVIDER" --arg m "$m" '.[$p][$m] | type == "object" and (.input | type == "number") and (.output | type == "number")' "$prices" > /dev/null 2>&1 \
    || refuse "model '${m}' has no price row for ${PROVIDER} in ci/spend/prices.json, so its spend cannot be counted"
done
[ -n "${SPEND_LEDGER_DEPLOY_KEY:-}" ] || refuse "SPEND_LEDGER_DEPLOY_KEY is missing or empty, so the ledger cannot be read"

mode=api
if [ "${SUBSCRIPTION_AUTH_PRESENT:-false}" = true ] && [ "$PROVIDER" = anthropic ]; then mode=subscription; fi
day_cents=0; week_cents=0; sub_cap=25
if [ "$mode" = api ]; then
  upper="$(printf '%s' "$PROVIDER" | tr '[:lower:]' '[:upper:]')"
  for w in DAY WEEK; do
    var="AGENT_SPEND_CAP_${upper}_${w}"
    val="${!var-}"
    cents="$(spend_cap_cents "$val")" || refuse "${var} is not set to a positive number of dollars"
    if [ "$w" = DAY ]; then day_cents="$cents"; else week_cents="$cents"; fi
  done
else
  sub_cap="${AGENT_SUBSCRIPTION_REVIEW_CAP:-25}"
  [[ "$sub_cap" =~ ^[0-9]{1,6}$ ]] && [ "$sub_cap" -ge 1 ] || refuse "AGENT_SUBSCRIPTION_REVIEW_CAP must be a whole number above 0"
fi

spend_key_setup || refuse "the deploy key file could not be written"
work="$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/spend-read.XXXXXX")" || refuse "no temp folder"
spend_ledger_clone "${work}/ledger" || refuse "could not read the ledger (the clone failed)"
entries="$(spend_entries_json "${work}/ledger")" || refuse "could not read the ledger (an entry file is not valid JSON)"
now="$(spend_now)"
win="$(printf '%s' "$entries" | spend_windows "$now" "$PROVIDER" "$day_cents" "$week_cents" "$sub_cap")" || refuse "could not read the ledger (an entry has no time, cost, provider, auth or run)"

alerts=""
reached() { # <label> <reset epoch or null> <alert title>
  local at
  if [ "$2" = null ]; then at="never (one run alone would pass this cap, so it needs a higher cap)"; else at="$(jq -nr --argjson t "$2" '$t | todate')"; fi
  echo "spend cap reached: $1, resets at ${at}" >&2
  if [ -z "$alerts" ]; then alerts="$3"; else alerts="${alerts};$3"; fi
}
if [ "$mode" = api ]; then
  [ "$(printf '%s' "$win" | jq -r '.day.refused')" != true ] || reached "${PROVIDER} day" "$(printf '%s' "$win" | jq -r '.day.reset')" "Spend cap reached: ${PROVIDER} day"
  [ "$(printf '%s' "$win" | jq -r '.week.refused')" != true ] || reached "${PROVIDER} week" "$(printf '%s' "$win" | jq -r '.week.reset')" "Spend cap reached: ${PROVIDER} week"
else
  [ "$(printf '%s' "$win" | jq -r '.sub.refused')" != true ] || reached "subscription count" "$(printf '%s' "$win" | jq -r '.sub.reset')" "Spend cap reached: subscription count"
fi
if [ -n "$alerts" ]; then
  spend_emit_alerts "$alerts"
  exit 1
fi
echo "agent-spend-check: passed (${PROVIDER}, ${mode} mode, every model has a price row)"
