#!/usr/bin/env bash
# The merge gate (.github/workflows/agent-merge-gate.yml): lands approved agent PRs on the
# integration branch with no Mac step (docs/AGENT_BUILDS.md, "Merge gate (GitHub)").
#
# One run:
#   1. Reads the open PRs and keeps the ready ones: head `agent/<issue>-...` in this repository,
#      opened by the Actions bot, base the integration branch or an older round of the same story
#      (`agent/<issue>-...`), no hold label on the PR or its issue (the issue opened by the owner),
#      the latest paid review (`Automated review (`) by the bot has `Head: <current head>` as its
#      line 3 (where the publisher writes it; the line anywhere else does not count), no HEAD MOVED, no `needs fable final`, exactly one `VERDICT: APPROVE`, the PR
#      labeled review:approve, the agent-precheck status success at the head, and Red first success
#      when the issue is labeled check:script (the review gate's rule, scripts/agent-review-lib.sh).
#      A PR with a paid review of its current head that is not ready gets a `Merge gate: not ready`
#      comment for that head, so the autopilot does not start the gate for it again while nothing
#      that could change the answer happened (gate_marker_state in agent-review-lib.sh); a new marker
#      is written only when there is none for the head or the latest one is stale.
#   2. Batches up to GATE_MAX_BATCH of them (oldest first, one PR per issue). A PR that was in a red
#      batch once at this head goes alone; twice, or red alone, holds its issue (autopilot-hold).
#   3. Squashes each onto the integration branch tip, one commit each. A PR that does not apply is
#      skipped: when it does not apply on the bare tip either, its agent-precheck status is set to
#      failure, so the autopilot reruns the precheck (check 7, merge-tree) and sends it back. The
#      gate never resolves a conflict.
#   4. The name check: the file paths (old and new), the added lines (diff headers dropped by their
#      position, not by a `+++` pattern) and the commit message with its trailers are matched against
#      the secret AUTOPILOT_LEAK_EXTRA (one extended regex, case-insensitive; empty fails closed). A hit
#      drops the PR and holds its issue; the matched text is never printed. The squash is authored and
#      committed by the Actions bot, so no name the agent chose reaches the commit's author either.
#   5. Reads the workflow's own state (the in-flight stop, below), records the branch for the cleanup
#      step, pushes the batch tip to a NEW branch `feat/gate-<sha12>` (never forced, never reused) and
#      dispatches the full CI, UI checks and Script tests on it, then waits for all three (GATE_WAIT_MINUTES,
#      240: most of a gate's wall time is the runner queue). A green CI run must be the full suite,
#      never the light set.
#   6. Green: runs every readiness rule of step 1 again on a fresh read of each PR (its labels, its
#      issue, its comments, its head: a hold label or a later paid CHANGES during the wait stops it; an
#      unreadable answer is read once more after GATE_RETRY_SECONDS before it counts as moved),
#      reads the workflow's state again and fast-forwards the integration branch to that exact sha with
#      a plain push. If the branch or a head moved or a PR is no longer ready, it starts over on the
#      new tip, at most twice. A push refused while the branch did not move stops the run. Each PR is
#      then closed with a comment naming its commit, and older open rounds of the same story (the
#      same issue number exactly) are closed as superseded. Red: a comment on each PR (with the failing
#      jobs). Red or timed out: the gate branch's runs still going are cancelled, the run is red, nothing
#      reaches the integration branch. A timeout leaves a `Merge gate: timeout` comment per PR; the
#      autopilot waits an hour before it starts the gate for that head again, and the gate holds a head
#      after GATE_MAX_TIMEOUTS (2) timeouts.
#   7. The gate branch is deleted on every exit after its push (landed, red, timeout, a restart, a
#      refused dispatch or push); the workflow's last step deletes it after a cancel or a timeout.
#
# In-flight stop: GATE is read when a run starts and the job token cannot read repository variables,
# so a run in flight is stopped by disabling the workflow (gh workflow disable agent-merge-gate.yml);
# an unreadable state stops it too. GATE_CLEANUP=true runs only the cleanup of the branches recorded in
# GATE_BRANCHES_FILE.
#
# Never pushes a sha whose three checks it did not see green, never forces, never comments the
# matched name. Any GitHub answer that fails or does not parse refuses that PR (or, for the PR list,
# the whole run). DRY=true squashes locally and prints the plan; it pushes, dispatches and writes
# nothing.
#
# Environment: GATE (must be `on`, unless DRY), GH_TOKEN (the job's token: contents, actions,
# pull-requests, issues and statuses write), REPO, ACTOR and TRIGGERING_ACTOR (both must be OWNER),
# AUTOPILOT_LEAK_EXTRA, GATE_MAX_BATCH (4), GATE_WAIT_MINUTES (240), GATE_POLL_SECONDS (60),
# GATE_MAX_TIMEOUTS (2), GATE_RETRY_SECONDS (20), GATE_MARKER_HOURS (24), GATE_BRANCHES_FILE, GATE_CLEANUP,
# GATE_BUDGET_MINUTES (330: no attempt starts that could outrun the job), RUN_URL, DRY, OWNER
# (zernst3), FEAT (feat/audit-report-export). Runs in a checkout whose `origin` is this repository.
# Tested by scripts/test-agent-merge-gate.sh (gh stubbed, git real against a local origin). Bash 3.2.

set -uo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=scripts/agent-review-lib.sh
. "$here/agent-review-lib.sh"
OWNER="${OWNER:-zernst3}"
REPO="${REPO:-${GITHUB_REPOSITORY:-}}"
FEAT="${FEAT:-feat/audit-report-export}"
MAX_BATCH="${GATE_MAX_BATCH:-4}"
WAIT_MINUTES="${GATE_WAIT_MINUTES:-240}"
POLL="${GATE_POLL_SECONDS:-60}"
BUDGET_MINUTES="${GATE_BUDGET_MINUTES:-330}"
MAX_RESTARTS=2
MAX_TIMEOUTS="${GATE_MAX_TIMEOUTS:-2}"
RETRY_PAUSE="${GATE_RETRY_SECONDS:-20}"
# Every gate branch this run pushes is written here ("<branch> <sha>"), so the workflow's last step
# can delete it and cancel its runs even when the job is cancelled or timed out.
BRANCHES_FILE="${GATE_BRANCHES_FILE:-}"
BOT='github-actions[bot]'
HOLD=autopilot-hold
CHECKS="ci.yml ui-checks.yml script-tests.yml"
LIGHT_JOB='Changed crate tests (light set)'
footer='🤖 Generated with [Claude Code](https://claude.com/claude-code)'
zwsp="$(printf '\342\200\213')"
started="$(date +%s)"

case "${DRY:-false}" in
  true | 1) dry=1 ;;
  false | 0 | "") dry=0 ;;
  *) echo "agent-merge-gate: DRY must be true or false" >&2; exit 1 ;;
esac
cleanup_mode=0
[ "${GATE_CLEANUP:-false}" != true ] || cleanup_mode=1
if [ "${GATE:-}" != on ] && [ "$dry" = 0 ] && [ "$cleanup_mode" = 0 ]; then
  echo "agent-merge-gate: off (the repository variable GATE is not 'on'); nothing done"
  exit 0
fi
die() { echo "agent-merge-gate: $*" >&2; exit 1; }
[ -n "${GH_TOKEN:-}" ] || die "no token; failing closed"
[[ "$REPO" =~ ^[A-Za-z0-9._-]+/[A-Za-z0-9._-]+$ ]] || die "REPO is not owner/name"
if [ "$cleanup_mode" = 0 ]; then
  [ "${ACTOR:-}" = "$OWNER" ] && [ "${TRIGGERING_ACTOR:-}" = "$OWNER" ] \
    || die "only $OWNER may run the gate (actor '${ACTOR:-}', triggering actor '${TRIGGERING_ACTOR:-}')"
fi
[[ "$MAX_BATCH" =~ ^[1-8]$ ]] || die "GATE_MAX_BATCH must be 1 to 8"
[[ "$WAIT_MINUTES" =~ ^[0-9]{1,3}$ ]] || die "GATE_WAIT_MINUTES must be a whole number"
[[ "$POLL" =~ ^[0-9]{1,4}$ ]] || die "GATE_POLL_SECONDS must be a whole number"
[[ "$BUDGET_MINUTES" =~ ^[0-9]{1,4}$ ]] || die "GATE_BUDGET_MINUTES must be a whole number"
[[ "$MAX_TIMEOUTS" =~ ^[1-9]$ ]] || die "GATE_MAX_TIMEOUTS must be 1 to 9"
[[ "$RETRY_PAUSE" =~ ^[0-9]{1,3}$ ]] || die "GATE_RETRY_SECONDS must be a whole number"
[ "$cleanup_mode" = 1 ] || [ -n "${AUTOPILOT_LEAK_EXTRA:-}" ] || die "the secret AUTOPILOT_LEAK_EXTRA is empty, so the name check cannot run; nothing landed"
# A bad pattern is exit 2: refuse now rather than read every diff as a hit.
printf 'x\n' | grep -i -E -- "${AUTOPILOT_LEAK_EXTRA:-x}" > /dev/null 2>&1
[ $? -le 1 ] || die "AUTOPILOT_LEAK_EXTRA is not a valid extended regex; nothing landed"
# Every git write here (the squash merge as well as its commit) is the Actions bot's. A hosted runner
# has no git identity and git will not guess one there, so without these the squash merge itself
# fails and every PR is skipped (the first live dry run did exactly that).
export GIT_AUTHOR_NAME="$BOT" GIT_COMMITTER_NAME="$BOT"
export GIT_AUTHOR_EMAIL="41898282+github-actions[bot]@users.noreply.github.com"
export GIT_COMMITTER_EMAIL="$GIT_AUTHOR_EMAIL"

work="$(mktemp -d "${TMPDIR:-/tmp}/agent-merge-gate.XXXXXX")" || die "no temp folder"
wt="$work/wt"
repo_dir="$(pwd)"
trap 'cd "$repo_dir" && git worktree remove --force "$wt" > /dev/null 2>&1; rm -rf "$work"' EXIT
log=""
say() { echo "agent-merge-gate: $*"; log="${log}- $*"$'\n'; }
finish() { # exit-code
  [ -n "$log" ] || log="- nothing to do"$'\n'
  if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
    { echo "### Merge gate$([ "$dry" = 1 ] && echo ' (dry run)')"; echo; printf '%s' "$log"; } >> "$GITHUB_STEP_SUMMARY"
  fi
  exit "$1"
}

# --- reads: non-zero unless the answer arrived and parses ---
api_get() { # endpoint outfile
  gh api "$1" > "$2" 2> /dev/null || return 1
  [ -s "$2" ] && jq -e 'type == "object" or type == "array"' "$2" > /dev/null 2>&1
}
api_list() { # endpoint outfile: every page's array, merged
  gh api --paginate "$1" > "$2.raw" 2> /dev/null || return 1
  [ -s "$2.raw" ] || return 1
  jq -s 'if length > 0 and all(.[]; type == "array") then add else error("not a list") end' "$2.raw" > "$2" 2> /dev/null
}
api_runs() { # endpoint outfile
  gh api --paginate "$1" > "$2.raw" 2> /dev/null || return 1
  [ -s "$2.raw" ] || return 1
  jq -s 'if length > 0 and all(.[]; type == "object" and (.workflow_runs | type) == "array") then [.[].workflow_runs[]] else error("not runs") end' "$2.raw" > "$2" 2> /dev/null
}
# --- writes: DRY prints them instead ---
write_api() { # description, then the `gh api` arguments
  local what="$1"; shift
  if [ "$dry" = 1 ]; then say "DRY would: $what"; return 0; fi
  if gh api "$@" > /dev/null 2> "$work/err"; then say "did: $what"; return 0; fi
  say "FAILED: $what ($(head -c 200 "$work/err" | tr '\n' ' '))"
  return 1
}
comment() { # pr file description
  write_api "$3" -X POST "repos/$REPO/issues/$1/comments" -F "body=@$2"
}
hold() { # issue reason
  if [ "$dry" = 1 ]; then say "DRY would label #$1 $HOLD: $2"; return 0; fi
  gh api -X POST "repos/$REPO/labels" -f "name=$HOLD" -f color=b60205 > /dev/null 2>&1 || true
  write_api "label #$1 $HOLD: $2" -X POST "repos/$REPO/issues/$1/labels" -f "labels[]=$HOLD"
}
# The push uses the token through a credential helper that reads it from the environment, so it
# never appears in a command line or the remote URL. Never forced: a ref that moved rejects it.
git_push() { # refspec
  git -c credential.helper= \
    -c 'credential.helper=!f() { test "$1" = get || exit 0; echo username=x-access-token; echo "password=$GH_TOKEN"; }; f' \
    push -q origin "$1" > "$work/push.err" 2>&1
}
fetch_ref() { # branch: into refs/remotes/origin/<branch>
  git fetch --no-tags -q origin "+refs/heads/$1:refs/remotes/origin/$1" > /dev/null 2>&1
}
# The gate's own runs still going at a sha it gives up on are cancelled: they would only spend runners.
# Only runs of the gate branch: after a landing the same sha is the integration branch's tip, and a run
# started there (a Red first run, a push run) is not the gate's to cancel.
cancel_rest() { # sha gate-branch
  local id
  [[ "${2:-}" =~ ^feat/gate-[0-9a-f]{12}$ ]] || return 0
  api_runs "repos/$REPO/actions/runs?head_sha=$1&per_page=100" "$work/left.json" || return 0
  for id in $(jq -r --arg br "$2" '.[] | select(.status != "completed" and .head_branch == $br) | .id' "$work/left.json"); do
    [[ "$id" =~ ^[0-9]{1,20}$ ]] || continue
    write_api "cancel run $id at ${1:0:9}" -X POST "repos/$REPO/actions/runs/$id/cancel" || true
  done
}
# A gate branch is never left behind: on every way out its unfinished runs are cancelled and it is
# deleted (after a landing its runs are done and its commits are on the integration branch).
drop_branch() { # branch sha
  [[ "$1" =~ ^feat/gate-[0-9a-f]{12}$ ]] || return 0
  [[ "$2" =~ ^[0-9a-f]{40}$ ]] && cancel_rest "$2" "$1"
  if git_push ":refs/heads/$1"; then say "deleted $1"; else say "the gate branch $1 could not be deleted (or was gone already)"; fi
}
# The in-flight stop. GATE is read when the run starts; the job token cannot read repository
# variables, so right before each push the gate reads its own workflow's state instead: disabling it
# (gh workflow disable agent-merge-gate.yml) stops a run in flight before anything else is pushed.
# An answer that cannot be read stops it too.
still_on() {
  api_get "repos/$REPO/actions/workflows/agent-merge-gate.yml" "$work/wf.json" \
    && [ "$(jq -r '.state // ""' "$work/wf.json")" = active ]
}

# A gate comment: first line `Merge gate: <result>`, then `Head: <sha>` so the next run can tell
# which head it was about. A red-batch sends the PR alone next time; red-alone, or a second
# red-batch, holds it.
gate_comment() { # pr head result text-file
  {
    echo "Merge gate: $3"
    echo
    echo "Head: $2"
    echo
    cat "$4"
    echo
    [ -z "${RUN_URL:-}" ] || { echo "Gate run: $RUN_URL"; echo; }
    echo "$footer"
  } > "$work/gc-$1.md"
  comment "$1" "$work/gc-$1.md" "comment on PR $1 ($3)"
}

if [ "$cleanup_mode" = 1 ]; then
  # The workflow's last step: drop every gate branch this run recorded (it may be gone already).
  [ -n "$BRANCHES_FILE" ] && [ -s "$BRANCHES_FILE" ] || { echo "agent-merge-gate: no gate branch to clean up"; exit 0; }
  while read -r br sha; do [ -n "${br:-}" ] && drop_branch "$br" "${sha:-}"; done < "$BRANCHES_FILE"
  finish 0
fi

# The `Head:` line a publisher wrote sits at a fixed place: line 3 of the comment (the first line, a
# blank line, then `Head: <sha>`). A `Head:` line anywhere else is the reviewer's own text and never
# counts. jq: the comment's third line, or "".
HEAD3='(.body // "" | split("\n") | map(sub("\r$"; "")) | .[2] // "")'

# --- readiness of one PR: prints `<word> <reason>`, the word one of
#   ready <tries>  ready; tries is 1 when it was in a red batch at this head (it goes alone)
#   hold           the gate already failed with this head too often: hold its issue
#   not            refused for a reason only a new head or the owner changes (a marker may be left)
#   wait           refused for now (an answer that could not be read, the precheck status)
# It writes $work/p-<n>.* for the caller: .bot (the bot's comments), .paidhead (exists when a paid
# review of this head exists, so the autopilot would start the gate for it), .timeouts.
ready_pr() { # pr-number [pr-json-file: a fresh copy of the PR; default: the open PR list]
  local n="$1" pj="$work/p-$1" ref head base issue labels first want precheck rf_sha rf tries timeouts
  rm -f "$pj.paidhead" "$pj.timeouts"
  if [ -n "${2:-}" ]; then
    cp "$2" "$pj.json" || { echo "wait the PR is unreadable"; return; }
  else
    jq --argjson n "$n" '.[] | select(.number == $n)' "$work/pulls.json" > "$pj.json" || { echo "wait the PR is unreadable"; return; }
  fi
  ref="$(jq -r '.head.ref // ""' "$pj.json")"; head="$(jq -r '.head.sha // ""' "$pj.json")"; base="$(jq -r '.base.ref // ""' "$pj.json")"
  [[ "$head" =~ ^[0-9a-f]{40}$ ]] || { echo "wait head sha unreadable"; return; }
  [[ "$ref" =~ ^agent/[0-9]{1,9}-[A-Za-z0-9._-]+$ ]] || { echo "not the head $ref is not an agent branch"; return; }
  jq -e --arg repo "$REPO" --arg bot "$BOT" '.state == "open" and .head.repo.full_name == $repo and .user.login == $bot' "$pj.json" > /dev/null 2>&1 \
    || { echo "not closed, from a fork or not opened by the Actions bot"; return; }
  issue="${ref#agent/}"; issue="${issue%%-*}"
  api_list "repos/$REPO/issues/$n/comments?per_page=100" "$pj.comments" || { echo "wait comments unreadable"; return; }
  jq --arg bot "$BOT" '[.[] | select(.user.login == $bot) | {id, at: .created_at, body: (.body // ""),
    first: ((.body // "") | split("\n")[0] | sub("\r$"; ""))}] | sort_by(.at, .id)' "$pj.comments" > "$pj.bot" \
    || { echo "wait comments unreadable"; return; }
  if jq -e --arg h "Head: $head" "any(.[]; (.first | startswith(\"Automated review (\")) and $HEAD3 == \$h)" "$pj.bot" > /dev/null; then
    : > "$pj.paidhead"
  fi
  labels=",$(jq -r '[.labels[].name] | join(",")' "$pj.json"),"
  case "$labels" in *,$HOLD,* | *,needs-po,* | *,prereview-stuck,* | *,needs-fable-final,* | *,review:changes,*)
    echo "not held by a label on the PR"; return ;; esac
  case "$labels" in *,review:approve,*) ;; *) echo "not no review:approve label"; return ;; esac
  if [ "$base" != "$FEAT" ] && ! [[ "$base" =~ ^agent/${issue}-[A-Za-z0-9._-]+$ ]]; then echo "not base $base is neither $FEAT nor an older round of #$issue"; return; fi
  api_get "repos/$REPO/issues/$issue" "$pj.issue" || { echo "wait issue #$issue unreadable"; return; }
  [ "$(jq -r '.user.login // ""' "$pj.issue")" = "$OWNER" ] || { echo "not issue #$issue was not opened by $OWNER"; return; }
  labels=",$(jq -r '[.labels[].name] | join(",")' "$pj.issue"),"
  case "$labels" in *,$HOLD,* | *,needs-po,* | *,prereview-stuck,*) echo "not issue #$issue is held by a label"; return ;; esac
  # The latest paid review must be for this head: its publisher-written Head: line (line 3).
  jq '[.[] | select(.first | startswith("Automated review ("))] | last // empty' "$pj.bot" > "$pj.paid"
  [ -s "$pj.paid" ] || { echo "not no paid review"; return; }
  first="$(jq -r '.first' "$pj.paid")"
  case "$first" in *"HEAD MOVED"*) echo "not the latest paid review says HEAD MOVED"; return ;; esac
  [ "$(jq -r "$HEAD3" "$pj.paid")" = "Head: $head" ] || { echo "not the latest paid review is not for the head ${head:0:9} (its line 3 is not Head: ${head:0:9}...)"; return; }
  jq -r '.body' "$pj.paid" | tr -d '\r' > "$pj.paid.md"
  ! grep -qxF "needs fable final" "$pj.paid.md" || { echo "not needs a Fable final review"; return; }
  [ "$(body_verdict < "$pj.paid.md")" = APPROVE ] || { echo "not the latest paid review is not one clean VERDICT: APPROVE"; return; }
  # The autopilot reruns the precheck when its status is not success, so this is not a marker.
  api_get "repos/$REPO/commits/$head/statuses?per_page=100" "$pj.st" || { echo "wait statuses unreadable"; return; }
  precheck="$(jq -r '[.[] | select(.context == "agent-precheck")][0].state // "missing"' "$pj.st")"
  [ "$precheck" = success ] || { echo "wait agent-precheck is $precheck"; return; }
  if jq -e '[.labels[].name] | index("check:script") != null' "$pj.issue" > /dev/null; then
    rf_sha="$head"
    if [ "$base" != "$FEAT" ]; then
      want="$(first_round_pr "$issue" "$OWNER" "$n")" || { echo "wait the first round of #$issue unreadable"; return; }
      [ -n "$want" ] || { echo "not no first round PR of #$issue for its Red first result"; return; }
      rf_sha="${want#* }"
    fi
    rf="$(red_first_state "$rf_sha")" || { echo "wait Red first unreadable"; return; }
    [ "$rf" = success ] || { echo "not Red first is $rf"; return; }
  fi
  # Earlier gate tries at this head: red twice, or red alone, or GATE_MAX_TIMEOUTS timeouts hold it.
  tries="$(jq --arg h "Head: $head" "[.[] | select((.first == \"Merge gate: red-batch\" or .first == \"Merge gate: red-alone\") and $HEAD3 == \$h)] | length" "$pj.bot")" \
    || { echo "wait comments unreadable"; return; }
  timeouts="$(jq --arg h "Head: $head" "[.[] | select(.first == \"Merge gate: timeout\" and $HEAD3 == \$h)] | length" "$pj.bot")" \
    || { echo "wait comments unreadable"; return; }
  echo "$timeouts" > "$pj.timeouts"
  if jq -e --arg h "Head: $head" "any(.[]; .first == \"Merge gate: red-alone\" and $HEAD3 == \$h)" "$pj.bot" > /dev/null || [ "$tries" -ge 2 ]; then
    echo "hold the gate already failed with this head ${head:0:9} ($tries red tries)"; return
  fi
  if [ "$timeouts" -ge "$MAX_TIMEOUTS" ]; then
    echo "hold the checks timed out $timeouts times with this head ${head:0:9}"; return
  fi
  echo "ready $tries"
}

# Whether PR n needs a new `Merge gate: not ready` marker for its head: none yet, or the latest one is
# stale. An answer that cannot be read writes none (the marker is only a comment; the next run tries).
marker_needed() { # pr issue head
  local at st
  at="$(jq -r --arg h "Head: $3" "[.[] | select(.first == \"Merge gate: not ready\" and $HEAD3 == \$h)] | last | .at // \"\"" "$work/p-$1.bot")" || return 1
  [ -n "$at" ] || return 0
  st="$(gate_marker_state "$1" "$2" "$3" "$at" "$work/p-$1.bot")" || { say "PR $1: whether its not-ready marker is stale could not be read; no new marker"; return 1; }
  case "$st" in stale*) say "PR $1: its not-ready marker is ${st#stale: }"; return 0 ;; esac
  return 1
}

# A ready PR the squash step skips (nothing to land, its branch at another sha, the squash failed)
# gets a `not ready` marker too: with none, the autopilot would start a gate run for it every pass.
# The same rule as for a refused PR: written only when none holds for the head (marker_needed).
skip_mark() { # pr issue head reason
  marker_needed "$1" "$2" "$3" || return 0
  printf 'The merge gate does not take this head: %s.

The autopilot does not start the gate for this head again until something changes (a label, a review, Red first, a new head) or a day passes.
' "$4" > "$work/nr.md"
  gate_comment "$1" "$3" "not ready" "$work/nr.md"
}

# --- one attempt: build the batch on the current tip; sets batch, tip, gate_sha ---
build_batch() {
  local n verdict issue ref head picked=0 commits title range top
  batch=""; : > "$work/batch.txt"
  fetch_ref "$FEAT" || { say "could not fetch $FEAT"; return 1; }
  tip="$(git rev-parse "refs/remotes/origin/$FEAT")" || return 1
  # The squashes happen in a worktree of their own: the checkout this script runs from stays as it is.
  if [ ! -d "$wt" ]; then
    git worktree add -q --detach "$wt" "$tip" > /dev/null 2>&1 || { say "could not make a worktree at $FEAT"; return 1; }
  fi
  git -C "$wt" checkout -q --detach "$tip" 2> /dev/null || { say "could not check out $FEAT"; return 1; }
  cd "$wt" || return 1
  # Candidates: this repository, the Actions bot, an agent/<issue>- head; the newest PR per issue.
  jq -r --arg repo "$REPO" --arg bot "$BOT" '[.[] | select(.head.repo.full_name == $repo and .user.login == $bot
      and (.head.ref | test("^agent/[0-9]{1,9}-[A-Za-z0-9._-]+$")))
    | {i: (.head.ref | capture("^agent/(?<i>[0-9]+)-").i), n: .number}] | group_by(.i) | map(max_by(.n)) | sort_by(.n) | .[] | .n' \
    "$work/pulls.json" > "$work/cands.txt" || { say "the pull requests could not be parsed"; return 1; }
  : > "$work/ready.txt"
  urgent_issues > "$work/urgent.txt" 2> /dev/null || { say "the urgent issues could not be read"; return 1; }
  while read -r n; do
    [ -n "$n" ] || continue
    verdict="$(ready_pr "$n")"
    head="$(jq -r --argjson n "$n" '.[] | select(.number == $n) | .head.sha' "$work/pulls.json")"
    issue="$(jq -r --argjson n "$n" '.[] | select(.number == $n) | .head.ref' "$work/pulls.json")"; issue="${issue#agent/}"; issue="${issue%%-*}"
    case "$verdict" in
      ready\ *) echo "$(grep -qxF "$issue" "$work/urgent.txt" && echo 0 || echo 1) ${verdict#ready } $n" >> "$work/ready.txt" ;;
      hold\ *) hold "$issue" "PR $n: ${verdict#hold }" ;;
      not\ *)
        say "PR $n: not ready: ${verdict#not }"
        # The autopilot starts the gate for a paid review of the head; a marker for this head stops it
        # starting a gate run that would refuse again. A new one is written only when there is none for
        # this head or the latest has gone stale (gate_marker_state, the autopilot's own rule).
        if [ -f "$work/p-$n.paidhead" ] && marker_needed "$n" "$issue" "$head"; then
          printf 'The merge gate does not take this head: %s.\n\nThe autopilot does not start the gate for this head again. A new head does, and so does a hand run of the gate once the owner has fixed it.\n' "${verdict#not }" > "$work/nr.md"
          gate_comment "$n" "$head" "not ready" "$work/nr.md"
        fi ;;
      *) say "PR $n: not now: ${verdict#wait }" ;;
    esac
  done < "$work/cands.txt"
  # ready.txt: <0 urgent, 1 other> <tries> <PR>. A PR tried once at this head goes alone, first (the
  # urgent ones before the rest, and only when no urgent PR waits untried); otherwise up to MAX_BATCH,
  # the urgent PRs first, then oldest first. A PR tried once never rides in a batch.
  sort -k1,1n -k3,3n "$work/ready.txt" > "$work/ready.sorted"
  top="$(head -n 1 "$work/ready.sorted" | cut -d' ' -f1)"
  if awk -v t="$top" '$1 == t && $2 == 1 { f = 1 } END { exit !f }' "$work/ready.sorted"; then
    awk -v t="$top" '$1 == t && $2 == 1 { print $3; exit }' "$work/ready.sorted" > "$work/pick.txt"
  else
    awk '$2 != 1 { print $3 }' "$work/ready.sorted" > "$work/pick.txt"
  fi
  while read -r n; do
    [ -n "$n" ] || continue
    [ "$picked" -lt "$MAX_BATCH" ] || break
    ref="$(jq -r --argjson n "$n" '.[] | select(.number == $n) | .head.ref' "$work/pulls.json")"
    head="$(jq -r --argjson n "$n" '.[] | select(.number == $n) | .head.sha' "$work/pulls.json")"
    issue="${ref#agent/}"; issue="${issue%%-*}"
    if ! fetch_ref "$ref" || [ "$(git rev-parse "refs/remotes/origin/$ref" 2> /dev/null)" != "$head" ]; then
      say "PR $n: its branch could not be fetched at ${head:0:9} (moved?); next run"
      skip_mark "$n" "$issue" "$head" "its branch could not be fetched at this head (it moved, or the fetch failed)"
      continue
    fi
    if ! git merge --squash --no-commit "$head" > "$work/merge.out" 2>&1; then
      git reset -q --hard HEAD > /dev/null 2>&1
      # merge-tree: 0 merges cleanly on the bare tip, 1 conflicts there, anything else is an error.
      git merge-tree --write-tree "$tip" "$head" > /dev/null 2>&1
      case $? in
        0)
          if [ -n "$batch" ]; then say "PR $n: conflicts with an earlier PR of this batch only; it waits for the next batch"
          else say "PR $n: the squash failed although it merges on the bare tip; skipped"
            skip_mark "$n" "$issue" "$head" "the squash failed although it merges on the bare tip"; fi
          continue ;;
        1) ;;
        *) say "PR $n: could not test whether it merges onto $FEAT; skipped"
          skip_mark "$n" "$issue" "$head" "whether it merges onto $FEAT could not be tested"; continue ;;
      esac
      say "PR $n: does not apply on $FEAT at ${tip:0:9}"
      printf 'PR %s does not merge cleanly onto `%s` at `%s`. The gate never resolves a conflict: its `agent-precheck` status is set to failure, so the autopilot runs the precheck again (check 7, merge-tree) and sends the PR back for a round.\n' "$n" "$FEAT" "$tip" > "$work/conf.md"
      gate_comment "$n" "$head" conflict "$work/conf.md"
      write_api "agent-precheck failure on PR $n (does not merge onto $FEAT)" -X POST "repos/$REPO/statuses/$head" \
        -f state=failure -f context=agent-precheck -f "description=Does not merge cleanly onto $FEAT at ${tip:0:9} (merge gate)"
      continue
    fi
    if git diff --cached --quiet; then
      git reset -q --hard HEAD > /dev/null 2>&1
      say "PR $n: nothing to land (its changes are already on $FEAT); left open for the owner"
      skip_mark "$n" "$issue" "$head" "nothing to land: its changes are already on $FEAT"
      continue
    fi
    # The squash message: the PR title and number, the source, and the trailers of its commits.
    title="$(jq -r --argjson n "$n" '.[] | select(.number == $n) | .title // ""' "$work/pulls.json" | tr -d '\000-\037' | cut -c1-200)"
    range="$(git merge-base "$tip" "$head")..$head"
    {
      echo "${title:-Agent PR $n} (PR $n)"
      echo
      echo "Squashed by the merge gate from $ref at $head."
      commits="$(git log --format='%(trailers:only,unfold)' "$range" | grep -v '^[[:space:]]*$' | awk '!seen[$0]++')"
      [ -z "$commits" ] || { echo; printf '%s\n' "$commits"; }
    } > "$work/msg-$n.txt"
    # The name check: every file name (old and new: renames are split into a delete and an add), every
    # added line and the whole message. Added lines are found by position, not by pattern: a file's
    # header runs from `diff --git` to its first `@@`, and after that a line that starts with `+` is
    # content, whatever follows the `+` (a line of the file that itself starts with `++ ` included).
    # Binary files are diffed as text. Exit 1 of grep is "no match"; anything else is a hit.
    {
      git diff --cached --no-renames --name-only -z | tr '\0' '\n'
      git diff --cached --no-renames --text -U0 | awk '/^diff --git / { h = 1; next } /^@@/ { h = 0; next } !h && /^\+/ { print substr($0, 2) }'
      cat "$work/msg-$n.txt"
    } > "$work/added-$n.txt"
    grep -i -E -- "$AUTOPILOT_LEAK_EXTRA" "$work/added-$n.txt" > /dev/null 2>&1
    if [ $? -ne 1 ]; then
      git reset -q --hard HEAD > /dev/null 2>&1
      say "PR $n: the name check found a name that must not appear in this repository; dropped and held"
      printf 'The name check found a name that must not appear in this public repository in the changes or the commit messages of PR %s. Nothing was pushed. The owner removes it and lifts the hold.\n' "$n" > "$work/leak.md"
      gate_comment "$n" "$head" held "$work/leak.md"
      hold "$issue" "the merge gate's name check matched PR $n"
      continue
    fi
    # Authored and committed by the Actions bot: no name the agent chose reaches the commit header.
    # The builder's credit is in the trailers above, which the name check read.
    if ! git -c user.name="$BOT" -c user.email="41898282+github-actions[bot]@users.noreply.github.com" \
      commit -q -F "$work/msg-$n.txt" > /dev/null 2>&1; then
      git reset -q --hard HEAD > /dev/null 2>&1
      say "PR $n: the squash commit failed; skipped"
      skip_mark "$n" "$issue" "$head" "the squash commit failed"
      continue
    fi
    printf '%s %s %s %s\n' "$n" "$head" "$(git rev-parse HEAD)" "$issue" >> "$work/batch.txt"
    batch="${batch:+$batch }$n"
    picked=$((picked + 1))
  done < "$work/pick.txt"
  gate_sha="$(git rev-parse HEAD)"
}

# --- the three checks at the gate sha: green, red or timeout; writes $work/checks.md ---
wait_checks() { # sha branch cap-seconds
  local sha="$1" br="$2" deadline=$(($(date +%s) + $3)) f st all red
  while :; do
    if api_runs "repos/$REPO/actions/runs?head_sha=$sha&per_page=100" "$work/runs.json"; then
      all=1; red=""; : > "$work/checks.md"
      for f in $CHECKS; do
        # The API filters by sha already; the sha and the branch are matched here again all the same.
        st="$(jq -r --arg f "$f" --arg br "$br" --arg sha "$sha" '[.[] | select((.path // "" | split("/") | last | split("@") | first) == $f
            and .head_branch == $br and .head_sha == $sha)]
          | sort_by(.created_at, .id) | last | if . == null then "missing" elif .status != "completed" then "running"
            else (.conclusion // "unknown") + " " + (.id | tostring) + " " + (.html_url // "") end' "$work/runs.json")"
        case "$st" in
          missing | running) all=0; echo "- $f: $st" >> "$work/checks.md" ;;
          success\ *)
            if [ "$f" = ci.yml ]; then
              # The full suite, never the light set: the light job must not have run green. Jobs that
              # cannot be read are asked for again on the next poll (never read as green).
              if ! api_get "repos/$REPO/actions/runs/$(echo "$st" | cut -d' ' -f2)/jobs?per_page=100" "$work/jobs.json" \
                || ! jq -e '(.jobs | type) == "array"' "$work/jobs.json" > /dev/null 2>&1; then
                all=0; echo "- $f: success, its jobs not readable yet" >> "$work/checks.md"; continue
              fi
              if jq -e --arg j "$LIGHT_JOB" 'any(.jobs[]; .name == $j and .conclusion == "success")' "$work/jobs.json" > /dev/null; then
                red="$red $f"; echo "- $f: the light set, not the full suite $(echo "$st" | cut -d' ' -f3)" >> "$work/checks.md"; continue
              fi
            fi
            echo "- $f: success $(echo "$st" | cut -d' ' -f3)" >> "$work/checks.md" ;;
          *)
            red="$red $f"
            local jobs=""
            if api_get "repos/$REPO/actions/runs/$(echo "$st" | cut -d' ' -f2)/jobs?per_page=100" "$work/jobs.json"; then
              jobs="$(jq -r '[.jobs[] | select(.conclusion == "failure" or .conclusion == "timed_out") | .name] | join(", ")' "$work/jobs.json")"
            fi
            echo "- $f: $(echo "$st" | cut -d' ' -f1) $(echo "$st" | cut -d' ' -f3)${jobs:+ (failing jobs: $jobs)}" >> "$work/checks.md" ;;
        esac
      done
      [ -z "$red" ] || { echo red; return; }
      [ "$all" = 0 ] || { echo green; return; }
    fi
    if [ "$(date +%s)" -ge "$deadline" ]; then echo timeout; return; fi
    sleep "$POLL"
  done
}

# ================= main =================
attempt=0
while :; do
  api_list "repos/$REPO/pulls?state=open&per_page=100" "$work/pulls.json" || { say "the open pull requests could not be read; nothing done"; finish 1; }
  build_batch || finish 1
  if [ -z "$batch" ]; then say "no PR ready to land"; finish 0; fi
  gate_branch="feat/gate-${gate_sha:0:12}"
  say "batch on $FEAT at ${tip:0:9}: PR ${batch// /, PR } as $gate_sha"
  if [ "$dry" = 1 ]; then
    say "DRY would push $gate_branch, dispatch $CHECKS on it, wait up to $WAIT_MINUTES minutes and fast-forward $FEAT to $gate_sha"
    finish 0
  fi
  left=$((BUDGET_MINUTES * 60 - ($(date +%s) - started) - 300))
  if [ "$left" -lt 600 ]; then say "too little time left in this run for the checks; the next run lands it"; finish 1; fi
  cap=$((WAIT_MINUTES * 60)); [ "$cap" -le "$left" ] || cap="$left"
  still_on || { say "the workflow is disabled (or its state unreadable): stopped before the gate push"; finish 1; }
  [ -z "$BRANCHES_FILE" ] || echo "$gate_branch $gate_sha" >> "$BRANCHES_FILE"
  git_push "$gate_sha:refs/heads/$gate_branch" || { say "the push of $gate_branch was refused ($(head -c 200 "$work/push.err" | tr '\n' ' '))"; finish 1; }
  say "pushed $gate_branch"
  for f in $CHECKS; do
    if ! gh api -X POST "repos/$REPO/actions/workflows/$f/dispatches" -f "ref=$gate_branch" > /dev/null 2> "$work/err"; then
      say "the dispatch of $f on $gate_branch failed ($(head -c 200 "$work/err" | tr '\n' ' ')); nothing landed"
      drop_branch "$gate_branch" "$gate_sha"
      finish 1
    fi
  done
  say "dispatched $CHECKS on $gate_branch; waiting up to $((cap / 60)) minutes"
  result="$(wait_checks "$gate_sha" "$gate_branch" "$cap")"
  say "checks at $gate_sha: $result"
  if [ "$result" = green ]; then
    # Every PR of the batch is read again, whole: the same head and still ready by every rule above (a
    # hold label, a later paid CHANGES or a moved head in the hours of the wait stops it landing).
    moved=""
    # A read that fails (a `wait` answer: unreadable comments, issue or statuses) is tried once more
    # after a short pause before it costs a whole restart; a second failure still counts as moved.
    while read -r n head commit issue; do
      for try in 1 2; do
        if ! api_get "repos/$REPO/pulls/$n" "$work/now-$n.json"; then verdict="wait the PR is unreadable"
        elif [ "$(jq -r '.head.sha // ""' "$work/now-$n.json")" != "$head" ]; then verdict="not its head moved"
        else verdict="$(ready_pr "$n" "$work/now-$n.json")"; fi
        case "$verdict" in wait\ *) [ "$try" = 2 ] || { say "PR $n: ${verdict#wait }; reading it again"; sleep "$RETRY_PAUSE"; } ;; *) break ;; esac
      done
      case "$verdict" in ready\ *) ;; *) moved="$moved $n"; say "PR $n is no longer ready: $verdict" ;; esac
    done < "$work/batch.txt"
    if [ -n "$moved" ]; then
      say "PR$moved moved, closed or no longer ready while the checks ran"
    elif ! still_on; then
      say "the workflow is disabled (or its state unreadable): stopped before the fast-forward; nothing landed"
      drop_branch "$gate_branch" "$gate_sha"
      finish 1
    elif git_push "$gate_sha:refs/heads/$FEAT"; then
      say "fast-forwarded $FEAT to $gate_sha"
      while read -r n head commit issue; do
        printf 'Landed on `%s` as %s (squashed from head `%s`). CI (full suite), UI checks and Script tests were green at `%s` on `%s`:\n\n' \
          "$FEAT" "$commit" "$head" "$gate_sha" "$gate_branch" > "$work/ok.md"
        cat "$work/checks.md" >> "$work/ok.md"
        gate_comment "$n" "$head" landed "$work/ok.md"
        write_api "close PR $n" -X PATCH "repos/$REPO/pulls/$n" -f state=closed
        # Older open rounds of the same story are superseded: the same issue number exactly.
        jq -r --arg repo "$REPO" --arg bot "$BOT" --arg i "$issue" --argjson n "$n" '.[] | select(.number < $n
          and .head.repo.full_name == $repo and .user.login == $bot
          and ((.head.ref | capture("^agent/(?<i>[0-9]+)-[A-Za-z0-9._-]+$").i) // "") == $i) | .number' "$work/pulls.json" > "$work/older.txt"
        while read -r old; do
          [ -n "$old" ] || continue
          printf 'Superseded: the story landed on `%s` as %s through PR %s.\n\n%s\n' "$FEAT" "$commit" "$n" "$footer" > "$work/sup-$old.md"
          comment "$old" "$work/sup-$old.md" "comment on PR $old (superseded by PR $n)"
          write_api "close PR $old (superseded)" -X PATCH "repos/$REPO/pulls/$old" -f state=closed
        done < "$work/older.txt"
      done < "$work/batch.txt"
      drop_branch "$gate_branch" "$gate_sha"
      finish 0
    else
      # Refused: start over only when the integration branch really moved; any other refusal (a
      # protection, a permission) ends the run, since a new attempt would be refused the same way.
      refusal="$(head -c 200 "$work/push.err" | tr '\n' ' ')"
      if fetch_ref "$FEAT" && [ "$(git rev-parse "refs/remotes/origin/$FEAT")" != "$tip" ]; then
        say "$FEAT moved while the checks ran ($refusal)"
      else
        say "the push to $FEAT was refused and $FEAT did not move ($refusal); nothing landed"
        drop_branch "$gate_branch" "$gate_sha"
        finish 1
      fi
    fi
    drop_branch "$gate_branch" "$gate_sha"
    attempt=$((attempt + 1))
    if [ "$attempt" -gt "$MAX_RESTARTS" ]; then say "started over $MAX_RESTARTS times; nothing landed"; finish 1; fi
    say "starting over on the new tip (restart $attempt of $MAX_RESTARTS)"
    continue
  fi
  drop_branch "$gate_branch" "$gate_sha"
  if [ "$result" = timeout ]; then
    # Not the PRs' fault, so not a red try: a marker per head (the autopilot waits an hour before it
    # starts the gate again for that head) and GATE_MAX_TIMEOUTS of them hold the story.
    say "the checks at $gate_sha did not finish in $((cap / 60)) minutes; nothing landed"
    while read -r n head commit issue; do
      printf 'The checks at `%s` (`%s`) did not finish in %s minutes, most likely the runner queue; nothing landed. The autopilot starts the gate for this head again after an hour; %s timeouts at one head hold the story.\n\n' \
        "$gate_sha" "$gate_branch" "$((cap / 60))" "$MAX_TIMEOUTS" > "$work/bad.md"
      sed "s/@/@${zwsp}/g" "$work/checks.md" >> "$work/bad.md"
      gate_comment "$n" "$head" timeout "$work/bad.md"
      if [ "$(( $(cat "$work/p-$n.timeouts" 2> /dev/null || echo 0) + 1 ))" -ge "$MAX_TIMEOUTS" ]; then
        hold "$issue" "the merge gate's checks timed out $MAX_TIMEOUTS times at the head ${head:0:9} of PR $n"
      fi
    done < "$work/batch.txt"
    finish 1
  fi
  # Red: nothing lands. Alone and red holds the story; in a batch, each PR goes alone next.
  count="$(grep -c . "$work/batch.txt")"
  while read -r n head commit issue; do
    if [ "$count" -gt 1 ]; then
      kind=red-batch
      printf 'The checks were red at `%s` (`%s`, a batch of %s PRs); nothing landed. The next gate run tries this PR alone.\n\n' "$gate_sha" "$gate_branch" "$count" > "$work/bad.md"
    else
      kind=red-alone
      printf 'The checks were red at `%s` (`%s`) with only this PR on `%s` at `%s`; nothing landed and the story is held (`%s`) for the owner.\n\n' "$gate_sha" "$gate_branch" "$FEAT" "$tip" "$HOLD" > "$work/bad.md"
    fi
    sed "s/@/@${zwsp}/g" "$work/checks.md" >> "$work/bad.md"
    gate_comment "$n" "$head" "$kind" "$work/bad.md"
    [ "$kind" != red-alone ] || hold "$issue" "PR $n is red alone at the merge gate ($gate_branch)"
  done < "$work/batch.txt"
  finish 1
done
