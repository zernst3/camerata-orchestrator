#!/usr/bin/env bash
# One pass of the agent PR autopilot (.github/workflows/agent-autopilot.yml, every 15 minutes). It
# drives each open agent PR one step along docs/AGENT_BUILDS.md "The loop, in order" and starts the
# night's queued stories, with zero model calls of its own: every model call happens in agent-build.yml
# or agent-review.yml, which it dispatches with the owner's token (both gates require the owner as the
# actor, so the workflow token cannot dispatch them).
#
# State lives only on GitHub: workflow runs at a head, the bot's comments with their `Head:` line,
# commit statuses, the issue body's first line and labels. No local state file, so a lost runner loses
# nothing. Every gh answer is checked; an answer that fails or does not parse skips that PR (or the
# whole pass, for the lists everything depends on). Never acts on missing data.
#
# Per open PR whose head is `agent/<issue>-...` in this repository, opened by the Actions bot or the
# owner (the newest PR per issue only), skipping issues labelled needs-po, prereview-stuck or
# autopilot-hold and issues with an agent build queued or running:
#   a. CI, Script tests and UI checks at the head: a success anywhere at the head wins; one running
#      means wait; none at all means dispatch it; red once means dispatch it again; red twice means a
#      fix brief from the failing jobs and error lines and a fix round (an outage red is run again, up
#      to three runs).
#   b. The agent-precheck status: missing or not success runs scripts/agent-build-precheck.sh against
#      the PR's base; exit 0 or 3 (warnings only) records success, exit 1 writes a brief from the
#      blocking hits and dispatches a fix round, anything else skips the PR.
#   c. No bot pre-review for this head: dispatch model=prereview (unless a review run for the PR is
#      queued or running).
#   d. Pre-review CHANGES: a fix round (the review run already wrote the fixes block). APPROVE: a paid
#      review (model=auto) once per head, inside the 24 hour cap; a paid CHANGES writes a ROUND brief
#      from its Must-fix section and dispatches a fix round; a paid APPROVE for the current head (its
#      `Head:` line) starts the merge gate (agent-merge-gate.yml) while GATE is `on`, at most one
#      queued gate run at a time, none for a head the gate marked not ready while that marker holds
#      (gate_marker_state, agent-review-lib.sh), none within an hour of a gate timeout at the head; an
#      approval with no `Head:` line for the head, or one that needs a Fable final, waits for the owner.
#      A later round based on an earlier agent round has its precheck merge check run against
#      FIRST_BASE, where the gate lands it.
# Then (g): issues labelled queue:night, refined and agent-build with no open agent PR and no running
# build are dispatched as first rounds, lowest rank:<n> label first, then by issue number.
# Round limit (#1530): MAX_ROUNDS is 3. A brief for round 4 is never written: the issue gets
# autopilot-hold and cloud, and moves to a subscription session. The cloud label also means no first
# round, no brief and no fix round from this script; an issue with both cloud and agent-build is held.
# Stranded PRs (#1545): a PR whose base branch is gone, or whose own PR is closed or merged, is moved
# onto FIRST_BASE and updated through the update-branch API; a conflict goes to a fix round on its own
# branch (counted by MAX_ROUNDS). A dispatch refused for want of a workflow_dispatch trigger is named once.
# A step already done twice for the same head (counted from runs and comments) labels the issue
# autopilot-hold instead of a third time; so do a leak string in a brief and a review that ends
# with no comment.
#
# Environment: AUTOPILOT (must be `on`), GH_TOKEN (the owner's fine-grained token; empty fails
# closed), REPO (default GITHUB_REPOSITORY), AGENT_OPENROUTER_MODEL (the deepseek/ slug for builds),
# GATE (the merge gate's kill switch: `on` lets a pass start it),
# MAX_BUILDS (4: no new build while this many agent builds are queued or running), NIGHT_PAID_CAP (25:
# no paid review once this many were started in the last 24 hours), DRY (true: print, change nothing),
# OWNER (zernst3), FIRST_BASE (feat/audit-report-export), PRECHECK (the precheck script path).
# Tested by scripts/test-agent-autopilot.sh (gh, git and the precheck stubbed). Bash 3.2.

set -uo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=scripts/agent-review-lib.sh
. "$here/agent-review-lib.sh"
OWNER="${OWNER:-zernst3}"
REPO="${REPO:-${GITHUB_REPOSITORY:-}}"
MAX_BUILDS="${MAX_BUILDS:-4}"
NIGHT_PAID_CAP="${NIGHT_PAID_CAP:-25}"
MAX_ROUNDS="${MAX_ROUNDS:-3}"
FIRST_BASE="${FIRST_BASE:-feat/audit-report-export}"
PRECHECK="${PRECHECK:-$here/agent-build-precheck.sh}"
BOT='github-actions[bot]'
HOLD=autopilot-hold
CLOUD=cloud # an issue with this label runs in a subscription session: the autopilot builds nothing for it
start_marker='<!-- prereview-fixes:start -->'
end_marker='<!-- prereview-fixes:end -->'
zwsp="$(printf '\342\200\213')"
esc="$(printf '\033')"

if [ "${AUTOPILOT:-}" != on ]; then
  echo "agent-autopilot: off (the repository variable AUTOPILOT is not 'on'); nothing done"
  exit 0
fi
if [ -z "${GH_TOKEN:-}" ]; then
  echo "agent-autopilot: the AUTOPILOT_TOKEN secret is empty or missing, so nothing can be read or dispatched; failing closed" >&2
  exit 1
fi
[[ "$REPO" =~ ^[A-Za-z0-9._-]+/[A-Za-z0-9._-]+$ ]] || { echo "agent-autopilot: REPO is not owner/name" >&2; exit 1; }
[[ "$MAX_BUILDS" =~ ^[0-9]{1,3}$ ]] || { echo "agent-autopilot: MAX_BUILDS must be a whole number" >&2; exit 1; }
[[ "$NIGHT_PAID_CAP" =~ ^[0-9]{1,4}$ ]] || { echo "agent-autopilot: NIGHT_PAID_CAP must be a whole number" >&2; exit 1; }
case "${DRY:-false}" in
  true | 1) dry=1 ;;
  false | 0 | "") dry=0 ;;
  *) echo "agent-autopilot: DRY must be true or false" >&2; exit 1 ;;
esac
build_model="${AGENT_OPENROUTER_MODEL:-}"
[[ "$build_model" =~ ^deepseek/[a-z0-9][a-z0-9._:-]{0,80}$ ]] || build_model=""

work="$(mktemp -d "${TMPDIR:-/tmp}/agent-autopilot.XXXXXX")" || { echo "agent-autopilot: no temp folder" >&2; exit 1; }
trap 'rm -rf "$work"' EXIT

actions=""
say() { echo "agent-autopilot: $*"; actions="${actions}- $*"$'\n'; }

# An ISO time the given number of seconds ago (GNU date, then BSD date).
iso_ago() {
  local t=$(($(date +%s) - $1))
  date -u -d "@$t" +%Y-%m-%dT%H:%M:%SZ 2> /dev/null || date -u -r "$t" +%Y-%m-%dT%H:%M:%SZ
}

# --- reads: each returns non-zero unless the answer arrived and parses ---
api_get() { # endpoint outfile: one JSON document
  gh api "$1" > "$2" 2> /dev/null || return 1
  [ -s "$2" ] && jq -e 'type == "object" or type == "array"' "$2" > /dev/null 2>&1
}
api_list() { # endpoint outfile: every page's array, merged
  gh api --paginate "$1" > "$2.raw" 2> /dev/null || return 1
  [ -s "$2.raw" ] || return 1
  jq -s 'if length > 0 and all(.[]; type == "array") then add else error("not a list") end' "$2.raw" > "$2" 2> /dev/null
}
api_runs() { # endpoint outfile: every page's workflow_runs, merged
  gh api --paginate "$1" > "$2.raw" 2> /dev/null || return 1
  [ -s "$2.raw" ] || return 1
  jq -s 'if length > 0 and all(.[]; type == "object" and (.workflow_runs | type) == "array") then [.[].workflow_runs[]] else error("not runs") end' "$2.raw" > "$2" 2> /dev/null
}

# --- writes: the only calls that change GitHub; DRY prints them instead ---
dispatch() { # description, then the `gh workflow run` arguments
  local what="$1"; shift
  if [ "$dry" = 1 ]; then say "DRY would dispatch: $what"; return 0; fi
  if gh workflow run "$@" --repo "$REPO" > /dev/null 2> "$work/err"; then say "dispatched: $what"; return 0; fi
  say "FAILED to dispatch: $what ($(head -c 200 "$work/err" | tr '\n' ' '))"
  return 1
}
write_api() { # description, then the `gh api` arguments
  local what="$1"; shift
  if [ "$dry" = 1 ]; then say "DRY would: $what"; return 0; fi
  if gh api "$@" > /dev/null 2> "$work/err"; then say "did: $what"; return 0; fi
  say "FAILED: $what ($(head -c 200 "$work/err" | tr '\n' ' '))"
  return 1
}
hold() { # issue reason
  if [ "$dry" = 1 ]; then say "DRY would label #$1 $HOLD: $2"; return 0; fi
  gh api -X POST "repos/$REPO/labels" -f "name=$HOLD" -f color=b60205 > /dev/null 2>&1 || true
  write_api "label #$1 $HOLD: $2" -X POST "repos/$REPO/issues/$1/labels" -f "labels[]=$HOLD"
}
# The round limit (#1530): the issue goes to a subscription session, so it carries cloud as well as the hold.
hold_cloud() { # issue reason
  hold "$1" "$2"
  if [ "$dry" = 1 ]; then say "DRY would label #$1 $CLOUD: moves to a subscription session"; return 0; fi
  gh api -X POST "repos/$REPO/labels" -f "name=$CLOUD" -f color=5319e7 > /dev/null 2>&1 || true
  write_api "label #$1 $CLOUD: $2" -X POST "repos/$REPO/issues/$1/labels" -f "labels[]=$CLOUD"
}
# True when the issue file (the issue as GitHub returns it) carries the cloud label.
issue_is_cloud() { jq -e 'any(.labels[]?; .name == "'"$CLOUD"'")' "$1" > /dev/null 2>&1; }
# True when a ",a,b,"-style label list carries both cloud and agent-build (refused: a story runs in one place).
cloud_and_build() { # labels
  case "$1" in *,"$CLOUD",*) ;; *) return 1 ;; esac
  case "$1" in *,agent-build,*) return 0 ;; esac
  return 1
}
# A check is dispatched through the REST endpoint by file name, never with `gh workflow run`: the CLI
# finds a workflow by name only on the default branch, and script-tests.yml and ui-checks.yml live
# on the integration branch, not on main (every such dispatch failed on 2026-12-19).
dispatch_api() { # description file ref [scope]
  local what="$1" file="$2" ref="$3" scope="${4:-}"
  if [ "$dry" = 1 ]; then say "DRY would dispatch: $what"; return 0; fi
  nodispatch_known "$ref" && return 1
  if [ -n "$scope" ]; then
    gh api -X POST "repos/$REPO/actions/workflows/$file/dispatches" -f "ref=$ref" -f "inputs[scope]=$scope" > /dev/null 2> "$work/err"
  else
    gh api -X POST "repos/$REPO/actions/workflows/$file/dispatches" -f "ref=$ref" > /dev/null 2> "$work/err"
  fi
  if [ $? -eq 0 ]; then say "dispatched: $what"; return 0; fi
  # A base branch whose workflow file has no workflow_dispatch trigger answers HTTP 422 for every
  # check of the PR, every pass (22 PRs stranded that way on 2026-12-20). Named once, never retried
  # in this pass; retargeting the PR onto FIRST_BASE (retarget_pr) is what clears it.
  if grep -q "workflow_dispatch" "$work/err"; then
    nodispatch="$nodispatch$ref "
    say "PR branch $ref: $file has no workflow_dispatch trigger on its base, so none of its checks can be dispatched; moving the PR onto $FIRST_BASE clears it"
    return 1
  fi
  say "FAILED to dispatch: $what ($(head -c 200 "$work/err" | tr '\n' ' '))"
  return 1
}
nodispatch=" " # branches whose dispatch was refused for want of a workflow_dispatch trigger, this pass
nodispatch_known() { case "$nodispatch" in *" $1 "*) return 0 ;; esac; return 1; } # ref
dispatch_check() { # workflow-file branch: CI asks for the light set, and falls back to no input
  nodispatch_known "$2" && return 1
  if [ "$1" = ci.yml ]; then
    if [ "$dry" = 1 ]; then dispatch_api "ci.yml (light) on $2" ci.yml "$2" light; return; fi
    gh api -X POST "repos/$REPO/actions/workflows/ci.yml/dispatches" -f "ref=$2" -f "inputs[scope]=light" > /dev/null 2>&1 \
      && { say "dispatched: ci.yml (light) on $2"; return 0; }
    dispatch_api "ci.yml (full suite, the light input was refused) on $2" ci.yml "$2"
    return
  fi
  dispatch_api "$1 on $2" "$1" "$2"
}

# --- PRs stranded on a closed base branch (#1545) ---
# A fix round used to be opened on the previous round's branch (agent/<issue>-<run>). When the PR of
# that branch closed, the newer PR kept pointing at it and every check dispatch failed with HTTP 422.
merge_conflict=0 # 1 while a fix round resolves the conflict found by merging FIRST_BASE (write_brief words its note)
base_state() { # base: sets base_st to live, dead (the branch is gone, or its PR is closed or merged) or unknown
  local out rc
  base_st=unknown
  out="$(gh api "repos/$REPO/branches/$1" 2>&1)"; rc=$?
  if [ "$rc" -ne 0 ]; then
    case "$out" in *"HTTP 404"*) base_st=dead ;; esac
    return 0
  fi
  case "$1" in agent/*) ;; *) base_st=live; return 0 ;; esac
  api_list "repos/$REPO/pulls?head=${REPO%%/*}:$1&state=all&per_page=100" "$work/basepr.json" || return 0
  if jq -e 'any(.[]; .state == "open")' "$work/basepr.json" > /dev/null; then base_st=live
  elif jq -e 'length > 0' "$work/basepr.json" > /dev/null; then base_st=dead
  else base_st=live # a branch no PR was ever opened from: not a closed base, left alone
  fi
}
item_conflict() { # base
  k=$((k + 1))
  {
    echo "$k. **Merge \`$FIRST_BASE\` into this branch.** The PR was moved off its closed base \`$1\` onto \`$FIRST_BASE\`, and GitHub could not merge \`$FIRST_BASE\` into the branch because they conflict. Run \`git merge origin/$FIRST_BASE\` on the branch, resolve every conflict and keep this story's intended change, commit the merge and push to the same branch. Do not rebase and do not force push."
    echo
  } >> "$pw/items.md"
}
# Retarget the PR onto FIRST_BASE (its commits already include the earlier rounds), then merge
# FIRST_BASE into its branch through the update-branch API: a merge commit, never a force push. A
# conflict goes to a fix round on the PR's own branch, counted against MAX_ROUNDS. Either way the
# pass ends here for this PR: no check is dispatched for a head that is about to change.
retarget_pr() { # issue pr branch head base head-date
  if [ "$dry" = 1 ]; then say "DRY would retarget PR $2 (#$1) from $5 (gone, closed or merged) onto $FIRST_BASE and update its branch"; return 0; fi
  write_api "retarget PR $2 (#$1) from $5 (gone, closed or merged) onto $FIRST_BASE" -X PATCH "repos/$REPO/pulls/$2" -f "base=$FIRST_BASE" || return 0
  write_api "update PR $2 with $FIRST_BASE (a merge commit)" -X PUT "repos/$REPO/pulls/$2/update-branch" -f "expected_head_sha=$4" && return 0
  grep -qi "conflict" "$work/err" || return 0
  merge_conflict=1
  item_conflict "$5"
  write_brief "$1" "$2" "$4" "$3" && fix_round "$1" "$3" "$6" "merge conflict with $FIRST_BASE after leaving $5"
  merge_conflict=0
}

# --- the lists every PR needs; any of them unreadable ends the pass ---
since7="$(iso_ago 604800)"
since24="$(iso_ago 86400)"
api_runs "repos/$REPO/actions/workflows/agent-build.yml/runs?per_page=100&created=%3E%3D$since7" "$work/builds.json" \
  || { echo "agent-autopilot: the agent-build runs could not be read; nothing done" >&2; exit 1; }
api_runs "repos/$REPO/actions/workflows/agent-review.yml/runs?per_page=100&created=%3E%3D$since7" "$work/reviews.json" \
  || { echo "agent-autopilot: the agent-review runs could not be read; nothing done" >&2; exit 1; }
api_list "repos/$REPO/pulls?state=open&per_page=100" "$work/pulls.json" \
  || { echo "agent-autopilot: the open pull requests could not be read; nothing done" >&2; exit 1; }
busy="$(jq '[.[] | select(.status != "completed")] | length' "$work/builds.json")" || exit 1
# A paid review run is an agent-review run whose model is not prereview ("review #<prs> | <model>").
paid24="$(jq --arg s "$since24" '[.[] | (.display_title | capture("^review #[0-9 ,#]+ [|] (?<m>[a-z]+)$")) as $c
  | select($c.m != "prereview" and .created_at >= $s)] | length' "$work/reviews.json")" || exit 1

issue_building() { # issue: an agent build for it is queued or running
  jq -e --arg p "#$1 |" 'any(.[]; .status != "completed" and (.display_title | startswith($p)))' "$work/builds.json" > /dev/null
}
builds_on_base() { # issue base since: agent builds of the issue on that base created since then
  jq --arg p "#$1 |" --arg b " | base $2" --arg s "$3" '[.[] | select((.display_title | startswith($p))
    and ((.display_title | endswith($b)) or (.display_title | contains($b + " |"))) and .created_at >= $s)] | length' "$work/builds.json"
}
reviews_of() { # pr: that PR's review runs as {status, created_at, m}
  jq --arg n "$1" '[.[] | (.display_title | capture("^review #(?<p>[0-9 ,#]+) [|] (?<m>[a-z]+)$")) as $c
    | select([$c.p | scan("[0-9]+")] | any(.[]; . == $n)) | {status, created_at, m: $c.m}]' "$work/reviews.json"
}

# A fix round for an issue: openrouter, on the PR's own branch, under MAX_BUILDS, never a third time
# for the same head.
fix_round() { # issue branch head-date why
  if issue_is_cloud "$pw/issue.json"; then say "#$1: carries $CLOUD; no fix round"; return 1; fi
  if [ -z "$build_model" ]; then say "#$1: no fix round: AGENT_OPENROUTER_MODEL is not a deepseek/ slug"; return 1; fi
  if [ "$busy" -ge "$MAX_BUILDS" ]; then say "#$1: fix round waits ($busy builds running, MAX_BUILDS $MAX_BUILDS)"; return 1; fi
  local done_before
  done_before="$(builds_on_base "$1" "$2" "$3")" || { say "#$1: builds could not be counted; skipped"; return 1; }
  if [ "$done_before" -ge 2 ]; then hold "$1" "two fix rounds on $2 already ran for this head"; return 1; fi
  dispatch "fix round for #$1 on $2 ($4)" agent-build.yml --ref main -f issue="$1" -f provider=openrouter \
    -f openrouter_model="$build_model" -f max_turns=150 -f max_budget_usd=50 -f base="$2" && busy=$((busy + 1))
}

# Model or log text made safe to put in the issue body: a marker line is dropped (it could end or
# restart the pre-review block), a line that starts with # is escaped (it could forge a ROUND
# heading), a code fence is broken and every @ gets a zero-width space (no pings).
sanitize() {
  awk '/<!--[[:space:]]*prereview-fixes:/ { next } /^[[:space:]]*#/ { print "\\" $0; next } { print }' \
    | sed "s/@/@${zwsp}/g; s/\`\`\`/'''/g"
}
# The leak and hardware strings no brief may carry (the repository is public). Names that must never
# appear in this public file (clients, prospects) come only from the optional secret
# AUTOPILOT_LEAK_EXTRA (one extended regex, matched case-insensitively), never from the script.
leak_found() { # file
  grep -i -E "docs/pl""ans/|camerata-int""ernal|/Use""rs/zach" "$1" > /dev/null && return 0
  grep -E 'Apple M[0-9]|MacBook|\bM[1-4]( Pro| Max| Ultra)?\b' "$1" > /dev/null && return 0
  grep -i -E 'Metal Renderer|ANGLE \(Apple' "$1" > /dev/null && return 0
  if [ -n "${AUTOPILOT_LEAK_EXTRA:-}" ]; then
    # Exit 1 is "no match"; 0 a match and 2 a bad pattern, both read as a leak (fail closed).
    grep -i -E -- "$AUTOPILOT_LEAK_EXTRA" "$1" > /dev/null 2>&1; [ $? -eq 1 ] || return 0
  fi
  return 1
}
# The error lines of a failed run (the extraction brief_writer.sh used on the Mac).
error_lines() { # run-id outfile
  gh run view "$1" --repo "$REPO" --log-failed > "$work/log.raw" 2> /dev/null || return 1
  awk -F'\t' '{ print $3 }' "$work/log.raw" \
    | sed -E "s/^[^0-9]*[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:.]+Z //; s/${esc}\[[0-9;]*m//g; s/^##\[error\]//" \
    | awk '/panicked at/ { print; c = 3; next } c > 0 { print; c--; next }
           /^error(\[E[0-9]+\])?:|\.\.\. FAILED$|^test result: FAILED|^(FAIL|fail:)|not ok |^(#[0-9]+ )?ERROR|^E: / { print }' \
    | grep -v -E "Process completed with exit code|^\[command\]|^error: [0-9]+ targets? failed" \
    | awk '!seen[$0]++' | head -40 | cut -c1-300 > "$2"
  return 0
}
# True when every error line is the package mirror or the network: not the PR's fault.
all_infra() { # errfile
  [ -s "$1" ] && ! grep -v -i -E "snapshot\.ubuntu|apt-get|apt-cache|failed to solve|failed to build|Temporary failure|Could not resolve|Failed to fetch|50[234] |timed? ?out|Ign:|Connection (reset|refused)" "$1" > /dev/null
}

# The precheck, once per PR: fetches the PR's base and head, runs the main checkout's script with no
# token in its environment. Sets pc_rc (99 when it could not be run) and writes $pw/pc.out. A later
# round whose base is an earlier agent round lands, through the merge gate, squashed onto FIRST_BASE:
# its merge check (check 7) runs against FIRST_BASE, so a conflict the gate found there is found here
# too and goes to a fix round, instead of a green precheck sending it back to the gate again.
run_precheck() { # base branch head bodyfile
  [ -n "${pc_rc:-}" ] && return 0
  pc_rc=99
  local mb=""
  case "$1" in agent/*) [ "$1" = "$FIRST_BASE" ] || mb="$FIRST_BASE" ;; esac
  git fetch --no-tags -q origin "+refs/heads/$1:refs/remotes/origin/$1" "+refs/heads/$2:refs/remotes/origin/$2" \
    ${mb:+"+refs/heads/$mb:refs/remotes/origin/$mb"} > /dev/null 2>&1 || return 1
  git cat-file -e "$3^{commit}" 2> /dev/null || return 1
  env -u GH_TOKEN -u GITHUB_TOKEN -u AUTOPILOT_LEAK_EXTRA -u PRECHECK_MERGE_BASE ${mb:+PRECHECK_MERGE_BASE="origin/$mb"} \
    bash "$PRECHECK" "origin/$1" "$3" "$4" > "$pw/pc.out" 2> "$pw/pc.err"
  pc_rc=$?
}
# Only the blocking hits: a warning line (exit 3 of the precheck, or a warning printed beside hits)
# is not a fix.
blocking_hits() { grep -E '^check [367]:' "$pw/pc.out" || true; }
verdict_of() { # comment id in $pw/bot.json: APPROVE, CHANGES or empty (none, or more than one verdict line)
  jq -r --argjson id "$1" '.[] | select(.id == $id) | .body' "$pw/bot.json" \
    | grep -E '^[[:space:]]*VERDICT: (APPROVE|CHANGES( [0-9]+)?)[[:space:]]*$' > "$pw/v.txt" || true
  [ "$(grep -c . "$pw/v.txt")" = 1 ] || return 0
  grep -oE 'APPROVE|CHANGES' "$pw/v.txt"
}

# --- brief items, appended to $pw/items.md; k counts them ---
item_precheck() {
  k=$((k + 1))
  {
    echo "$k. **The precheck fails** (\`scripts/agent-build-precheck.sh\`, required before any review). Its blocking hits:"
    echo '```'
    blocking_hits | head -c 6000 | sanitize
    echo '```'
    echo "   Check 5 means a test command under \"How it was tested\" has no pasted result line after it: rerun it and paste the \`test result:\` line (or PASS/FAIL for a script). Check 2 is a serial comma: reword. Check 4 is a missing \`Smoke test:\` line or \`Self-check\` / \`Not done\` heading. Fix the PR body (and any \`.md\` lines or commit text named), then run the precheck yourself until it prints nothing."
    echo
  } >> "$pw/items.md"
}
item_red() { # workflow-name run-id jobs errfile base
  k=$((k + 1))
  {
    echo "$k. **$1 is red at the head** (run $2; failing jobs: $3). The error lines:"
    echo '```'
    sanitize < "$4"
    echo '```'
    echo "   Find the cause in the code this PR changes and fix it there. Never weaken, delete or ignore a test; if a test of this PR is wrong, say why in the body. Paste the filtered run of each failing test, red before your fix where you can and green after. If the same test also fails on \`$5\` without this PR's change, it is not this PR's failure: show that run, list it under \`Not done\` and change nothing for it."
    echo
  } >> "$pw/items.md"
}
item_paid() { # comment-body-file
  k=$((k + 1))
  {
    echo "$k. **The paid review asks for changes.** Its Must-fix section:"
    echo
    awk '/^Must-fix:/ { p = 1; sub(/^Must-fix:[[:space:]]*/, ""); if (length($0)) print; next } /^(Non-blocking notes:|VERDICT:)/ { p = 0 } p' "$1" \
      | head -c 20000 | sanitize
    echo
  } >> "$pw/items.md"
}

# Puts the brief at the top of the issue body as `## ROUND <N> FIXES for PR <pr> (autopilot, head
# <sha9>)`. Returns 0 when the brief is in place (written now or already there), 1 otherwise.
write_brief() { # issue pr head branch
  local n first heading same
  if issue_is_cloud "$pw/issue.json"; then say "#$1: carries $CLOUD; no brief and no fix round"; return 1; fi
  if [ "$(jq -r '.user.login // ""' "$pw/issue.json")" != "$OWNER" ]; then say "#$1: not opened by $OWNER, so no brief is written"; return 1; fi
  jq -r '.body // ""' "$pw/issue.json" > "$pw/old.md"
  # Written once per PR and head: the first line, or (when a later pre-review block was put above it)
  # any line, already being this brief's heading means it is in place.
  first="$(head -n 1 "$pw/old.md" | tr -d '\r')"
  same="^## ROUND [0-9]+ FIXES for PR $2 [(]autopilot, head ${3:0:9}[)]\$"
  if [[ "$first" =~ $same ]] || tr -d '\r' < "$pw/old.md" | grep -qE "$same"; then
    say "#$1: the brief for PR $2 at ${3:0:9} is already in the issue"
    return 0
  fi
  n="$(awk -v s="$start_marker" -v e="$end_marker" 'index($0, s) { skip = 1 } !skip { print } index($0, e) { skip = 0 }' "$pw/old.md" \
    | grep -oE '^## ROUND [0-9]{1,4} FIXES' | grep -oE '[0-9]+' | sort -n | tail -1)"
  n=$((${n:-1} + 1))
  [ "$n" -ge 2 ] || n=2
  # A cap per story: every new head resets the per-head counts, so the rounds themselves are capped.
  if [ "$n" -gt "$MAX_ROUNDS" ]; then hold_cloud "$1" "ROUND $n for PR $2 would pass MAX_ROUNDS $MAX_ROUNDS"; return 1; fi
  heading="## ROUND $n FIXES for PR $2 (autopilot, head ${3:0:9})"
  round_note="This is a fix round, not a merge round: do not run \`git merge\`."
  if [ "$merge_conflict" = 1 ]; then
    round_note="This is a fix round that resolves a merge conflict with \`$FIRST_BASE\`: run \`git merge origin/$FIRST_BASE\` on the branch once, resolve the conflicts and push the merge commit to the same branch (never rebase, never force push)."
  fi
  {
    echo "$heading"
    echo
    echo "Dispatch base: \`$4\` (PR $2's branch). Push to the same branch. $round_note Written by a script from the checks and reviews at head \`${3:0:9}\`; fix exactly what is listed and nothing else."
    echo
    cat "$pw/items.md"
    echo "**Test scope:** the filtered tests named above, through \`scripts/in-test-image.sh run cargo test --locked -p <crate> <filter>\`, and any script test named. No whole-crate run of camerata-server, camerata or camerata-ui: CI runs the full suite on the PR."
    echo
    echo "**Proof rule:** paste every \`test result:\` line, keep the \`Self-check\`, \`Not done\` and \`Smoke test:\` sections, no serial commas, no dashes."
    echo
  } > "$pw/brief.md"
  if leak_found "$pw/brief.md"; then hold "$1" "a leak or hardware string in the brief for PR $2; not written"; return 1; fi
  cat "$pw/brief.md" "$pw/old.md" > "$pw/new.md"
  if [ "$(wc -c < "$pw/new.md")" -gt 60000 ]; then hold "$1" "the brief for PR $2 would make the issue body too long"; return 1; fi
  write_api "ROUND $n brief for PR $2 at the top of #$1 ($k items)" -X PATCH "repos/$REPO/issues/$1" -F "body=@$pw/new.md"
}

# The merge gate: started for an approved head while GATE is `on`. At most one gate run waits in its
# concurrency group: a queued one takes every ready PR when it starts, so a pass adds none while one is
# queued, and none within 15 minutes of the last one (a PR the gate refused is not dispatched for again
# at every pass). Read once per pass.
gate_state=""
# The creation time of the latest merge gate marker for a head ("Merge gate: <result>", `Head:` at
# line 3), optionally only one created at or after a time; empty when there is none.
gate_mark() { # head result [since]
  jq -r --arg h "Head: $1" --arg f "Merge gate: $2" --arg s "${3:-}" '[.[] | select(.first == $f and .at >= $s
    and (.body | split("\n") | map(sub("\r$"; "")) | .[2] // "") == $h)] | sort_by(.at) | last | .at // empty' "$pw/bot.json"
}
# Whether the gate's `not ready` marker for this head still holds (exit 0, and says why it waits): it
# does while nothing that could change the gate's answer happened since (gate_marker_state, shared with
# the gate), and when that cannot be read. A stale one lets the gate run again; the gate then writes a
# fresh marker if it still refuses, so this never loops.
not_ready_holds() { # pr issue head
  local at st
  at="$(gate_mark "$3" "not ready")"
  [ -n "$at" ] || return 1
  if ! st="$(gate_marker_state "$1" "$2" "$3" "$at" "$pw/bot.json")"; then
    say "PR $1 (#$2): the merge gate found this head not ready, and whether anything changed since could not be read; waits"
    return 0
  fi
  case "$st" in
    fresh) say "PR $1 (#$2): the merge gate found this head not ready; waits for a change (a label, a review, Red first) or a new head"; return 0 ;;
    *) say "PR $1 (#$2): the merge gate's not-ready marker is ${st#stale: }; the gate runs again"; return 1 ;;
  esac
}
start_gate() { # pr issue
  if [ "${GATE:-}" != on ]; then say "PR $1 (#$2): paid review APPROVE for the head; waits for the merge gate (GATE is not on)"; return; fi
  if [ -z "$gate_state" ]; then
    if ! api_runs "repos/$REPO/actions/workflows/agent-merge-gate.yml/runs?per_page=20" "$work/gate.json"; then
      say "PR $1 (#$2): the merge gate runs could not be read; not started"; return
    fi
    if jq -e 'any(.[]; .status == "queued" or .status == "pending" or .status == "waiting" or .status == "requested")' "$work/gate.json" > /dev/null; then
      gate_state=queued
    elif jq -e --arg s "$(iso_ago 900)" 'any(.[]; .status == "completed" and .created_at >= $s)' "$work/gate.json" > /dev/null; then
      gate_state=recent
    else
      gate_state=free
    fi
  fi
  case "$gate_state" in
    queued) say "PR $1 (#$2): paid review APPROVE; a merge gate run is queued and takes it" ;;
    recent) say "PR $1 (#$2): paid review APPROVE; the merge gate ran in the last 15 minutes, next pass" ;;
    # A refused dispatch (the workflow disabled, the in-flight stop) leaves no run and no comment, so
    # nothing counts it toward a hold; it is not tried again in this pass.
    free) if dispatch "merge gate (PR $1 is approved)" agent-merge-gate.yml --ref main -f dry=false; then gate_state=queued; else gate_state=refused; fi ;;
    refused) say "PR $1 (#$2): paid review APPROVE; the merge gate dispatch was refused in this pass (disabled?), next pass" ;;
    *) say "PR $1 (#$2): paid review APPROVE; the merge gate was not started ($gate_state)" ;;
  esac
}

# One PR, one step. Every `return` ends this PR's pass.
process_pr() { # issue pr branch head base
  local i="$1" pr="$2" branch="$3" head="$4" base="$5" labels head_date wf st succ pend red rid
  local waiting="" missing="" rerun="" red2="" rv paid_after npaid pre pre_v paid_id paid_v checks
  pw="$work/pr-$pr"; mkdir -p "$pw"; k=0; : > "$pw/items.md"; pc_rc=""
  [[ "$head" =~ ^[0-9a-f]{40}$ ]] || { say "PR $pr: head sha unreadable; skipped"; return; }
  [[ "$base" =~ ^[A-Za-z0-9][A-Za-z0-9._/-]{0,100}$ ]] || { say "PR $pr: base unreadable; skipped"; return; }
  api_get "repos/$REPO/issues/$i" "$pw/issue.json" || { say "PR $pr: issue #$i unreadable; skipped"; return; }
  labels="$(jq -r '[.labels[].name] | join(",")' "$pw/issue.json")" || { say "PR $pr: labels of #$i unreadable; skipped"; return; }
  labels=",$labels,"
  case "$labels" in *,needs-po,* | *,prereview-stuck,* | *,$HOLD,*) say "PR $pr (#$i): held by a label; skipped"; return ;; esac
  if cloud_and_build "$labels"; then hold "$i" "the issue carries both $CLOUD and agent-build; remove one"; return; fi
  if issue_building "$i"; then say "PR $pr (#$i): a build is queued or running; waits"; return; fi
  api_get "repos/$REPO/commits/$head" "$pw/commit.json" || { say "PR $pr: head commit unreadable; skipped"; return; }
  head_date="$(jq -r '.commit.committer.date // ""' "$pw/commit.json")"
  [[ "$head_date" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:]{8}Z$ ]] || { say "PR $pr: head date unreadable; skipped"; return; }
  # Every per-head count is "since the head commit's date", which the builder writes. A date in the
  # future would keep those counts at zero and lift every repeat limit, so such a head is held.
  if ! jq -e -n --arg d "$head_date" '($d | fromdateiso8601) <= (now + 600)' > /dev/null 2>&1; then
    hold "$i" "the head ${head:0:9} of PR $pr has a commit date in the future ($head_date)"
    return
  fi

  # A base that is gone, or whose own PR is closed or merged, strands the PR (#1545).
  if [ "$base" != main ] && [ "$base" != "$FIRST_BASE" ]; then
    base_state "$base"
    case "$base_st" in
      live) ;;
      dead) retarget_pr "$i" "$pr" "$branch" "$head" "$base" "$head_date"; return ;;
      *) say "PR $pr (#$i): base $base could not be read; skipped"; return ;;
    esac
  fi

  # The bot's comments as {id, at, first, body}; the usage comment ("Automated review run:") is not a
  # review. Read first, because UI checks run only once the pre-review of this head approved it
  # (owner, 2026-12-18): a round runs CI (light set) and Script tests, the full UI suite runs once.
  api_list "repos/$REPO/issues/$pr/comments?per_page=100" "$pw/comments.json" || { say "PR $pr: comments unreadable; skipped"; return; }
  jq --arg bot "$BOT" '[.[] | select(.user.login == $bot) | {id, at: .created_at, body: (.body // ""), first: ((.body // "") | split("\n")[0])}]' \
    "$pw/comments.json" > "$pw/bot.json" || { say "PR $pr: comments unreadable; skipped"; return; }
  pre="$(jq -r --arg h "Head: $head" '[.[] | select((.first | startswith("Pre-review (")) and ((.first | contains("HEAD MOVED")) | not)
    and (.body | split("\n") | map(sub("\r$"; "")) | .[2] // "") == $h)] | sort_by(.at) | last | .id // empty' "$pw/bot.json")"
  pre_v=""
  [ -z "$pre" ] || pre_v="$(verdict_of "$pre")"
  checks="ci.yml script-tests.yml"
  [ "$pre_v" != APPROVE ] || checks="$checks ui-checks.yml"

  # a. CI and Script tests at the head, and UI checks once the pre-review approved it.
  api_runs "repos/$REPO/actions/runs?head_sha=$head&per_page=100" "$pw/runs.json" || { say "PR $pr: runs at the head unreadable; skipped"; return; }
  for wf in $checks; do
    st="$(jq -r --arg f "$wf" '[.[] | select((.path // "" | split("/") | last | split("@") | first) == $f)] as $r
      | [($r | map(select(.status == "completed" and .conclusion == "success")) | length),
         ($r | map(select(.status != "completed" and .status != "waiting" and .status != "action_required")) | length),
         ($r | map(select(.status == "completed" and (.conclusion as $c | ["failure", "timed_out", "cancelled", "startup_failure", "stale"] | any(.[]; . == $c)))) | length),
         (($r | map(select(.status == "completed" and (.conclusion == "failure" or .conclusion == "timed_out"))) | sort_by(.created_at) | last | .id) // "")]
      | map(tostring) | join(" ")' "$pw/runs.json")" || { say "PR $pr: runs at the head unreadable; skipped"; return; }
    read -r succ pend red rid <<< "$st"
    if [ "${succ:-0}" -gt 0 ]; then continue; fi
    if [ "${pend:-0}" -gt 0 ]; then waiting="$waiting $wf"; continue; fi
    case "${red:-0}" in
      0) missing="$missing $wf" ;;
      1) rerun="$rerun $wf" ;;
      *) red2="$red2 $wf:$red:${rid:-}" ;;
    esac
  done
  if [ -n "$waiting" ]; then say "PR $pr (#$i): waits for$waiting"; return; fi
  if [ -n "$missing$rerun" ]; then
    for wf in $missing $rerun; do dispatch_check "$wf" "$branch"; done
    return
  fi
  if [ -n "$red2" ]; then
    local entry name jobs runs_red infra_only=1
    for entry in $red2; do
      wf="${entry%%:*}"; rid="${entry##*:}"; runs_red="${entry#*:}"; runs_red="${runs_red%%:*}"
      # Red twice with no failure run to read (cancelled or stale only): nothing to brief from, held.
      [[ "$rid" =~ ^[0-9]{1,20}$ ]] || { hold "$i" "$wf is red twice at ${head:0:9} with no failed run to read (cancelled or stale)"; return; }
      error_lines "$rid" "$pw/err-$wf" || { say "PR $pr: the log of run $rid is unreadable; skipped"; return; }
      api_get "repos/$REPO/actions/runs/$rid/jobs?per_page=100" "$pw/jobs.json" || { say "PR $pr: the jobs of run $rid are unreadable; skipped"; return; }
      jobs="$(jq -r '[.jobs[] | select(.conclusion == "failure") | .name] | join(", ")' "$pw/jobs.json")"
      name="$(jq -r --arg id "$rid" '[.[] | select((.id | tostring) == $id) | .name][0] // "A workflow"' "$pw/runs.json")"
      all_infra "$pw/err-$wf" || infra_only=0
      if [ ! -s "$pw/err-$wf" ]; then hold "$i" "$wf is red at ${head:0:9} and its log has no readable error lines"; return; fi
      item_red "$name" "$rid" "${jobs:-unknown}" "$pw/err-$wf" "$base"
    done
    if [ "$infra_only" = 1 ]; then
      # An outage red is not the PR's fault: run it again, at most three runs per head.
      for entry in $red2; do
        wf="${entry%%:*}"; runs_red="${entry#*:}"; runs_red="${runs_red%%:*}"
        if [ "$runs_red" -ge 3 ]; then hold "$i" "$wf red three times at ${head:0:9}, every error line the mirror or the network"; return; fi
      done
      for entry in $red2; do dispatch_check "${entry%%:*}" "$branch"; done
      return
    fi
    # The precheck hits go in the same round when its status is not success.
    if api_get "repos/$REPO/commits/$head/statuses?per_page=100" "$pw/statuses.json" \
      && [ "$(jq -r '[.[] | select(.context == "agent-precheck")][0].state // "missing"' "$pw/statuses.json")" != success ]; then
      jq -r --argjson n "$pr" '.[] | select(.number == $n) | .body // ""' "$work/pulls.json" > "$pw/prbody.md"
      run_precheck "$base" "$branch" "$head" "$pw/prbody.md"
      [ "$pc_rc" = 1 ] && [ -n "$(blocking_hits)" ] && item_precheck
    fi
    write_brief "$i" "$pr" "$head" "$branch" && fix_round "$i" "$branch" "$head_date" "red twice at ${head:0:9}"
    return
  fi

  # b. The agent-precheck status at the head.
  api_get "repos/$REPO/commits/$head/statuses?per_page=100" "$pw/statuses.json" || { say "PR $pr: statuses unreadable; skipped"; return; }
  if [ "$(jq -r '[.[] | select(.context == "agent-precheck")][0].state // "missing"' "$pw/statuses.json")" != success ]; then
    jq -r --argjson n "$pr" '.[] | select(.number == $n) | .body // ""' "$work/pulls.json" > "$pw/prbody.md"
    run_precheck "$base" "$branch" "$head" "$pw/prbody.md"
    case "$pc_rc" in
      0 | 3)
        local desc="No mechanical slips found."
        if [ "$pc_rc" = 3 ]; then desc="$(grep -c . "$pw/pc.out" | tr -d ' ') warnings, not blocking"; fi
        write_api "agent-precheck success on PR $pr (${desc})" -X POST "repos/$REPO/statuses/$head" \
          -f state=success -f context=agent-precheck -f "description=$(printf '%s' "$desc" | cut -c1-130)" || return
        ;;
      1)
        [ -n "$(blocking_hits)" ] || { say "PR $pr: the precheck failed with no readable hit; skipped"; return; }
        item_precheck
        write_brief "$i" "$pr" "$head" "$branch" && fix_round "$i" "$branch" "$head_date" "precheck hits at ${head:0:9}"
        return
        ;;
      *) say "PR $pr: the precheck could not run (exit $pc_rc); skipped"; return ;;
    esac
  fi

  # c. The pre-review of this head.
  rv="$(reviews_of "$pr")" || { say "PR $pr: review runs unreadable; skipped"; return; }
  if printf '%s' "$rv" | jq -e 'any(.[]; .status != "completed")' > /dev/null; then say "PR $pr (#$i): a review run is queued or running; waits"; return; fi
  if [ -z "$pre" ]; then
    if [ "$(printf '%s' "$rv" | jq --arg s "$head_date" '[.[] | select(.m == "prereview" and .created_at >= $s)] | length')" -ge 2 ]; then
      hold "$i" "two pre-review runs for PR $pr ended with no pre-review of ${head:0:9}"
      return
    fi
    dispatch "pre-review of PR $pr (#$i)" agent-review.yml --ref main -f prs="$pr" -f model=prereview
    return
  fi
  case "$pre_v" in
    CHANGES) fix_round "$i" "$branch" "$head_date" "pre-review CHANGES at ${head:0:9}"; return ;;
    APPROVE) ;;
    *) hold "$i" "the pre-review of PR $pr at ${head:0:9} has no readable verdict"; return ;;
  esac

  # d. The paid review, after an approving pre-review.
  npaid="$(jq '[.[] | select(.first | startswith("Automated review ("))] | length' "$pw/bot.json")"
  # A paid review names the head it read (`Head:`, line 3, where the publisher writes it; the same line
  # in the reviewer's text does not count); one for this head wins (#1480). An older one without the
  # line is matched by time, as before.
  local paid_for_head=""
  paid_for_head="$(jq -r --arg h "Head: $head" '[.[] | select((.first | startswith("Automated review (")) and ((.first | contains("HEAD MOVED")) | not)
    and (.body | split("\n") | map(sub("\r$"; "")) | .[2] // "") == $h)] | sort_by(.at) | last | .id // empty' "$pw/bot.json")"
  paid_id="$(jq -r --arg s "$head_date" '[.[] | select((.first | startswith("Automated review (")) and ((.first | contains("HEAD MOVED")) | not)
    and .at > $s)] | sort_by(.at) | last | .id // empty' "$pw/bot.json")"
  [ -z "$paid_for_head" ] || paid_id="$paid_for_head"
  if [ -n "$paid_id" ]; then
    paid_v="$(verdict_of "$paid_id")"
    case "$paid_v" in
      APPROVE)
        if [ -z "$paid_for_head" ]; then
          say "PR $pr (#$i): paid review APPROVE with no Head: line for ${head:0:9}; waits for the owner's gate"
        elif jq -r --argjson id "$paid_id" '.[] | select(.id == $id) | .body' "$pw/bot.json" | tr -d '\r' | grep -qxF "needs fable final"; then
          say "PR $pr (#$i): paid review APPROVE needs a Fable final review; waits for the owner"
        elif not_ready_holds "$pr" "$i" "$head"; then
          : # The gate refused this head and nothing changed since: another run would refuse it again.
        elif [ -n "$(gate_mark "$head" timeout "$(iso_ago 3600)")" ]; then
          # The checks of this head ran out of time in the last hour: let the runner queue drain first.
          # The gate itself holds a head after GATE_MAX_TIMEOUTS timeouts.
          say "PR $pr (#$i): the merge gate timed out on this head in the last hour; next pass"
        else
          start_gate "$pr" "$i"
        fi ;;
      CHANGES)
        if [ "$npaid" -ge 3 ]; then hold "$i" "3 paid reviews of PR $pr used and not approved"; return; fi
        jq -r --argjson id "$paid_id" '.[] | select(.id == $id) | .body' "$pw/bot.json" > "$pw/paid.md"
        item_paid "$pw/paid.md"
        write_brief "$i" "$pr" "$head" "$branch" && fix_round "$i" "$branch" "$head_date" "paid review CHANGES at ${head:0:9}"
        ;;
      *) hold "$i" "the paid review of PR $pr has no readable verdict" ;;
    esac
    return
  fi
  paid_after="$(printf '%s' "$rv" | jq --arg s "$head_date" '[.[] | select(.m != "prereview" and .created_at >= $s)] | length')"
  if [ "$paid_after" -ge 1 ]; then hold "$i" "a paid review run for PR $pr ended with no review comment"; return; fi
  if [ "$npaid" -ge 3 ]; then hold "$i" "3 paid reviews of PR $pr used and not approved"; return; fi
  if [ "$paid24" -ge "$NIGHT_PAID_CAP" ]; then say "PR $pr (#$i): paid review waits ($paid24 in 24 hours, NIGHT_PAID_CAP $NIGHT_PAID_CAP)"; return; fi
  dispatch "paid review (auto) of PR $pr (#$i)" agent-review.yml --ref main -f prs="$pr" -f model=auto && paid24=$((paid24 + 1))
}

# The newest PR per issue: this repository, the Actions bot or the owner, head agent/<issue>-...
jq -r --arg repo "$REPO" --arg bot "$BOT" --arg owner "$OWNER" '[.[]
  | select(.head.repo.full_name == $repo and (.user.login == $bot or .user.login == $owner))
  | select(.head.ref | test("^agent/[0-9]{1,9}-[A-Za-z0-9._-]+$"))
  | {i: (.head.ref | capture("^agent/(?<i>[0-9]+)-").i | tonumber), n: .number, ref: .head.ref, sha: .head.sha, base: .base.ref}]
  | group_by(.i) | map(max_by(.n)) | sort_by(.i) | .[] | "\(.i) \(.n) \(.ref) \(.sha) \(.base)"' "$work/pulls.json" > "$work/prs.txt" \
  || { echo "agent-autopilot: the pull requests could not be parsed; nothing done" >&2; exit 1; }
while read -r i pr branch head base; do
  [ -n "${i:-}" ] || continue
  process_pr "$i" "$pr" "$branch" "$head" "$base"
done < "$work/prs.txt"

# g. The night queue: first rounds for refined stories with no open agent PR.
if api_list "repos/$REPO/issues?state=open&labels=queue%3Anight,refined,agent-build&per_page=100" "$work/night.json"; then
  jq -r --arg owner "$OWNER" '[.[] | select((has("pull_request") | not) and .user.login == $owner)
    | {n: .number, labels: [.labels[].name]}
    | . + {rank: ([.labels[] | capture("^rank:(?<r>[0-9]{1,6})$").r | tonumber] | first)}]
    | sort_by(if .rank == null then [1, .n] else [0, .rank] end) | .[] | "\(.n) ,\(.labels | join(",")),"' "$work/night.json" > "$work/night.txt" \
    || { say "night queue unreadable; no first rounds"; : > "$work/night.txt"; }
  while read -r i labels; do
    [ -n "${i:-}" ] || continue
    case "$labels" in *,needs-po,* | *,prereview-stuck,* | *,$HOLD,*) continue ;; esac
    if jq -e --arg p "agent/$i-" 'any(.[]; .head.ref | startswith($p))' "$work/pulls.json" > /dev/null; then continue; fi
    if issue_building "$i"; then continue; fi
    if cloud_and_build "$labels"; then hold "$i" "the issue carries both $CLOUD and agent-build; remove one"; continue; fi
    if [ -z "$build_model" ]; then say "#$i: no first round: AGENT_OPENROUTER_MODEL is not a deepseek/ slug"; continue; fi
    if [ "$busy" -ge "$MAX_BUILDS" ]; then say "#$i: first round waits ($busy builds running, MAX_BUILDS $MAX_BUILDS)"; continue; fi
    if [ "$(builds_on_base "$i" "$FIRST_BASE" "$since24")" -ge 2 ]; then hold "$i" "two first rounds in 24 hours opened no PR"; continue; fi
    # The label comes off before the dispatch (fail closed): a story whose PR later merges or closes
    # keeps its issue open, and with the label still on it would get a second first round.
    if [ "$dry" != 1 ]; then
      write_api "remove queue:night from #$i (its first round is dispatched now)" -X DELETE "repos/$REPO/issues/$i/labels/queue:night" \
        || { say "#$i: queue:night could not be removed; no first round"; continue; }
    fi
    dispatch "first round for #$i on $FIRST_BASE" agent-build.yml --ref main -f issue="$i" -f provider=openrouter \
      -f openrouter_model="$build_model" -f max_turns=150 -f max_budget_usd=50 -f base="$FIRST_BASE" && busy=$((busy + 1))
  done < "$work/night.txt"
else
  say "night queue unreadable; no first rounds"
fi

[ -n "$actions" ] || actions="- nothing to do"$'\n'
printf 'agent-autopilot summary (%s builds running, %s paid reviews in 24 hours%s):\n%s' "$busy" "$paid24" "$([ "$dry" = 1 ] && echo ', DRY')" "$actions"
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
  { echo "### Agent autopilot$([ "$dry" = 1 ] && echo ' (dry run)')"; echo; printf '%s' "$actions"; } >> "$GITHUB_STEP_SUMMARY"
fi
exit 0
