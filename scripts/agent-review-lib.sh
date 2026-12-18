#!/usr/bin/env bash
# Shared helpers of the agent-review gate and publish scripts. Sourced, never run. Needs REPO and gh.
# Every function that reads GitHub returns non-zero when the query fails or answers with something
# that is not the expected shape, so a caller can fail closed. Kept to bash 3.2.

# The pull requests that mention an issue (a PR body saying "Refs #N" cross-references it), from the
# issue's timeline, one number per line. Only PRs of this repository are listed.
issue_prs() { # issue
  local raw
  raw="$(gh api --paginate "repos/${REPO}/issues/${1}/timeline")" || return 1
  printf '%s' "$raw" | jq -s -r --arg repo "$REPO" 'if length > 0 and all(.[]; type == "array")
    then [.[][] | select(.event == "cross-referenced") | .source.issue
          | select(.pull_request != null and ((.repository_url // "") | endswith("/" + $repo))) | .number]
         | unique | .[] | tostring
    else error("not a timeline") end'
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
