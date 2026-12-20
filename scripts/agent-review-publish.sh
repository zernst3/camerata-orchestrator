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
footer='🤖 Generated with [Claude Code](https://claude.com/claude-code)'
case "$MODEL" in opus | fable | sonnet | prereview) ;; *) echo "agent-review-publish: bad model" >&2; exit 2 ;; esac
here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=scripts/agent-review-lib.sh
. "${here}/agent-review-lib.sh"
owner="${OWNER:-zernst3}"
start_marker='<!-- prereview-fixes:start -->'
end_marker='<!-- prereview-fixes:end -->'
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

add_label() { # issue label
  gh api -X POST "repos/${REPO}/labels" -f "name=${2}" > /dev/null 2>&1 || true
  gh api -X POST "repos/${REPO}/issues/${1}/labels" -f "labels[]=${2}" > /dev/null
}

# The pre-review's own fix section (#1420): at the top of each linked issue, between markers, as
# "## PRE-REVIEW FIXES <k> for PR <n>". It replaces the previous one; an APPROVE removes it. An owner
# question in the section stops the loop: needs-po on the issue. Only issues the owner opened are
# edited. Returns non-zero when something could not be done (the caller turns the run red).
handle_prereview() { # pr section-file
  local n="$1" sec="$2" verdict issues i issue_json old stripped fixes k newbody rc=0 asks=false
  verdict="$("$here/agent-review-verdict.sh" "$sec" 2> /dev/null)" || verdict=""
  case "$verdict" in
    review:approve) verdict=APPROVE ;;
    review:changes) verdict=CHANGES ;;
    *) add_note "#${n}: the pre-review has no usable verdict, so it counts as not approved."; return 1 ;;
  esac
  if grep -q '^OWNER QUESTION:' "$sec"; then asks=true; fi
  issues="$(sed -n 's/^linked issues: //p' "${INPUT_DIR:-/nonexistent}/pr-${n}/meta.txt" 2> /dev/null | tr ' ' '\n' | grep -E '^[0-9]{1,9}$' || true)"
  for i in $issues; do
    if [ "$asks" = true ]; then
      if add_label "$i" needs-po; then
        add_note "Owner question in the pre-review of #${n}: issue #${i} is labeled needs-po and the loop is stopped until the PO rules."
      else
        rc=1; add_note "Owner question in the pre-review of #${n}: the label needs-po could not be set on issue #${i}."
      fi
    fi
    issue_json="$(gh api "repos/${REPO}/issues/${i}")" || { rc=1; add_note "Issue #${i} could not be read for the fix section."; continue; }
    if [ "$(printf '%s' "$issue_json" | jq -r '.user.login // ""')" != "$owner" ]; then
      add_note "Issue #${i} was not opened by ${owner}, so its fix section was not written."
      continue
    fi
    old="$(printf '%s' "$issue_json" | jq -r '.body // ""')"
    stripped="$(printf '%s\n' "$old" | awk -v s="$start_marker" -v e="$end_marker" 'index($0, s) { skip = 1 } !skip { print } index($0, e) { skip = 0 }' | sed '/./,$!d')"
    if [ "$verdict" = APPROVE ]; then
      if ! grep -qF "$start_marker" <<< "$old"; then continue; fi
      newbody="$stripped"
    else
      fixes="$(awk '/^Must-fix:/ { p = 1; next } /^(Non-blocking notes:|VERDICT:)/ { p = 0 } p' "$sec" \
        | awk '/<!--[[:space:]]*prereview-fixes:/ { next } /^[[:space:]]*#/ { print "\\" $0; next } { print }' \
        | sed "s/@/@${zwsp}/g")"
      # Model text must not forge structure in the issue body: a marker line is dropped (it could end or
      # restart the section) and a line that starts with # is escaped, so a heading such as "## ROUND 2
      # FIXES" (which the gate reads to pick the model) can only come from the owner.
      k="$(prereview_count "$i" "$n")" || { rc=1; add_note "The pre-reviews of issue #${i} could not be counted, so its fix section was not written."; continue; }
      newbody="${start_marker}
## PRE-REVIEW FIXES ${k} for PR ${n}

${fixes}
${end_marker}

${stripped}"
    fi
    if [ "${#newbody}" -gt 60000 ]; then rc=1; add_note "The fix section of issue #${i} would make its body too long; it was not written."; continue; fi
    printf '%s\n' "$newbody" > "$work/issue-${i}.md"
    if gh api -X PATCH "repos/${REPO}/issues/${i}" -F "body=@${work}/issue-${i}.md" > /dev/null; then
      add_note "Issue #${i}: the pre-review ${verdict} of #${n} updated its PRE-REVIEW FIXES section."
    else
      rc=1; add_note "Issue #${i}: the fix section could not be written."
    fi
  done
  return "$rc"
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
    if [ "$MODEL" = prereview ]; then first_line="Pre-review (${MODEL_ID}, OpenRouter)"; fi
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
    # Which CI set the gate saw at the head (#1448). Only the two exact words are taken from the file.
    if [ -n "${INPUT_DIR:-}" ] && [ -s "${INPUT_DIR}/pr-${n}/ci-kind.txt" ]; then
      ci_kind="$(head -c 40 "${INPUT_DIR}/pr-${n}/ci-kind.txt" 2> /dev/null | head -n1 | tr -d '\r' || true)"
      case "$ci_kind" in
        "light set" | "full suite") first_line="${first_line} | CI: ${ci_kind}" ;;
      esac
    fi
    # A fix or merge round names the earlier head its round diff started from (#1480). Only a sha is taken.
    if [ -n "${INPUT_DIR:-}" ] && [ -s "${INPUT_DIR}/pr-${n}/prev-head-sha.txt" ]; then
      prev_head="$(head -n1 "${INPUT_DIR}/pr-${n}/prev-head-sha.txt" 2> /dev/null | tr -d '\r' || true)"
      if [[ "$prev_head" =~ ^[0-9a-f]{40}$ ]]; then first_line="${first_line} | earlier head: ${prev_head}"; fi
    fi
    if [ -n "${INPUT_DIR:-}" ] && [ -s "${INPUT_DIR}/allow-red-reason.txt" ]; then
      first_line="${first_line} | allow_red: $(head -c 300 "${INPUT_DIR}/allow-red-reason.txt" | head -n1 | iconv -c -f UTF-8 -t UTF-8 | sed "s/@/@${zwsp}/g")"
    fi
    # A sonnet approval of a story that needs a Fable final (#1422) is not yet an approval: the comment
    # says "needs fable final" and the label needs-fable-final stands until a Fable review approves.
    needs_final=false
    if [ "$MODEL" != fable ] && [ "$MODEL" != prereview ] && [ -n "${INPUT_DIR:-}" ] && [ -s "${INPUT_DIR}/pr-${n}/fable-required.txt" ] \
      && [ "$("$here/agent-review-verdict.sh" "$work/sections/pr-${n}.md" 2> /dev/null || true)" = review:approve ]; then
      needs_final=true
    fi
    {
      echo "$first_line"
      echo
      # Every review records the head it read: the paid review's gate matches a pre-review to the PR's
      # head, and the autopilot and the merge gate match a paid review to it (#1480).
      if [[ "$want" =~ ^[0-9a-f]{40}$ ]]; then echo "Head: ${want}"; echo; fi
      head -c 60000 "$work/sections/pr-${n}.md" | iconv -c -f UTF-8 -t UTF-8 | grep -vxF "$footer" | sed "s/@/@${zwsp}/g" || true
      echo
      if [ "$needs_final" = true ]; then
        echo "needs fable final"
        echo "($(head -c 200 "${INPUT_DIR}/pr-${n}/fable-required.txt" | head -n1 | tr -d '\r' | sed "s/@/@${zwsp}/g"))"
        echo
      fi
      echo "$footer"
    } > "$work/comment-${n}.md"
    if post "$n" "$work/comment-${n}.md"; then
      if [ "$moved" = true ]; then
        status=1
        add_note "#${n}: the head moved since the review read it; the comment says so and no label was set."
        continue
      fi
      if [ "$MODEL" = prereview ]; then
        # No review label: a pre-review is never a review round.
        if handle_prereview "$n" "$work/sections/pr-${n}.md"; then add_note "#${n}: pre-review posted."; else status=1; fi
        continue
      fi
      if [ "$needs_final" = true ]; then
        if add_label "$n" needs-fable-final; then
          gh api -X DELETE "repos/${REPO}/issues/${n}/labels/review%3Aapprove" > /dev/null 2>&1 || true
          gh api -X DELETE "repos/${REPO}/issues/${n}/labels/review%3Achanges" > /dev/null 2>&1 || true
          add_note "#${n}: approved on ${MODEL}, but it needs a Fable final review (label needs-fable-final)."
        else
          status=1; add_note "#${n}: the label needs-fable-final could not be set."
        fi
        continue
      fi
      label="$("$here/agent-review-verdict.sh" "$work/sections/pr-${n}.md")" || label=""
      if [ -n "$label" ] && set_label "$n" "$label"; then
        # A Fable approval is the final review a sonnet approval was waiting for.
        if [ "$MODEL" = fable ] && [ "$label" = review:approve ]; then
          gh api -X DELETE "repos/${REPO}/issues/${n}/labels/needs-fable-final" > /dev/null 2>&1 || true
        fi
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
