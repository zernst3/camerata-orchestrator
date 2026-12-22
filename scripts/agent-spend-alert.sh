#!/usr/bin/env bash
# Opens ONE issue per alert title, labeled spend-cap, unless an open issue with that title already exists. The owner
# closes it. No amount is ever written: the title names the cap and the body only points at the refused run.
#
# Environment: GH_TOKEN (issues: write) REPO RUN_URL TITLES (titles separated by `;`, from the gate or the spend job's
# output). Only the fixed titles below are accepted; anything else exits 1 and opens nothing.
#   Spend cap reached: <anthropic|openrouter> <day|week>
#   Spend cap reached: subscription count
#   Spend ledger write failed
#   Spend ledger: model without a price
# Tested by scripts/test-agent-spend-check.sh. Kept to bash 3.2.

set -uo pipefail
: "${REPO:?}" "${RUN_URL:?}"
TITLES="${TITLES:-}"
[ -n "$TITLES" ] || exit 0

valid_title() {
  [[ "$1" =~ ^Spend\ cap\ reached:\ (anthropic|openrouter)\ (day|week)$ ]] \
    || [ "$1" = "Spend cap reached: subscription count" ] \
    || [ "$1" = "Spend ledger write failed" ] \
    || [ "$1" = "Spend ledger: model without a price" ]
}

rc=0
set -f
oldifs="$IFS"; IFS=';'
for title in $TITLES; do
  IFS="$oldifs"
  [ -n "$title" ] || { IFS=';'; continue; }
  valid_title "$title" || { echo "agent-spend-alert: '${title}' is not an alert title" >&2; rc=1; IFS=';'; continue; }
  if ! open="$(gh issue list --repo "$REPO" --label spend-cap --state open --limit 200 --json title 2> /dev/null)"; then
    echo "agent-spend-alert: could not list the open spend-cap issues" >&2; rc=1; IFS=';'; continue
  fi
  if printf '%s' "$open" | jq -e --arg t "$title" 'any(.[]; .title == $t)' > /dev/null 2>&1; then
    echo "agent-spend-alert: '${title}' is already open; nothing added"
    IFS=';'; continue
  fi
  gh label create spend-cap --repo "$REPO" --color B60205 --description "A spend cap or the spend ledger needs the owner" > /dev/null 2>&1 || true
  body="A paid pipeline run was refused or could not be recorded. No amounts are written here: the ledger is private. See the run: ${RUN_URL}"$'\n\n'"Close this issue when you have looked at it. While it is open, further refused runs add nothing."
  if gh issue create --repo "$REPO" --title "$title" --label spend-cap --body "$body" > /dev/null; then
    echo "agent-spend-alert: opened '${title}'"
  else
    echo "agent-spend-alert: could not open '${title}'" >&2; rc=1
  fi
  IFS=';'
done
IFS="$oldifs"
exit "$rc"
