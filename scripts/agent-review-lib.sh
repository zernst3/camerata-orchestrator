#!/usr/bin/env bash
# Shared helpers of the agent-review gate and publish scripts. Sourced, never run. Needs REPO and gh.
# Every function that reads GitHub returns non-zero when the query fails or answers with something
# that is not the expected shape, so a caller can fail closed. Kept to bash 3.2.

# The pull requests that mention an issue (a PR body saying "Refs #N" cross-references it), from the
# issue's timeline, one number per line. Only PRs of this repository (not another repository's, and not
# a plain issue) that were opened by the Actions bot or the owner are listed: a stranger's PR that
# names the issue never changes a count, a model choice or what the reviewer reads.
issue_prs() { # issue
  local raw owner="${OWNER:-zernst3}"
  raw="$(gh api --paginate "repos/${REPO}/issues/${1}/timeline")" || return 1
  printf '%s' "$raw" | jq -s -r --arg repo "$REPO" --arg owner "$owner" 'if length > 0 and all(.[]; type == "array")
    then [.[][] | select(.event == "cross-referenced") | .source.issue
          | select(.pull_request != null and ((.repository_url // "") | endswith("/repos/" + $repo))
                   and ((.user.login // "") == $owner or (.user.login // "") == "github-actions[bot]")) | .number]
         | unique | .[] | tostring
    else error("not a timeline") end'
}

# The pre-review comments of one PR, oldest first, as one JSON array. Only the Actions bot counts: a
# comment by anyone else that starts with the same words is ignored.
prereview_comments() { # pr
  local raw
  raw="$(gh api --paginate "repos/${REPO}/issues/${1}/comments")" || return 1
  printf '%s' "$raw" | jq -s -e 'if length > 0 and all(.[]; type == "array")
    then [.[][] | select(.user.login == "github-actions[bot]" and ((.body // "") | startswith("Pre-review (")))]
         | sort_by(.created_at, .id)
    else error("not a comment list") end'
}

# The number of bot pre-review comments on an issue's PRs, plus the PR given (it may not mention
# the issue in a way the timeline shows yet).
prereview_count() { # issue pr
  local prs p total=0 c found
  found="$(issue_prs "$1")" || return 1
  prs="$(printf '%s\n%s\n' "$2" "$found")"
  prs="$(printf '%s\n' "$prs" | grep -E '^[0-9]{1,9}$' | sort -u)"
  for p in $prs; do
    c="$(prereview_comments "$p" | jq 'length')" || return 1
    total=$((total + c))
  done
  echo "$total"
}

# The verdict of a review body on stdin: APPROVE, CHANGES or NONE. Exactly one VERDICT line must
# exist and be well formed; anything else is NONE, which never lets a paid review start.
body_verdict() {
  local lines count
  # The same pattern as agent-review-verdict.sh: an indented line is a verdict line too.
  lines="$(grep -E '^[[:space:]]*VERDICT:' | tr -d '\r' || true)"
  count="$(printf '%s\n' "$lines" | grep -c '^[[:space:]]*VERDICT:' || true)"
  if [ "$count" != 1 ]; then echo NONE; return 0; fi
  case "$lines" in
    "VERDICT: APPROVE") echo APPROVE ;;
    "VERDICT: CHANGES "[1-9] | "VERDICT: CHANGES "[1-9][0-9]*) echo CHANGES ;;
    *) echo NONE ;;
  esac
}

# Whether a PR (its JSON on stdin) counts as a round of a story: its head is in this repository (not a
# fork) and it was opened by the Actions bot or the owner. A fork PR or a stranger's PR that names an
# issue never changes which model reviews or what diff it reads.
pr_qualifies() { # owner
  jq -e --arg repo "$REPO" --arg owner "$1" '
    .head.repo.full_name == $repo
    and ((.user.login // "") == $owner or (.user.login // "") == "github-actions[bot]")' > /dev/null 2>&1
}

# The first-round head of a story: the head sha of the lowest numbered PR that mentions the issue, is in
# this repository (not a fork), was opened by the Actions bot or the owner and is on an agent/ branch.
# Prints "<pr> <sha>", or nothing when there is none. Fails when a query fails.
first_round_pr() { # issue owner pr-under-review (a first round is a lower numbered PR)
  local prs p pj
  prs="$(issue_prs "$1")" || return 1
  for p in $(printf '%s\n' "$prs" | grep -E '^[0-9]{1,9}$' | sort -n); do
    [ "$p" -lt "$3" ] || continue
    pj="$(gh api "repos/${REPO}/pulls/${p}")" || return 1
    if printf '%s' "$pj" | jq -e --arg repo "$REPO" --arg owner "$2" '
        .head.repo.full_name == $repo and (.head.ref // "" | startswith("agent/"))
        and ((.user.login // "") == $owner or (.user.login // "") == "github-actions[bot]")
        and ((.head.sha // "") | test("^[0-9a-f]{40}$"))' > /dev/null; then
      printf '%s %s\n' "$p" "$(printf '%s' "$pj" | jq -r '.head.sha')"
      return 0
    fi
  done
  return 0
}

# The Red first state of a head sha: success when a non-expired artifact red-first-result-<sha> belongs to
# a completed, successful run of red-first.yml; missing when there is none; red (...) when its run is not
# a success. Fails (returns 1) when a query fails or is not the expected shape.
red_first_state() { # head sha
  local raw arts art id run state="missing"
  # The caller may set these; the defaults are the review gate's.
  local red_first_file="${red_first_file:-red-first.yml}" red_first_artifact="${red_first_artifact:-red-first-result-}"
  local red_first_trusted_refs="${red_first_trusted_refs:-${RED_FIRST_TRUSTED_REFS:-main,feat/audit-report-export}}"
  raw="$(gh api "repos/${REPO}/actions/artifacts?name=${red_first_artifact}${1}&per_page=100")" || return 1
  arts="$(printf '%s' "$raw" | jq -c --arg n "${red_first_artifact}${1}" 'if (.artifacts | type) == "array"
    then .artifacts[] | select(.expired != true and .name == $n) | (.workflow_run // {}) | select(.id != null)
    else error("not an artifact list") end')" || return 1
  [ -n "$arts" ] || { echo missing; return 0; }
  while IFS= read -r art; do
    id="$(printf '%s' "$art" | jq -r '.id | tostring')" || return 1
    [[ "$id" =~ ^[0-9]{1,20}$ ]] || return 1
    run="$(gh api "repos/${REPO}/actions/runs/${id}")" || return 1
    # Trust comes from the run's own metadata, never from the artifact's name or the result file: the
    # run must be this repository's own red-first.yml, dispatched (not a pull_request run, which uses the
    # PR's own copy of the workflow) from a trusted branch, on the commit and repository the artifact says.
    state="$(printf '%s' "$run" | jq -r --arg f "$red_first_file" --arg repo "$REPO" --arg trusted "$red_first_trusted_refs" \
      --arg id "$id" --argjson a "$art" '
      ((.path // "") | sub("@.*$"; "") | split("/") | last) as $file
      | (.head_branch // "") as $br
      | if (.id | tostring) != $id then "untrusted (the run is not the one the artifact names)"
        elif $file != $f then "missing"
        elif (.repository.full_name // "") != $repo then "untrusted (run of another repository)"
        elif (.head_repository.full_name // "") != $repo then "untrusted (run from a fork)"
        elif ($a.head_repository_id == null) or ((.head_repository.id | tostring) != ($a.head_repository_id | tostring))
          then "untrusted (head repository differs from the artifact)"
        elif ((.head_sha // "") | test("^[0-9a-f]{40}$") | not) or (.head_sha != $a.head_sha)
          then "untrusted (head sha differs from the artifact)"
        elif .event != "workflow_dispatch" then "untrusted (event " + (.event // "unknown") + ", not workflow_dispatch)"
        elif $br == "" or (($trusted | split(",")) | index($br)) == null then "untrusted (branch " + $br + " is not trusted)"
        elif .status != "completed" then "running (" + (.status // "unknown") + ")"
        elif .conclusion == "success" then "success"
        else "red (" + (.conclusion // "unknown") + ")" end')" || return 1
    if [ "$state" = success ]; then echo success; return 0; fi
  done <<< "$arts"
  echo "$state"
}

# A merge gate `Merge gate: not ready` marker (scripts/agent-merge-gate.sh) stops the autopilot starting
# the gate again for that head. Many of the gate's reasons clear with no new head, so a marker only
# holds while nothing that could change the gate's answer has happened since it was written:
#   - a label added to or removed from the PR or its issue, or the PR's base changed (an owner lifts a
#     hold, review:approve lands after the review comment);
#   - a newer paid review comment by the bot;
#   - a newer Red first result for the head (a Red first run that was run again), from a run in this
#     repository: a fork's run can upload an artifact with the same name;
#   - GATE_MARKER_HOURS (24) passed: the backstop for a reason no event shows (a stacked round's Red
#     first, which is read at its first round's head). At most one gate run a day for such a head.
# The gate and the autopilot both use this, so the gate writes a new marker exactly when the autopilot
# would start it again, and the two never loop. Prints `fresh` or `stale: <why>`; non-zero when an
# answer cannot be read (the caller then does not start the gate, or writes no marker).
gate_marker_state() { # pr issue head marker-created-at bot-comments-json ({first, at} per comment)
  local pr="$1" issue="$2" head="$3" at="$4" bot="$5" hours="${GATE_MARKER_HOURS:-24}" raw n rc own
  [[ "$pr" =~ ^[0-9]{1,9}$ ]] && [[ "$issue" =~ ^[0-9]{1,9}$ ]] && [[ "$head" =~ ^[0-9a-f]{40}$ ]] || return 1
  [[ "$at" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:]{8}Z$ ]] && [[ "$hours" =~ ^[0-9]{1,4}$ ]] || return 1
  if jq -e -n --arg a "$at" --argjson h "$hours" '($a | fromdateiso8601) + ($h * 3600) <= now' > /dev/null 2>&1; then
    echo "stale: written more than $hours hours ago"; return 0
  fi
  jq -e --arg a "$at" 'any(.[]; ((.first // "") | startswith("Automated review (")) and (.at // "") > $a)' "$bot" > /dev/null 2>&1
  case $? in 0) echo "stale: a newer paid review"; return 0 ;; 1) ;; *) return 1 ;; esac
  for n in "$pr" "$issue"; do
    raw="$(gh api --paginate "repos/${REPO}/issues/${n}/events?per_page=100")" || return 1
    printf '%s' "$raw" | jq -s -e --arg a "$at" 'if length > 0 and all(.[]; type == "array")
      then any(.[][]; (.event == "labeled" or .event == "unlabeled" or .event == "base_ref_changed") and (.created_at // "") > $a)
      else error("not an event list") end' > /dev/null 2>&1
    rc=$?
    case $rc in 0) echo "stale: a label or base change on #$n"; return 0 ;; 1) ;; *) return 1 ;; esac
  done
  raw="$(gh api "repos/${REPO}/actions/artifacts?name=red-first-result-${head}&per_page=100")" || return 1
  own="$(gh api "repos/${REPO}" --jq '.id')" || return 1
  [[ "$own" =~ ^[0-9]{1,20}$ ]] || return 1
  printf '%s' "$raw" | jq -e --arg a "$at" --arg own "$own" 'if (.artifacts | type) == "array"
    then any(.artifacts[]; (.created_at // "") > $a and ((.workflow_run.head_repository_id // "") | tostring) == $own)
    else error("not an artifact list") end' > /dev/null 2>&1
  case $? in 0) echo "stale: a newer Red first result"; return 0 ;; 1) ;; *) return 1 ;; esac
  echo fresh
}

# The urgent stories (#1497), one issue number per line, ascending; empty when there are none. An issue
# is urgent only when all of these hold, so text (an issue or PR title, body or comment) and a label on a
# pull request never make one:
#   - it is an open issue, not a pull request, opened by the owner (OWNER, default zernst3);
#   - it carries the label `urgent` now;
#   - the latest `labeled` event for `urgent` on it names the owner as the actor (a label put on by the
#     Actions bot or by anyone else who can label does not count, and nor does one put back by someone
#     else after the owner took it off).
# Non-zero when the issue list cannot be read (the caller does not order by it). An issue whose events
# cannot be read is left out, with a line on stderr: it is not urgent, which never starts anything.
urgent_issues() {
  local owner="${OWNER:-zernst3}" raw nums n ev who
  raw="$(gh api --paginate "repos/${REPO}/issues?state=open&labels=urgent&per_page=100")" || return 1
  nums="$(printf '%s' "$raw" | jq -s -r --arg owner "$owner" 'if length > 0 and all(.[]; type == "array")
    then [.[][] | select((has("pull_request") | not) and ((.user.login // "") == $owner)
                         and any((.labels // [])[]; .name == "urgent")) | .number] | unique | .[] | tostring
    else error("not an issue list") end')" || return 1
  for n in $nums; do
    [[ "$n" =~ ^[0-9]{1,9}$ ]] || return 1
    ev="$(gh api --paginate "repos/${REPO}/issues/${n}/events?per_page=100")" || { echo "urgent_issues: the events of #$n are unreadable; not urgent" >&2; continue; }
    who="$(printf '%s' "$ev" | jq -s -r 'if length > 0 and all(.[]; type == "array")
      then [.[][] | select(.event == "labeled" and (.label.name // "") == "urgent")] | sort_by(.created_at, .id) | last | (.actor.login // "")
      else error("not an event list") end' 2> /dev/null)" || { echo "urgent_issues: the events of #$n do not parse; not urgent" >&2; continue; }
    [ "$who" = "$owner" ] && echo "$n"
  done
  return 0
}
