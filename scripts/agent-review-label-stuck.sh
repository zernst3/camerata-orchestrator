#!/usr/bin/env bash
# Labels the issues whose pre-review loop hit the safety cap with prereview-stuck (#1420).
# Runs in its own job with issues: write and no model key, after a gate that refused at the cap.
#
# Environment: REPO and ISSUES (issue numbers, space separated, written by the gate as stuck_issues).
# Every token must be a whole number; anything else refuses and labels nothing. Kept to bash 3.2.
# Tested by scripts/test-agent-review.sh (gh stubbed).

set -euo pipefail
: "${REPO:?}" "${ISSUES:?}"

issues=""
for i in $ISSUES; do
  [[ "$i" =~ ^[0-9]{1,9}$ ]] || { echo "agent-review-label-stuck: '$i' is not an issue number" >&2; exit 2; }
  issues="${issues} ${i}"
done

gh api -X POST "repos/${REPO}/labels" -f "name=prereview-stuck" > /dev/null 2>&1 || true
for i in $issues; do
  gh api -X POST "repos/${REPO}/issues/${i}/labels" -f "labels[]=prereview-stuck" > /dev/null
  echo "labeled #${i} prereview-stuck"
done
