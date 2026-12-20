#!/usr/bin/env bash
# Reads one review section and prints the label it earns: review:approve or review:changes.
#
#   scripts/agent-review-verdict.sh <section.md>
#
# A section must hold exactly ONE verdict line, alone on its line:
#   VERDICT: APPROVE            -> review:approve
#   VERDICT: CHANGES <n>        -> review:changes (n is a whole number of 1 or more)
# Anything else (no verdict, two verdicts, CHANGES 0, a verdict with extra words) exits 1 and prints
# nothing: the caller then posts no label, so a review that did not finish cannot look approved.
# The text is untrusted model output; it is only matched, never run. Tested by
# scripts/test-agent-review.sh. Kept to bash 3.2.

set -uo pipefail
[ "$#" -eq 1 ] || { echo "usage: $0 <section.md>" >&2; exit 2; }
section="$1"
[ -s "$section" ] || { echo "agent-review-verdict: empty or missing section" >&2; exit 1; }

lines="$(grep -E '^[[:space:]]*VERDICT:' "$section" | tr -d '\r' || true)"
[ -n "$lines" ] || { echo "agent-review-verdict: no VERDICT line" >&2; exit 1; }
[ "$(printf '%s\n' "$lines" | wc -l | tr -d ' ')" -eq 1 ] || { echo "agent-review-verdict: more than one VERDICT line" >&2; exit 1; }
if [ "$lines" = "VERDICT: APPROVE" ]; then
  echo "review:approve"
  exit 0
fi
if [[ "$lines" =~ ^VERDICT:\ CHANGES\ ([0-9]{1,4})$ ]] && [ "$((10#${BASH_REMATCH[1]}))" -ge 1 ]; then
  echo "review:changes"
  exit 0
fi
echo "agent-review-verdict: the VERDICT line is not APPROVE or CHANGES <n>" >&2
exit 1
