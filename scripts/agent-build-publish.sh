#!/usr/bin/env bash
# Publishes an agent run: checks the bundle, pushes ONLY agent/<issue>-<run>, opens a DRAFT pull
# request against BASE, then comments the usage on the issue. Runs in the publish job, which has
# the write token and never runs agent code.
#
# Environment: REPO ISSUE RUN_ID BASE MODEL, BUNDLE (may be absent: no commits), SUMMARY (the
# agent's PR summary file), RESULT_JSON. Run inside a clone with origin/<BASE> fetched.
#
# The usage comment is posted even when there is nothing to push, because the money was spent.
# Refusing the bundle fails the job (red), after the usage comment, and pushes nothing.
# Tested by scripts/test-agent-build-publish.sh (gh stubbed, origin a local bare repo). Bash 3.2.

set -euo pipefail

: "${REPO:?}" "${ISSUE:?}" "${RUN_ID:?}" "${BASE:?}" "${MODEL:?}" "${RESULT_JSON:?}"
here="$(cd "$(dirname "$0")" && pwd)"
branch="agent/${ISSUE}-${RUN_ID}"
footer='🤖 Generated with [Claude Code](https://claude.com/claude-code)'
status=0
note=""

report="$(mktemp)"
trap 'rm -f "$report" "${body:-}"' EXIT

if [ -n "${BUNDLE:-}" ] && [ -s "$BUNDLE" ]; then
  if tip="$("$here/agent-build-check.sh" "$BUNDLE" "origin/${BASE}" "$ISSUE" "$RUN_ID")"; then
    # The only push: one explicit refspec, to the one computed branch name.
    git push origin "${tip}:refs/heads/${branch}"
    body="$(mktemp)"
    {
      if [ -s "${SUMMARY:-/nonexistent}" ]; then
        # The summary's own final footer line is dropped and re-added once, so it appears once.
        grep -vxF "$footer" "$SUMMARY" || true
      else
        echo "The agent wrote no summary."
      fi
      echo
      echo "Refs #${ISSUE}. Built by the agent-build workflow, run ${RUN_ID}. A draft: review it, nothing here is merged by itself."
      echo
      echo "$footer"
    } > "$body"
    pr_url="$(gh pr create --repo "$REPO" --draft --base "$BASE" --head "$branch" \
      --title "Agent build for issue #${ISSUE}" --body-file "$body")"
    note="Draft pull request: ${pr_url}"
  else
    status=1
    note="The bundle was refused by the publish check, so nothing was pushed. See the run log."
  fi
else
  note="The agent made no commits, so there is no pull request."
fi

{
  "$here/agent-build-report.sh" "$RESULT_JSON" "$MODEL"
  echo
  echo "$note"
  echo
  echo "Run: ${GITHUB_SERVER_URL:-https://github.com}/${REPO}/actions/runs/${RUN_ID}"
} > "$report"
gh issue comment "$ISSUE" --repo "$REPO" --body-file "$report"

exit "$status"
