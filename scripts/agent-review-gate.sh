#!/usr/bin/env bash
# The gate of the agent-review workflow: nothing spends money until this passes.
#
# Reads the environment (set by .github/workflows/agent-review.yml, never interpolated into a shell
# line there):
#   REPO               owner/name
#   PRS                1 to 4 pull request numbers, space separated
#   MODEL              opus or fable (the ONE place the model ids are mapped: model_id below)
#   GROUP              true: one agent session reviews every PR; false: one session per PR
#   MAX_TURNS MAX_BUDGET_USD   the dispatch caps, validated here
#   ACTOR TRIGGERING_ACTOR     both must be OWNER (default zernst3): the owner is the only spender
#   OUT_DIR            folder to fill, uploaded as the review-input artifact
#
# Refuses: more than 4 PRs, a repeated number, a closed or merged PR, a PR from a fork (or a deleted
# fork), and more than one PR in a run when any PR or any linked issue carries the label
# review-alone (those are reviewed one per run, alone).
#
# For each PR it saves plain files under OUT_DIR/pr-<n>/ (no secrets): title.txt, body.md, meta.txt,
# brief-<issue>.md (every linked issue's body: the brief; a note instead when the issue was not
# opened by the owner), comments.md (the PR's comments from the owner and the Actions bot; any other
# comment is one `comment by <login> left out` line), issue-<issue>-comments.md (the round history,
# filtered the same way) and ci.txt (the check runs at the head sha). PR and
# issue text is attacker-controllable on a public repository, so it is only ever data for the
# reviewer; the reviewer has no write tool, no network tool and no token.
# OUT_DIR/prs.txt and OUT_DIR/model-id.txt are written too, and the same values go to GITHUB_OUTPUT.
#
# Tested by scripts/test-agent-review.sh, which stubs gh. Kept to bash 3.2.

set -euo pipefail

owner="${OWNER:-zernst3}"
: "${REPO:?}" "${PRS:?}" "${MODEL:?}" "${GROUP:?}" "${MAX_TURNS:?}" "${MAX_BUDGET_USD:?}"
: "${ACTOR:?}" "${TRIGGERING_ACTOR:?}" "${OUT_DIR:?}"

refuse() {
  echo "agent-review-gate: refused: $1" >&2
  exit 1
}

# The one place the review models are mapped. The owner checks these ids (docs/AGENT_BUILDS.md).
model_id() {
  case "$1" in
    opus) echo "claude-opus-5-5" ;;
    fable) echo "claude-fable-5-2" ;;
    *) return 1 ;;
  esac
}

# Comments are attacker-controllable on a public repository. Only the owner's and the Actions bot's
# words are kept; every other comment becomes one "comment by <login> left out" line.
keep_trusted_comments() {
  jq -r --arg owner "$owner" '.[]
    | (.user.login // "unknown") as $raw
    | ($raw | gsub("[^-A-Za-z0-9_.]"; "?") | .[0:39]) as $login
    | if $raw == $owner or $raw == "github-actions[bot]"
      then "### " + $login + " at " + (.created_at // "") + "\n\n" + (.body // "") + "\n"
      else "### comment by " + $login + " left out\n"
      end'
}

one_line() { # name value
  case "$2" in *$'\n'* | *$'\r'*) refuse "$1 must be one line" ;; esac
}
one_line prs "$PRS"; one_line model "$MODEL"; one_line group "$GROUP"
one_line max_turns "$MAX_TURNS"; one_line max_budget_usd "$MAX_BUDGET_USD"

MODEL_ID="$(model_id "$MODEL")" || refuse "model '$MODEL' is not opus or fable"
case "$GROUP" in true | false) ;; *) refuse "group must be true or false" ;; esac
[[ "$MAX_TURNS" =~ ^[0-9]{1,4}$ ]] || refuse "max_turns must be a whole number"
[ "$MAX_TURNS" -ge 1 ] && [ "$MAX_TURNS" -le 1000 ] || refuse "max_turns must be 1 to 1000"
[[ "$MAX_BUDGET_USD" =~ ^[0-9]{1,3}(\.[0-9]{1,2})?$ ]] || refuse "max_budget_usd must be a plain dollar amount"
if [ "$(awk -v b="$MAX_BUDGET_USD" 'BEGIN { print (b > 50 || b <= 0) ? 1 : 0 }')" -eq 1 ]; then
  refuse "max_budget_usd must be above 0 and at most 50"
fi
[ "$ACTOR" = "$owner" ] || refuse "the actor who dispatched this run is not $owner"
[ "$TRIGGERING_ACTOR" = "$owner" ] || refuse "the triggering actor of this run is not $owner"

# The PR numbers: whole tokens, normalized (leading zeros dropped) so 07 and 7 count as a repeat.
prs=""
count=0
set -f
for tok in $PRS; do
  [[ "$tok" =~ ^[0-9]{1,9}$ ]] || refuse "'$tok' is not a pull request number"
  n=$((10#$tok))
  [ "$n" -ge 1 ] || refuse "'$tok' is not a pull request number"
  case " $prs " in *" $n "*) refuse "pull request #$n is listed twice" ;; esac
  prs="${prs:+$prs }$n"
  count=$((count + 1))
done
set +f
[ "$count" -ge 1 ] || refuse "no pull request number given"
[ "$count" -le 4 ] || refuse "at most 4 pull requests per run (got $count)"

mkdir -p "$OUT_DIR"
alone_seen=""

for n in $prs; do
  pr_json="$(gh api "repos/${REPO}/pulls/${n}")" || refuse "could not read pull request #${n}"
  printf '%s' "$pr_json" | jq -e 'type == "object"' > /dev/null 2>&1 || refuse "pull request #${n} is not readable"
  [ "$(printf '%s' "$pr_json" | jq -r '.state')" = open ] || refuse "pull request #${n} is not open"
  head_repo="$(printf '%s' "$pr_json" | jq -r '.head.repo.full_name // empty')"
  [ -n "$head_repo" ] || refuse "pull request #${n} has no head repository (a deleted fork)"
  [ "$head_repo" = "$REPO" ] || refuse "pull request #${n} comes from a fork ($head_repo); only branches of $REPO are reviewed"
  head_ref="$(printf '%s' "$pr_json" | jq -r '.head.ref')"
  base_ref="$(printf '%s' "$pr_json" | jq -r '.base.ref')"
  head_sha="$(printf '%s' "$pr_json" | jq -r '.head.sha')"
  [[ "$head_sha" =~ ^[0-9a-f]{40}$ ]] || refuse "pull request #${n} has an odd head sha"
  [[ "$head_ref" =~ ^[A-Za-z0-9][A-Za-z0-9._/-]{0,200}$ ]] || refuse "pull request #${n} has an odd head branch name"
  [[ "$base_ref" =~ ^[A-Za-z0-9][A-Za-z0-9._/-]{0,200}$ ]] || refuse "pull request #${n} has an odd base branch name"
  case "$base_ref" in *..*) refuse "pull request #${n} has an odd base branch name" ;; esac

  dir="${OUT_DIR}/pr-${n}"
  mkdir -p "$dir"
  printf '%s\n' "$head_sha" > "${dir}/head-sha.txt"
  printf '%s\n' "$base_ref" > "${dir}/base-ref.txt"
  printf '%s' "$pr_json" | jq -r '.title // ""' | tr -d '\r\n' > "${dir}/title.txt"
  printf '%s' "$pr_json" | jq -r '.body // ""' > "${dir}/body.md"
  # Older than 10 days at the time of the run: the reviewer adds a STILL RELEVANT line.
  old="$(printf '%s' "$pr_json" | jq -r 'if (now - ((.created_at // "") | fromdateiso8601? // now)) > 864000 then "yes" else "no" end')"

  # Linked issues: the closing references GitHub knows, plus "Closes/Fixes/Resolves/Refs #N" in the
  # body (an agent-build PR says "Refs #N"). At most 5 per PR.
  closing="$(gh pr view "$n" --repo "$REPO" --json closingIssuesReferences --jq '.closingIssuesReferences[].number')" \
    || refuse "could not read the closing issues of #${n}"
  from_body="$(printf '%s' "$pr_json" | jq -r '.body // ""' \
    | grep -oiE '(close[sd]?|fix(e[sd])?|resolve[sd]?|refs?)[: ]+#[0-9]{1,9}' | grep -oE '[0-9]+$' || true)"
  # `|| true`: a PR that links no issue matches nothing, and under pipefail grep's exit 1 would end
  # the gate with no message
  issues="$(printf '%s\n%s\n' "$closing" "$from_body" | grep -E '^[0-9]{1,9}$' | awk '!seen[$0]++' | head -n 5 | tr '\n' ' ' || true)"

  pr_alone=false
  if printf '%s' "$pr_json" | jq -e '[.labels[].name] | index("review-alone") != null' > /dev/null; then pr_alone=true; fi
  [ "$pr_alone" = false ] || alone_seen="${alone_seen} #${n}"

  for i in $issues; do
    issue_json="$(gh api "repos/${REPO}/issues/${i}")" || refuse "could not read issue #${i} linked from #${n}"
    if printf '%s' "$issue_json" | jq -e '[.labels[].name] | index("review-alone") != null' > /dev/null; then
      alone_seen="${alone_seen} issue #${i} (of #${n})"
    fi
    # Only the owner's briefs are saved: anyone can open an issue on a public repository.
    issue_author="$(printf '%s' "$issue_json" | jq -r '(.user.login // "unknown") | gsub("[^-A-Za-z0-9_.]"; "?") | .[0:39]')"
    if [ "$issue_author" != "$owner" ]; then
      printf 'Issue #%s was left out: it was opened by %s, not %s, so its body and comments are not given to the reviewer.\n' \
        "$i" "$issue_author" "$owner" > "${dir}/brief-${i}.md"
      continue
    fi
    printf '%s' "$issue_json" | jq -r '.body // ""' > "${dir}/brief-${i}.md"
    printf '%s' "$issue_json" | jq -r '"state: " + (.state // "unknown")' >> "${dir}/brief-${i}.state.txt"
    gh api --paginate "repos/${REPO}/issues/${i}/comments" \
      | keep_trusted_comments \
      > "${dir}/issue-${i}-comments.md" || refuse "could not read the comments of issue #${i}"
  done

  gh api --paginate "repos/${REPO}/issues/${n}/comments" \
    | keep_trusted_comments \
    > "${dir}/comments.md" || refuse "could not read the comments of #${n}"
  gh api --paginate "repos/${REPO}/commits/${head_sha}/check-runs" \
    | jq -r '.check_runs[] | .name + ": " + (.conclusion // .status // "unknown")' \
    > "${dir}/ci.txt" || refuse "could not read the checks of #${n}"

  {
    echo "pull request: ${n}"
    echo "base branch: ${base_ref}"
    echo "head branch: ${head_ref}"
    echo "head sha: ${head_sha}"
    echo "created at: $(printf '%s' "$pr_json" | jq -r '.created_at // "unknown"')"
    echo "older than 10 days: ${old}"
    echo "linked issues: ${issues:-none}"
  } > "${dir}/meta.txt"
done

# Reviewed alone: one PR per run when the PR or its issue asks for it.
if [ -n "$alone_seen" ] && [ "$count" -gt 1 ]; then
  refuse "labeled review-alone:${alone_seen}; review it one per run, not in a group of $count"
fi

printf '%s\n' "$prs" > "${OUT_DIR}/prs.txt"
printf '%s\n' "$MODEL_ID" > "${OUT_DIR}/model-id.txt"
if [ -n "${GITHUB_OUTPUT:-}" ]; then
  echo "prs=${prs}" >> "$GITHUB_OUTPUT"
  echo "model_id=${MODEL_ID}" >> "$GITHUB_OUTPUT"
fi
echo "agent-review-gate: passed for #${prs// /, #} (${MODEL} = ${MODEL_ID}, group=${GROUP})"
