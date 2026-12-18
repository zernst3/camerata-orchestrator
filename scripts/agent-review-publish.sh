#!/usr/bin/env bash
# Publishes a review run: one comment per PR, one label per PR and the usage comment.
# Runs in the publish job, which has the write token and no model key and never runs agent code.
#
# Environment: REPO PRS (the gate's validated list) MODEL (opus or fable) MODEL_ID RUN_ID
# REVIEW (the review.md file) RESULTS_DIR (result-*.json files) and optionally INPUT_DIR (the gate's
# saved input: the head sha each review read, and allow-red-reason.txt when the owner allowed a red),
# AGENT_EXIT,
# WITHHELD (true: the key scan withheld the output), OUTPUT_MISSING (true: nothing was uploaded).
#
# review.md is split by scripts/agent-review-split.sh (fail closed: a PR without a usable section
# gets no comment and no label). Each comment starts with "Automated review (<model>, API)" and ends
# with the Claude Code footer. The label is review:approve or review:changes (the other is removed),
# chosen by scripts/agent-review-verdict.sh. Every model-written line gets a zero-width space after
# each @, so a mention pings nobody, and goes to GitHub only through a body file. The usage comment
# goes on the FIRST PR and is ALWAYS posted: a missing section, a withheld output and a dead agent
# all fall through to it, because the money was spent. The script then exits 1 if anything failed.
# Tested by scripts/test-agent-review.sh (gh stubbed). Kept to bash 3.2.

set -uo pipefail

: "${REPO:?}" "${PRS:?}" "${MODEL:?}" "${MODEL_ID:?}" "${RUN_ID:?}"
here="$(cd "$(dirname "$0")" && pwd)"
footer='🤖 Generated with [Claude Code](https://claude.com/claude-code)'
case "$MODEL" in opus | fable) ;; *) echo "agent-review-publish: bad model" >&2; exit 2 ;; esac
[[ "$RUN_ID" =~ ^[0-9]{1,20}$ ]] || { echo "agent-review-publish: bad run id" >&2; exit 2; }
agent_exit="${AGENT_EXIT:-0}"
[[ "$agent_exit" =~ ^[0-9]{1,3}$ ]] || agent_exit=999
status=0
notes=""
add_note() { notes="${notes}${1}"$'\n'; }

zwsp="$(printf '\342\200\213')"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

prs=""
for n in $PRS; do
  [[ "$n" =~ ^[0-9]{1,9}$ ]] || { echo "agent-review-publish: bad PR number" >&2; exit 2; }
  prs="${prs:+$prs }$n"
done
first="${prs%% *}"

post() { # pr-number body-file
  gh api -X POST "repos/${REPO}/issues/${1}/comments" -F "body=@${2}" > /dev/null
}

# Make sure both labels exist (a 422 for one that exists is fine), then set the one and drop the other.
set_label() { # pr-number label
  local add="$2" drop
  if [ "$add" = review:approve ]; then drop=review:changes; else drop=review:approve; fi
  gh api -X POST "repos/${REPO}/labels" -f "name=${add}" > /dev/null 2>&1 || true
  gh api -X POST "repos/${REPO}/issues/${1}/labels" -f "labels[]=${add}" > /dev/null || return 1
  gh api -X DELETE "repos/${REPO}/issues/${1}/labels/${drop/:/%3A}" > /dev/null 2>&1 || true
}

review="${REVIEW:-/nonexistent}"
if [ "${WITHHELD:-false}" = true ]; then
  status=1
  add_note "The key scan withheld the output, so no review was posted. Rotate the key unless the scan step log shows the scan itself failed."
elif [ "${OUTPUT_MISSING:-false}" = true ]; then
  status=1
  add_note "The review output was not uploaded, so no review was posted. See the run log."
else
  # shellcheck disable=SC2086
  if ! "$here/agent-review-split.sh" "$review" "$work/sections" $prs 2> "$work/split.err"; then
    status=1
  fi
  missing=""
  for n in $prs; do
    if [ ! -s "$work/sections/pr-${n}.md" ]; then
      missing="${missing:+$missing, }#${n}"
      continue
    fi
    # The head the review read must still be the PR's head (#1417). Unknown counts as moved.
    first_line="Automated review (${MODEL}, API)"
    moved=false
    # No INPUT_DIR is an unknown head too: fail toward "moved", never toward a counted review.
    want=""
    if [ -n "${INPUT_DIR:-}" ]; then
      want="$(head -c 40 "${INPUT_DIR}/pr-${n}/head-sha.txt" 2> /dev/null || true)"
    fi
    got="$(gh api "repos/${REPO}/pulls/${n}" 2> /dev/null | jq -r '.head.sha // empty' 2> /dev/null || true)"
    if [[ ! "$want" =~ ^[0-9a-f]{40}$ ]] || [ "$want" != "$got" ]; then
      moved=true
      first_line="${first_line} | HEAD MOVED: this review read ${want:-an unknown head}, the head is now ${got:-unknown}; it is not counted"
    fi
    if [ -n "${INPUT_DIR:-}" ] && [ -s "${INPUT_DIR}/allow-red-reason.txt" ]; then
      first_line="${first_line} | allow_red: $(head -c 300 "${INPUT_DIR}/allow-red-reason.txt" | head -n1 | iconv -c -f UTF-8 -t UTF-8 | sed "s/@/@${zwsp}/g")"
    fi
    {
      echo "$first_line"
      echo
      head -c 60000 "$work/sections/pr-${n}.md" | iconv -c -f UTF-8 -t UTF-8 | grep -vxF "$footer" | sed "s/@/@${zwsp}/g" || true
      echo
      echo "$footer"
    } > "$work/comment-${n}.md"
    if post "$n" "$work/comment-${n}.md"; then
      if [ "$moved" = true ]; then
        status=1
        add_note "#${n}: the head moved since the review read it; the comment says so and no label was set."
        continue
      fi
      label="$("$here/agent-review-verdict.sh" "$work/sections/pr-${n}.md")" || label=""
      if [ -n "$label" ] && set_label "$n" "$label"; then
        add_note "#${n}: review posted, label ${label}."
      else
        status=1
        add_note "#${n}: review posted but the label could not be set."
      fi
    else
      status=1
      add_note "#${n}: the review comment could not be posted."
    fi
  done
  if [ -n "$missing" ]; then
    status=1
    add_note "No usable review section (and so no comment and no label) for: ${missing}."
  fi
fi
if [ "$agent_exit" -ne 0 ]; then
  status=1
  if [ "$agent_exit" -eq 999 ]; then
    add_note "The agent process ended with an unknown exit code. See the run log."
  else
    add_note "The agent process ended with exit code ${agent_exit} (124 is the time limit). Its stderr is in the review-out artifact."
  fi
fi

{
  echo "Automated review run: ${MODEL} (${MODEL_ID}), PRs ${prs// /, }"
  echo
  "$here/agent-review-usage.sh" "${RESULTS_DIR:-/nonexistent}" "$MODEL_ID"
  echo
  printf '%s' "$notes"
  echo
  echo "Run: ${GITHUB_SERVER_URL:-https://github.com}/${REPO}/actions/runs/${RUN_ID}"
  echo
  echo "$footer"
} | sed "s/@/@${zwsp}/g" > "$work/usage.md"
if ! post "$first" "$work/usage.md"; then
  echo "agent-review-publish: the usage comment could not be posted" >&2
  status=1
fi

exit "$status"
