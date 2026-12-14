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
#   OUT_DIR            folder to write brief.md into
#   OWNER, LABEL       optional; default zernst3 and agent-build
#
# Passes only when the issue (not a pull request) is open, its author is OWNER, it carries LABEL
# (only collaborators can add labels) and both actors are OWNER. The brief is the issue BODY and
# nothing else: this script asks GitHub for the issue itself and never for its comments, because
# anyone can comment on a public repository and a comment is a prompt-injection path.
#
# Tested by scripts/test-agent-build-gate.sh, which stubs gh. Kept to bash 3.2.

set -euo pipefail

owner="${OWNER:-zernst3}"
label="${LABEL:-agent-build}"
: "${REPO:?}" "${ISSUE:?}" "${ACTOR:?}" "${TRIGGERING_ACTOR:?}" "${MODEL:?}" "${BASE:?}"
: "${MAX_TURNS:?}" "${MAX_BUDGET_USD:?}" "${OUT_DIR:?}"

refuse() {
  echo "agent-build-gate: refused: $1" >&2
  exit 1
}

# Inputs first: they are only ever used as data, but a bad value is a typo or an attack.
case "$ISSUE" in '' | *[!0-9]*) refuse "the issue must be a number, not '$ISSUE'" ;; esac
case "$MAX_TURNS" in '' | *[!0-9]*) refuse "max_turns must be a whole number" ;; esac
[ "$MAX_TURNS" -ge 1 ] && [ "$MAX_TURNS" -le 1000 ] || refuse "max_turns must be 1 to 1000"
case "$MODEL" in
  claude-sonnet-5-5 | claude-haiku-5-5) ;;
  *) refuse "model '$MODEL' is not on the allowed list" ;;
esac
# A dollar amount with at most two decimals, and a hard ceiling of $50 whatever the input says.
if ! printf '%s' "$MAX_BUDGET_USD" | grep -Eq '^[0-9]+(\.[0-9]{1,2})?$'; then
  refuse "max_budget_usd must be a dollar amount"
fi
if [ "$(printf '%s\n' "$MAX_BUDGET_USD" | awk '{ print ($1 > 50 || $1 <= 0) ? 1 : 0 }')" -eq 1 ]; then
  refuse "max_budget_usd must be above 0 and at most 50"
fi
# The base branch the work is built on and the PR is opened against: a plain branch name, never
# main (an agent PR into main is the owner's call, not a dispatch input) and never with '..'.
if ! printf '%s' "$BASE" | grep -Eq '^[A-Za-z0-9._][A-Za-z0-9._/-]*$' || printf '%s' "$BASE" | grep -q '\.\.'; then
  refuse "base '$BASE' is not a plain branch name"
fi
[ "$BASE" != main ] || refuse "base may not be main"

[ "$ACTOR" = "$owner" ] || refuse "the actor who dispatched this run is not $owner"
[ "$TRIGGERING_ACTOR" = "$owner" ] || refuse "the triggering actor of this run is not $owner"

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
body="$(printf '%s' "$issue_json" | jq -r '.body // empty')"
[ -n "$body" ] || refuse "issue #${ISSUE} has no body, so there is no brief"

mkdir -p "$OUT_DIR"
printf '%s\n' "$body" > "${OUT_DIR}/brief.md"
echo "agent-build-gate: passed for issue #${ISSUE} (author, label and actor checked; brief is the issue body)"
