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
