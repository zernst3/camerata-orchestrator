#!/usr/bin/env bash
# Cancels the queued and running workflow runs of a closed pull request's head branch.
# The shell of .github/workflows/cancel-on-close.yml. Environment:
#   REPO         owner/name
#   HEAD_REF     the closed pull request's head branch
#   THIS_RUN     this workflow run's own id (never cancelled)
#   CLOSED_AT    the pull request's closed_at time (UTC, ISO 8601)
#   PR_NUMBER    the pull request's number
#   MERGED       true or false (github.event.pull_request.merged)
#   GH_TOKEN     a token with actions: write
#
# A run is cancelled only when ALL hold: the branch is not main, the integration line or a gate
# branch; the pull request is still closed (close then reopen is the way to start CI on an agent PR,
# and the reopened PR's fresh runs must live); no other open pull request has this head branch; the
# run belongs to this repository (a fork can reuse the branch name); and it was created at or before
# closed_at (a later run belongs to a later push or reopen). A merged pull request cannot be
# reopened, so every event's runs are cancelled. A close without merge can be reopened, and a
# reopen restarts only pull_request workflows, so runs of the push event (the full suite of a pull
# request into the integration branch) are left alone then. Tested by
# scripts/test-ci-cancel-on-close.sh (gh stubbed). Kept to bash 3.2.

set -euo pipefail
: "${REPO:?}" "${HEAD_REF:?}" "${THIS_RUN:?}" "${CLOSED_AT:?}" "${PR_NUMBER:?}" "${MERGED:?}"
[[ "$PR_NUMBER" =~ ^[0-9]{1,9}$ ]] || { echo "bad pull request number" >&2; exit 1; }
[[ "$THIS_RUN" =~ ^[0-9]{1,20}$ ]] || { echo "bad run id" >&2; exit 1; }
[[ "$CLOSED_AT" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:]{8}Z$ ]] || { echo "bad closed_at" >&2; exit 1; }
[[ "$MERGED" =~ ^(true|false)$ ]] || { echo "bad MERGED value" >&2; exit 1; }
export REPO HEAD_REF THIS_RUN CLOSED_AT MERGED

case "$HEAD_REF" in
  main | feat/audit-report-export | feat/gate-*)
    echo "protected branch, nothing cancelled"
    exit 0 ;;
esac

state="$(gh api -X GET "repos/${REPO}/pulls/${PR_NUMBER}" --jq '.state')"
if [ "$state" != closed ]; then
  echo "pull request #${PR_NUMBER} is ${state} again, nothing cancelled"
  exit 0
fi
owner="${REPO%%/*}"
others="$(gh api -X GET "repos/${REPO}/pulls" -f state=open -f head="${owner}:${HEAD_REF}" --jq 'length')"
if [ "$others" != 0 ]; then
  echo "another open pull request has head ${HEAD_REF}, nothing cancelled"
  exit 0
fi

cancelled=0
for status in queued in_progress waiting pending requested; do
  ids="$(gh api -X GET "repos/${REPO}/actions/runs" -f branch="$HEAD_REF" -f status="$status" -f per_page=100 \
    --jq '.workflow_runs[]
      | select(.head_branch == env.HEAD_REF and .head_repository.full_name == env.REPO
               and .created_at <= env.CLOSED_AT and (.id | tostring) != env.THIS_RUN
               and (env.MERGED == "true" or .event != "push"))
      | .id')"
  for id in $ids; do
    if gh api -X POST "repos/${REPO}/actions/runs/${id}/cancel" > /dev/null 2>&1; then
      cancelled=$((cancelled + 1))
    else
      echo "could not cancel run ${id} (it may have just finished)"
    fi
  done
done
echo "cancelled ${cancelled} run(s) on the closed branch"
