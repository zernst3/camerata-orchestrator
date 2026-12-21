#!/usr/bin/env bash
# The collect step of the agent job: gathers what the agent left, whatever way it ended.
#
# Environment: ISSUE RUN_ID START_SHA (the base commit the agent started from, recorded before it
# ran), OUT (folder to fill, uploaded as the agent-out artifact), RESULT_JSON, STDERR_FILE,
# EXIT_CODE_FILE (claude's exit status), LOOP_DIR (the warm loop's folder, optional), BRANCH_DIR (the checkout; default the current folder).
#
# The bundle is cut by the branch's NAME (refs/heads/agent/<issue>-<run>), never HEAD: a bundle of
# `base..HEAD` records the ref as HEAD and the publish check refuses it, after the money is spent.
# It holds only the commits after START_SHA. Everything is optional: a missing result, summary or
# commit just leaves the file out, and publish says so in its comment.
# Tested by scripts/test-agent-build-publish.sh. Kept to bash 3.2.

set -uo pipefail

: "${ISSUE:?}" "${RUN_ID:?}" "${START_SHA:?}" "${OUT:?}"
cd "${BRANCH_DIR:-.}"
branch="refs/heads/agent/${ISSUE}-${RUN_ID}"
mkdir -p "$OUT"

printf '%s\n' "$START_SHA" > "$OUT/start-sha.txt"
if [ -s "${RESULT_JSON:-/nonexistent}" ]; then cp "$RESULT_JSON" "$OUT/result.json"; fi
if [ -s "${EXIT_CODE_FILE:-/nonexistent}" ]; then cp "$EXIT_CODE_FILE" "$OUT/exit-code.txt"; else echo 999 > "$OUT/exit-code.txt"; fi
# The agent's stderr is kept (GitHub masks the secret in logs; the artifact is the reason a run died).
if [ -f "${STDERR_FILE:-/nonexistent}" ]; then
  tail -n 200 "$STDERR_FILE" > "$OUT/stderr.txt"
  echo "--- last lines of claude's stderr ---"
  tail -n 100 "$STDERR_FILE"
  echo "--- end ---"
fi
if [ -s .agent-out/pr-summary.md ]; then cp .agent-out/pr-summary.md "$OUT/pr-summary.md"; fi
# The warm loop's notes (the critic's open must-fix items, the passes), written by the loop script
# in the runner's temp folder, never in the checkout the agent writes to. Optional, cut to a safe size.
if [ -n "${LOOP_DIR:-}" ] && [ -s "$LOOP_DIR/notes.md" ]; then head -c 20000 "$LOOP_DIR/notes.md" > "$OUT/loop-notes.md"; fi

if git rev-parse --verify --quiet "${branch}^{commit}" > /dev/null; then
  count="$(git rev-list --count "${START_SHA}..${branch}")"
  echo "agent commits on ${branch} after ${START_SHA}: ${count}"
  if [ "$count" -ge 1 ]; then
    git bundle create "$OUT/agent.bundle" "${START_SHA}..${branch}"
  fi
else
  echo "the agent branch ${branch} does not exist: no commits to publish"
fi
if [ -n "$(git status --porcelain)" ]; then
  echo "::warning::the agent left uncommitted changes; they are not published"
fi
exit 0
