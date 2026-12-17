#!/usr/bin/env bash
# Shared helpers of the agent-review gate and publish scripts. Sourced, never run. Needs REPO and gh.
# Every function that reads GitHub returns non-zero when the query fails or answers with something
# that is not the expected shape, so a caller can fail closed. Kept to bash 3.2.

# The pull requests that mention an issue (a PR body saying "Refs #N" cross-references it), from the
# issue's timeline, one number per line.
issue_prs() { # issue
  local raw
  raw="$(gh api --paginate "repos/${REPO}/issues/${1}/timeline")" || return 1
  printf '%s' "$raw" | jq -s -r --arg repo "$REPO" 'if length > 0 and all(.[]; type == "array")
    then [.[][] | select(.event == "cross-referenced") | .source.issue
          | select(.pull_request != null and ((.repository_url // "") | endswith("/" + $repo))) | .number]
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
  local prs p total=0 c
  prs="$(printf '%s\n%s\n' "$2" "$(issue_prs "$1")")" || return 1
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
  lines="$(grep -E '^VERDICT:' | tr -d '\r' || true)"
  count="$(printf '%s\n' "$lines" | grep -c '^VERDICT:' || true)"
  if [ "$count" != 1 ]; then echo NONE; return 0; fi
  case "$lines" in
    "VERDICT: APPROVE") echo APPROVE ;;
    "VERDICT: CHANGES "[1-9] | "VERDICT: CHANGES "[1-9][0-9]*) echo CHANGES ;;
    *) echo NONE ;;
  esac
}
