#!/usr/bin/env bash
# Writes one ledger entry per paid session of a finished run, whatever way it ended. Runs in the spend job of
# agent-build.yml and agent-review.yml, a job that never runs Claude Code or the builder's code and holds the deploy key.
#
# Environment:
#   KIND build | review          PROVIDER anthropic | openrouter        RUN_ID RUN_ATTEMPT (numbers)
#   MODEL                        the model of the run (the builder, the reviewer, or the OpenRouter slug)
#   CRITIC_MODEL                 build only, provider anthropic: the in-job critic's model
#   DIR                          the downloaded output artifact (agent-out or review-out); may be missing
#   PAID                         build only: `true` when the agent job marked that a paid session may have started
#   SUBSCRIPTION_AUTH_PRESENT    true: the sessions are subscription sessions (auth subscription, no dollars)
#   SPEND_LEDGER_DEPLOY_KEY      the key of the private ledger; AGENT_SPEND_CAP_<P>_DAY for a charge with no history
#   GITHUB_OUTPUT                optional: receives spend_alerts=<title;title>
#
# Sessions: a build lists them in DIR/spend/sessions.txt (`build N` and `critic N`, one per claude call the warm loop
# started, numbers-only results in DIR/spend/<kind>-<N>.json); a review has one DIR/result-<i>.json per session.
# A session whose tokens cannot be read (killed, timed out, no result JSON), an output withheld by the key scan, and a
# missing output folder after a paid start are STILL charged: the largest single run's cost for the provider in the
# last 7 days (basis charged-max), or the day cap when there is none (charged-cap). A session that reports a model with
# no price row is charged the same way and raises the alert `Spend ledger: model without a price`.
# One file per session, `entries/<run>-<attempt>-<workflow>-<n>.json`, named so that no two runs collide (a rebase after a
# rejected push never conflicts) and a repeat of this step adds nothing. A failed write exits 1 and raises
# `Spend ledger write failed`: unlogged spend undercounts the caps. Tested by scripts/test-agent-spend-ledger.sh. Bash 3.2.

set -uo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=scripts/agent-spend-lib.sh
. "${here}/agent-spend-lib.sh"

work=""
cleanup() { spend_key_cleanup; [ -z "$work" ] || rm -rf "$work"; }
trap cleanup EXIT
alerts=""
add_alert() { case ";${alerts};" in *";$1;"*) ;; *) if [ -z "$alerts" ]; then alerts="$1"; else alerts="${alerts};$1"; fi ;; esac; }
die() { # <message>: the write failed
  echo "agent-spend-append: $1" >&2
  add_alert "Spend ledger write failed"
  spend_emit_alerts "$alerts"
  exit 1
}

KIND="${KIND:-}"; PROVIDER="${PROVIDER:-}"; MODEL="${MODEL:-}"; CRITIC_MODEL="${CRITIC_MODEL:-}"
RUN_ID="${RUN_ID:-}"; RUN_ATTEMPT="${RUN_ATTEMPT:-1}"; DIR="${DIR:-}"; PAID="${PAID:-}"
case "$KIND" in build | review) ;; *) die "KIND must be build or review" ;; esac
case "$PROVIDER" in anthropic | openrouter) ;; *) die "PROVIDER must be anthropic or openrouter" ;; esac
[[ "$RUN_ID" =~ ^[0-9]{1,15}$ ]] && [[ "$RUN_ATTEMPT" =~ ^[0-9]{1,4}$ ]] || die "RUN_ID and RUN_ATTEMPT must be numbers"
[[ "$MODEL" =~ ^[A-Za-z0-9._/:-]{1,80}$ ]] || die "MODEL is not a plain name"
auth=api
if [ "${SUBSCRIPTION_AUTH_PRESENT:-false}" = true ] && [ "$PROVIDER" = anthropic ]; then auth=subscription; fi

# The sessions: lines of `<workflow> <number> <file or -> <model>`.
sessions=""
add_session() { sessions="${sessions}$1 $2 $3 $4"$'\n'; }
dir_empty() { [ ! -d "$DIR" ] || [ -z "$(ls -A "$DIR" 2> /dev/null)" ]; }
if [ "$KIND" = build ]; then
  if [ -e "${DIR}/withheld.txt" ]; then
    add_session build 1 - "$MODEL"
  elif [ -f "${DIR}/spend/sessions.txt" ]; then
    while IFS= read -r line; do
      [[ "$line" =~ ^(build|critic)\ ([0-9]{1,3})$ ]] || continue
      w="${BASH_REMATCH[1]}"; n="${BASH_REMATCH[2]}"
      m="$MODEL"
      if [ "$w" = critic ] && [ "$PROVIDER" = anthropic ] && [ -n "$CRITIC_MODEL" ]; then m="$CRITIC_MODEL"; fi
      add_session "$w" "$n" "${DIR}/spend/${w}-${n}.json" "$m"
    done < "${DIR}/spend/sessions.txt"
  elif [ "$PAID" = true ] || dir_empty; then
    add_session build 1 - "$MODEL"
  fi
else
  rw=paid-review; [ "$PROVIDER" != openrouter ] || rw=pre-review
  if [ -e "${DIR}/withheld.txt" ]; then
    add_session "$rw" 1 - "$MODEL"
  else
    for f in "$DIR"/result-*.json; do
      [ -f "$f" ] || continue
      n="${f##*/result-}"; n="${n%.json}"
      [[ "$n" =~ ^[0-9]{1,3}$ ]] || continue
      add_session "$rw" "$n" "$f" "$MODEL"
    done
    if [ -z "$sessions" ] && dir_empty; then add_session "$rw" 1 - "$MODEL"; fi
  fi
fi
if [ -z "$sessions" ]; then echo "agent-spend-append: no paid session to record"; exit 0; fi

spend_key_setup || die "SPEND_LEDGER_DEPLOY_KEY is missing or empty"
work="$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/spend-write.XXXXXX")" || die "no temp folder"
spend_ledger_clone "${work}/ledger" || die "could not clone the ledger"
ledger="${work}/ledger"
now="$(spend_now)"
at="$(jq -nr --argjson t "$now" '$t | todate')"
entries="$(spend_entries_json "$ledger")" || die "an entry in the ledger is not valid JSON"
maxrun="$(printf '%s' "$entries" | spend_windows "$now" "$PROVIDER" 1 1 1 | jq -r '.maxrun')" || die "the ledger could not be read for a charge"
[[ "$maxrun" =~ ^[0-9]+$ ]] || die "the ledger could not be read for a charge"
charge_cents=""
charge_basis=""
if [ "$maxrun" -gt 0 ]; then
  charge_cents="$maxrun"; charge_basis=charged-max
else
  upper="$(printf '%s' "$PROVIDER" | tr '[:lower:]' '[:upper:]')"
  var="AGENT_SPEND_CAP_${upper}_DAY"
  if charge_cents="$(spend_cap_cents "${!var-}")"; then charge_basis=charged-cap; else charge_cents=""; fi
fi

written=0
while IFS=' ' read -r w n file m; do
  [ -n "$w" ] || continue
  cost='{"ok":false}'
  if [ "$file" != - ]; then cost="$("${here}/agent-spend-cost.sh" "$PROVIDER" "$m" "$file")" || cost='{"ok":false}'; fi
  ok="$(printf '%s' "$cost" | jq -r '.ok and ((.unpriced | length) == 0)')"
  [ "$(printf '%s' "$cost" | jq -r '(.unpriced // []) | length')" = 0 ] || add_alert "Spend ledger: model without a price"
  if [ "$ok" = true ]; then
    cents="$(printf '%s' "$cost" | jq -r '.cost_cents')"; basis=computed
  else
    [ -n "$charge_cents" ] || die "a session could not be priced and the day cap for ${PROVIDER} is not a positive number to charge instead"
    cents="$charge_cents"; basis="$charge_basis"
  fi
  tokens="$(printf '%s' "$cost" | jq -c '.tokens // {input: 0, output: 0, cache_read: 0, cache_write: 0}')"
  name="${RUN_ID}-${RUN_ATTEMPT}-${w}-${n}.json"
  [ ! -e "${ledger}/entries/${name}" ] || continue
  jq -n --argjson ts "$now" --arg at "$at" --arg w "$w" --arg p "$PROVIDER" --arg m "$m" --arg a "$auth" \
    --argjson run "$RUN_ID" --argjson att "$RUN_ATTEMPT" --argjson tok "$tokens" --argjson c "$cents" --arg b "$basis" \
    '{v: 1, ts: $ts, at: $at, workflow: $w, provider: $p, model: $m, auth: $a, run_id: $run, attempt: $att, tokens: $tok, cost_cents: $c, basis: $b}' \
    > "${ledger}/entries/${name}" || die "could not write an entry"
  written=$((written + 1))
done <<< "$sessions"

git -C "$ledger" add -A entries || die "could not stage the entries"
if git -C "$ledger" diff --cached --quiet; then
  echo "agent-spend-append: these sessions are already in the ledger"
else
  git -C "$ledger" commit --quiet -m "spend: run ${RUN_ID} attempt ${RUN_ATTEMPT} (${written} session entries)" || die "could not commit the entries"
  spend_ledger_push_retry "$ledger" || die "could not push the entries after ${SPEND_PUSH_ATTEMPTS:-8} attempts"
  echo "agent-spend-append: recorded ${written} session entries"
fi
spend_emit_alerts "$alerts"
exit 0
