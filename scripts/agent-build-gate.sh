#!/usr/bin/env bash
# The gate of the agent-build workflow: nothing spends money until this passes.
#
# Reads the environment (set by .github/workflows/agent-build.yml, never interpolated into a shell
# line there):
#   REPO               owner/name
#   ISSUE              the issue number
#   ACTOR              github.actor, the account that dispatched the run
#   TRIGGERING_ACTOR   github.triggering_actor (differs from ACTOR on a re-run by someone else)
#   MODEL BASE MAX_TURNS MAX_BUDGET_USD   the dispatch inputs, validated here
#   MAX_COST_USD       the real cost cap of an openrouter run (default 2, at most 10); see docs/AGENT_BUILDS.md
#   PROVIDER           anthropic (default) or openrouter
#   OPENROUTER_MODEL   a deepseek/ slug; required with openrouter, must be empty with anthropic
#   OUT_DIR            folder to write brief.md into
#   OWNER, LABEL, REFINED_LABEL   optional; default zernst3, agent-build and refined
#
# Passes only when the issue (not a pull request) is open, its author is OWNER, it carries LABEL
# and REFINED_LABEL (only collaborators can add labels; refined means the PO refined the body) and both actors are OWNER. The brief is the issue BODY and
# nothing else: this script asks GitHub for the issue itself and never for its comments, because
# anyone can comment on a public repository and a comment is a prompt-injection path.
#
# Tested by scripts/test-agent-build-gate.sh, which stubs gh. Kept to bash 3.2.

set -euo pipefail

owner="${OWNER:-zernst3}"
label="${LABEL:-agent-build}"
refined_label="${REFINED_LABEL:-refined}"
: "${REPO:?}" "${ISSUE:?}" "${ACTOR:?}" "${TRIGGERING_ACTOR:?}" "${MODEL:?}" "${BASE:?}"
: "${MAX_TURNS:?}" "${MAX_BUDGET_USD:?}" "${OUT_DIR:?}"

refuse() {
  echo "agent-build-gate: refused: $1" >&2
  exit 1
}

# Inputs first: they are only ever used as data, but a bad value is a typo or an attack. Every
# one is checked as a WHOLE string on one line: a pattern matched line by line would let a second
# line through.
one_line() { # name value
  case "$2" in *$'\n'* | *$'\r'*) refuse "$1 must be one line" ;; esac
}
one_line issue "$ISSUE"; one_line model "$MODEL"; one_line base "$BASE"
one_line max_turns "$MAX_TURNS"; one_line max_budget_usd "$MAX_BUDGET_USD"
SMOKE="${SMOKE:-false}"; one_line smoke "$SMOKE"
# Unset means anthropic (an older caller); set but empty or odd is refused below.
PROVIDER="${PROVIDER-anthropic}"; one_line provider "$PROVIDER"
OPENROUTER_MODEL="${OPENROUTER_MODEL:-}"; one_line openrouter_model "$OPENROUTER_MODEL"
[[ "$ISSUE" =~ ^[0-9]{1,9}$ ]] || refuse "the issue must be a number"
[[ "$MAX_TURNS" =~ ^[0-9]{1,4}$ ]] || refuse "max_turns must be a whole number"
[ "$MAX_TURNS" -ge 1 ] && [ "$MAX_TURNS" -le 1000 ] || refuse "max_turns must be 1 to 1000"
case "$MODEL" in
  claude-sonnet-5-5 | claude-haiku-5-5) ;;
  *) refuse "model '$MODEL' is not on the allowed list" ;;
esac
case "$PROVIDER" in
  anthropic)
    [ -z "$OPENROUTER_MODEL" ] || refuse "openrouter_model must be empty when provider is anthropic"
    ;;
  openrouter)
    # Only DeepSeek slugs: a whole-string match, so a second line or a stray character fails.
    [[ "$OPENROUTER_MODEL" =~ ^deepseek/[a-z0-9][a-z0-9._:-]{0,80}$ ]] \
      || refuse "openrouter_model must be a deepseek/ slug (lowercase letters, digits, . _ : -)"
    ;;
  *) refuse "provider must be anthropic or openrouter" ;;
esac
case "$SMOKE" in true | false) ;; *) refuse "smoke must be true or false" ;; esac
# A dollar amount with at most two decimals, above 0 and at most the $50 ceiling.
[[ "$MAX_BUDGET_USD" =~ ^[0-9]{1,3}(\.[0-9]{1,2})?$ ]] || refuse "max_budget_usd must be a plain dollar amount"
if [ "$(awk -v b="$MAX_BUDGET_USD" 'BEGIN { print (b > 50 || b <= 0) ? 1 : 0 }')" -eq 1 ]; then
  refuse "max_budget_usd must be above 0 and at most 50"
fi
# The real cost cap (openrouter runs only use it): a plain amount above 0 and at most 10.
MAX_COST_USD="${MAX_COST_USD:-2}"; one_line max_cost_usd "$MAX_COST_USD"
[[ "$MAX_COST_USD" =~ ^[0-9]{1,2}(\.[0-9]{1,2})?$ ]] || refuse "max_cost_usd must be a plain dollar amount"
if [ "$(awk -v b="$MAX_COST_USD" 'BEGIN { print (b > 10 || b <= 0) ? 1 : 0 }')" -eq 1 ]; then
  refuse "max_cost_usd must be above 0 and at most 10"
fi
# The base: a plain branch name, never a refs/ or heads/ spelling, never main, never with '..'.
[[ "$BASE" =~ ^[A-Za-z0-9][A-Za-z0-9._/-]{0,100}$ ]] || refuse "base '$BASE' is not a plain branch name"
case "$BASE" in
  *..* | */ | *//* | *.lock | refs/* | heads/* | */refs/heads/*) refuse "base '$BASE' is not a plain branch name" ;;
  main | master) refuse "base may not be $BASE" ;;
esac

[ "$ACTOR" = "$owner" ] || refuse "the actor who dispatched this run is not $owner"
[ "$TRIGGERING_ACTOR" = "$owner" ] || refuse "the triggering actor of this run is not $owner"

# The base must be a real branch: one call, and the resolved name must be the name given.
resolved="$(gh api "repos/${REPO}/git/ref/heads/${BASE}" 2> /dev/null | jq -r '.ref // empty' || true)"
[ "$resolved" = "refs/heads/${BASE}" ] || refuse "base '$BASE' is not a branch of ${REPO}"

# The issue itself, one call. Never the comments.
issue_json="$(gh api "repos/${REPO}/issues/${ISSUE}")" || refuse "could not read issue #${ISSUE}"

if [ "$(printf '%s' "$issue_json" | jq 'has("pull_request")')" = true ]; then
  refuse "#${ISSUE} is a pull request, not an issue"
fi
[ "$(printf '%s' "$issue_json" | jq -r '.state')" = open ] || refuse "issue #${ISSUE} is not open"
author="$(printf '%s' "$issue_json" | jq -r '.user.login')"
[ "$author" = "$owner" ] || refuse "the author of issue #${ISSUE} is not $owner"
if ! printf '%s' "$issue_json" | jq -e --arg l "$label" '[.labels[].name] | index($l) != null' > /dev/null; then
  refuse "issue #${ISSUE} does not carry the label $label"
fi
if ! printf '%s' "$issue_json" | jq -e --arg l "$refined_label" '[.labels[].name] | index($l) != null' > /dev/null; then
  refuse "issue #${ISSUE} does not carry the label $refined_label: the PO refines the body first, because the body is the whole brief"
fi
body="$(printf '%s' "$issue_json" | jq -r '.body // empty')"
[ -n "$body" ] || refuse "issue #${ISSUE} has no body, so there is no brief"

mkdir -p "$OUT_DIR"
printf '%s\n' "$body" > "${OUT_DIR}/brief.md"
echo "agent-build-gate: passed for issue #${ISSUE} (author, labels and actor checked; brief is the issue body)"
