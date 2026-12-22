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
#   PRS GROUP                    review only: the PRs and the group flag, to count the sessions when the artifact is missing
#   GITHUB_OUTPUT                optional: receives spend_alerts=<title;title>
#
# Sessions: both kinds list them in DIR/spend/sessions.txt, written BEFORE each claude call starts (`build N` and `critic N` for
# a build, `review N` for a review) with a numbers-only file DIR/spend/<kind>-<N>.json that is created empty before the call and
# filled after it by scripts/agent-spend-numbers.sh (tokens only, no cost). A session killed at any point after it was listed
# keeps its empty or partial file and is charged. The review's result-<i>.json is never read here: the strip may delete it.
# A session whose tokens cannot be read (killed, timed out, no result JSON), an output withheld by the key scan, and a
# missing output folder after a paid start are STILL charged: the largest single run's cost for the provider in the
# last 7 days (basis charged-max), or the day cap when there is none (charged-cap, the smallest fallback there is). The charge is
# made ONCE per run, on its first unreadable session; the run's other unreadable sessions get a zero entry (charged-covered),
# and no charged entry ever counts as the largest run (scripts/agent-spend-windows.jq). A session that reports a model with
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
critic_model() { if [ "$PROVIDER" = anthropic ] && [ -n "$CRITIC_MODEL" ]; then echo "$CRITIC_MODEL"; else echo "$MODEL"; fi; }
# How many sessions the run could have started when the artifact cannot say (missing, or withheld by the key scan): a build
# runs at most BUILD_MAX_PASSES builder passes (LOOP_MAX_PASSES of scripts/agent-build-loop.sh) and one critic after each; a
# review runs one session per unit (all the PRs in one session with GROUP=true, else one per PR, at most four). Every one of
# them is charged: an overcount is safe, a session left out fails open.
BUILD_MAX_PASSES=3
unknown_build() { local k=1; while [ "$k" -le "$BUILD_MAX_PASSES" ]; do add_session build "$k" - "$MODEL"; add_session critic "$k" - "$(critic_model)"; k=$((k + 1)); done; }
review_units() {
  local n=1 w
  if [ "${GROUP:-}" != true ] && [[ "${PRS:-}" =~ ^[0-9\ ]{1,40}$ ]]; then
    n=0; for w in $PRS; do n=$((n + 1)); done
    [ "$n" -ge 1 ] || n=1
    [ "$n" -le 4 ] || n=4
  fi
  echo "$n"
}
unknown_review() { local k=1 u; u="$(review_units)"; while [ "$k" -le "$u" ]; do add_session "$rw" "$k" - "$MODEL"; k=$((k + 1)); done; }
if [ "$KIND" = build ]; then
  if [ -e "${DIR}/withheld.txt" ]; then
    unknown_build
  elif [ -f "${DIR}/spend/sessions.txt" ]; then
    while IFS= read -r line; do
      [[ "$line" =~ ^(build|critic)\ ([0-9]{1,3})$ ]] || continue
      w="${BASH_REMATCH[1]}"; n="${BASH_REMATCH[2]}"
      add_session "$w" "$n" "${DIR}/spend/${w}-${n}.json" "$([ "$w" = critic ] && critic_model || echo "$MODEL")"
    done < "${DIR}/spend/sessions.txt"
  elif [ "$PAID" = true ] && dir_empty; then
    unknown_build
  elif [ "$PAID" = true ] || dir_empty; then
    add_session build 1 - "$MODEL"
  fi
else
  rw=paid-review; [ "$PROVIDER" != openrouter ] || rw=pre-review
  if [ -e "${DIR}/withheld.txt" ]; then
    unknown_review
  elif [ -f "${DIR}/spend/sessions.txt" ]; then
    # One numbers-only file per session, written by the review job before the session started (empty until it ended): a
    # session that died at any point has a file and is charged. The result-<i>.json of the artifact is never read.
    while IFS= read -r line; do
      [[ "$line" =~ ^review\ ([0-9]{1,3})$ ]] || continue
      n="${BASH_REMATCH[1]}"
      add_session "$rw" "$n" "${DIR}/spend/review-${n}.json" "$MODEL"
    done < "${DIR}/spend/sessions.txt"
  elif dir_empty; then
    unknown_review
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

# A brand new ledger repository has no entries folder (git keeps no empty folder): create it.
mkdir -p "${ledger}/entries" || die "could not create the entries folder"
written=0
covered=0 # 1 once this run's one charge for unreadable sessions is written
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
    # The run is charged the largest run ONCE, however many of its sessions are unreadable: the others get a zero entry.
    if [ "$covered" = 0 ]; then cents="$charge_cents"; basis="$charge_basis"; covered=1; else cents=0; basis=charged-covered; fi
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
