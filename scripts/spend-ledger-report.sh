#!/usr/bin/env bash
# The owner's read-only view of the spend ledger: the rolling 24 hour and 7 day totals per provider, in dollars.
#
#   scripts/spend-ledger-report.sh
#
# Run it on your own machine with your own GitHub login (`gh auth login`): it clones the private repository
# zernst3/camerata-spend-ledger (shallow, into a temp folder it deletes), reads every entry and prints. It writes
# nothing to the ledger and never runs in a workflow (the amounts are private: this repository is public).
# SPEND_LEDGER_REMOTE overrides the address (the tests use a local repository). Tested by scripts/test-agent-spend-ledger.sh.
# Kept to bash 3.2.

set -uo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=scripts/agent-spend-lib.sh
. "${here}/agent-spend-lib.sh"
work="$(mktemp -d "${TMPDIR:-/tmp}/spend-report.XXXXXX")" || { echo "no temp folder" >&2; exit 1; }
trap 'rm -rf "$work"' EXIT

if [ "${SPEND_LEDGER_REMOTE}" != "git@github.com:zernst3/camerata-spend-ledger.git" ]; then
  git clone --quiet --depth 1 --branch main -- "$SPEND_LEDGER_REMOTE" "${work}/ledger" > /dev/null 2>&1 || { echo "could not clone the ledger" >&2; exit 1; }
else
  gh repo clone zernst3/camerata-spend-ledger "${work}/ledger" -- --quiet --depth 1 --branch main > /dev/null 2>&1 || { echo "could not clone the ledger: is gh logged in as the owner?" >&2; exit 1; }
fi
entries="$(spend_entries_json "${work}/ledger")" || { echo "an entry in the ledger is not valid JSON" >&2; exit 1; }
now="$(spend_now)"
money() { jq -nr --argjson c "$1" '"$\($c / 100 | floor).\(($c % 100) | tostring | ("0" + .) | .[-2:])"'; }
echo "Spend ledger as of $(jq -nr --argjson t "$now" '$t | todate')"
echo "(dollar amounts are private: keep this output off GitHub)"
for p in anthropic openrouter; do
  w="$(printf '%s' "$entries" | spend_windows "$now" "$p" 1 1 1)" || { echo "the ledger could not be read" >&2; exit 1; }
  n="$(printf '%s' "$entries" | jq --arg p "$p" --argjson now "$now" '[.[] | select(.provider == $p and .auth == "api" and .ts > $now - 86400)] | length')"
  echo "${p}: last 24 hours $(money "$(printf '%s' "$w" | jq -r '.day.total')") (${n} sessions), last 7 days $(money "$(printf '%s' "$w" | jq -r '.week.total')"), largest single run in 7 days $(money "$(printf '%s' "$w" | jq -r '.maxrun')")"
done
w="$(printf '%s' "$entries" | spend_windows "$now" anthropic 1 1 1)"
echo "subscription sessions in the last 24 hours: $(printf '%s' "$w" | jq -r '.sub.count')"
