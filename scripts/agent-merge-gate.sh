#!/usr/bin/env bash
# The merge gate (.github/workflows/agent-merge-gate.yml): lands approved agent PRs on the
# integration branch with no Mac step (docs/AGENT_BUILDS.md, "Merge gate (GitHub)").
#
# Two phases, so that no job waits for the checks (#1525). Every run first FINISHES: it reads each
# `feat/gate-*` branch on origin and, for a batch this gate started, does steps 6 and 7 or waits. A
# dispatched run that found no batch of this gate then STARTS one (steps 1 to 5) and exits. Runs are
# started by a dispatch (the autopilot, or the owner from the Actions tab), by the completion of any of
# the three checks on a gate branch (workflow_run) and by a schedule (the backstop); only a dispatch may
# start a new batch, and only the owner may dispatch.
#
# The start:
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
#   5. Records the batch on the gate head itself (record_state: the integration branch sha, each PR and
#      its head, the restart count), reads the workflow's own state (the in-flight stop, below), records
#      the branch for the cleanup step, pushes the batch tip to a NEW branch `feat/gate-<sha12>` (never
#      forced, never reused), dispatches the full CI, UI checks and Script tests on it and exits.
#
# The finish, for each gate branch (read_state: a branch that does not hold a batch this gate started is
# left alone):
#   6. Reads the three checks at the gate head once. One still running (or not yet listed) before the
#      deadline (GATE_WAIT_MINUTES, 240, from the gate head's commit time): nothing is written, the
#      next finish run looks again. A green CI run must be the full suite, never the light set.
#   7. Green: runs every readiness rule of step 1 again on a fresh read of each PR (its labels, its
#      issue, its comments, its head: a hold label or a later paid CHANGES while the checks ran stops it;
#      an unreadable answer is read once more after GATE_RETRY_SECONDS before it counts as moved), reads
#      the workflow's state again, checks that each squash commit is exactly the squash of its PR's head
#      and passes the name check now (check_content) and fast-forwards the integration branch to that
#      exact sha with a plain push. If the branch or a head moved or a PR is no longer ready, it starts
#      over on the new tip, at most twice per batch (the count is carried on the new gate head). A push
#      refused while the branch did not move stops the run. Each PR is then closed with a comment naming
#      its commit, and older open rounds of the same story (the same issue number exactly) are closed as
#      superseded. A gate head already on the integration branch was landed: only the PRs still open are
#      closed, so a second finish run for one head writes nothing. Red: a comment on each PR (with the
#      failing jobs). Red or past the deadline: the gate branch's runs still going are cancelled, the run
#      is red, nothing reaches the integration branch. A timeout leaves a `Merge gate: timeout` comment
#      per PR; the autopilot waits an hour before it starts the gate for that head again, and the gate
#      holds a head after GATE_MAX_TIMEOUTS (2) timeouts.
#   8. The gate branch is deleted on every end of a batch (landed, red, timeout, a restart, a refused
#      dispatch or push); the workflow's last step deletes one whose checks were never dispatched (a
#      cancel or a timeout of the start). A branch whose checks were dispatched is left to the finish.
#
# In-flight stop: GATE is read when a run starts and the job token cannot read repository variables,
# so a run in flight is stopped by disabling the workflow (gh workflow disable agent-merge-gate.yml);
# an unreadable state stops it too. GATE_CLEANUP=true runs only the cleanup of the branches recorded in
# GATE_BRANCHES_FILE.
#
# Never pushes a sha whose three checks it did not see green, never forces, never comments the
# matched name. Any GitHub answer that fails or does not parse refuses that PR (or, for the PR list,
# the whole run). DRY=true squashes locally, prints the plan and says what it would do with a batch
# in flight; it pushes, dispatches and writes nothing.
#
# Environment: GATE (must be `on`, unless DRY), GATE_EVENT (workflow_dispatch, the default;
# workflow_run; schedule), GH_TOKEN (the job's token: contents, actions, pull-requests, issues and
# statuses write), REPO, ACTOR and TRIGGERING_ACTOR (both must be OWNER for a dispatch),
# AUTOPILOT_LEAK_EXTRA, GATE_MAX_BATCH (4), GATE_WAIT_MINUTES (240), GATE_MAX_TIMEOUTS (2),
# GATE_RETRY_SECONDS (20), GATE_MARKER_HOURS (24), GATE_BRANCHES_FILE, GATE_CLEANUP, RUN_URL, DRY, OWNER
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
# The event that started the run. A dispatch (the owner's, or the autopilot's with the owner's token)
# may start a new batch; a check finishing (workflow_run) or the schedule only finishes the batches a
# dispatched run started, so it needs no owner: what it can land, an owner's run built and the checks
# passed, and it reads that from git and GitHub, never from the event.
start_new=0
case "${GATE_EVENT:-workflow_dispatch}" in
  workflow_dispatch) start_new=1 ;;
  workflow_run | schedule) ;;
  *) [ "$cleanup_mode" = 1 ] || die "GATE_EVENT must be workflow_dispatch, workflow_run or schedule" ;;
esac
if [ "$cleanup_mode" = 0 ] && [ "$start_new" = 1 ]; then
  [ "${ACTOR:-}" = "$OWNER" ] && [ "${TRIGGERING_ACTOR:-}" = "$OWNER" ] \
    || die "only $OWNER may run the gate (actor '${ACTOR:-}', triggering actor '${TRIGGERING_ACTOR:-}')"
fi
[[ "$MAX_BATCH" =~ ^[1-8]$ ]] || die "GATE_MAX_BATCH must be 1 to 8"
[[ "$WAIT_MINUTES" =~ ^[0-9]{1,3}$ ]] || die "GATE_WAIT_MINUTES must be a whole number"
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

# --- the name check: what would land, matched against AUTOPILOT_LEAK_EXTRA ---
# The text it reads from a diff (git diff arguments: --cached for a squash in progress, or two commits):
# every file name (old and new: renames are split into a delete and an add) and every added line. Added
# lines are found by position, not by pattern: a file's header runs from `diff --git` to its first `@@`,
# and after that a line that starts with `+` is content, whatever follows the `+` (a line of the file
# that itself starts with `++ ` included). Binary files are diffed as text.
name_text() { # git diff arguments
  git diff --no-renames --name-only -z "$@" | tr '\0' '\n'
  git diff --no-renames --text -U0 "$@" | awk '/^diff --git / { h = 1; next } /^@@/ { h = 0; next } !h && /^\+/ { print substr($0, 2) }'
}
# Exit 0 when the pattern matches the file. Exit 1 of grep is "no match"; anything else is a hit too.
name_hit() { # file
  grep -i -E -- "$AUTOPILOT_LEAK_EXTRA" "$1" > /dev/null 2>&1
  [ $? -ne 1 ]
}

# --- the recorded batch: what a start pushed, on the gate head itself ---
# The last squash commit (the gate head) ends with these lines, written only here (the same lines copied
# from an agent's commits are dropped when its squash message is made):
#   Merge-Gate-Base: <the integration branch sha the batch was built on>
#   Merge-Gate-PR: <number> <head sha>       one per PR, in the order of the squash commits
#   Merge-Gate-Restart: <how many times this gate started over to get here>
# They are part of the commit, so of the sha the checks ran on: nothing can change them without changing
# the head. A finish run reads them with git alone (read_state), never from a PR comment.
record_state() {
  local n head commit issue last
  cp "$work/msg-$(tail -n 1 "$work/batch.txt" | cut -d' ' -f1).txt" "$work/tip-msg.txt" || return 1
  # Joined to a trailer block when the message ends with one, so that block stays the last paragraph.
  last="$(tail -n 1 "$work/tip-msg.txt")"
  [[ "$last" =~ ^[A-Za-z0-9-]+:\  ]] || echo >> "$work/tip-msg.txt"
  echo "Merge-Gate-Base: $tip" >> "$work/tip-msg.txt"
  while read -r n head commit issue; do echo "Merge-Gate-PR: $n $head" >> "$work/tip-msg.txt"; done < "$work/batch.txt"
  echo "Merge-Gate-Restart: $restart" >> "$work/tip-msg.txt"
  git commit -q --amend -F "$work/tip-msg.txt" > /dev/null 2>&1 || { say "the gate head could not record its batch"; return 1; }
}

if [ "$cleanup_mode" = 1 ]; then
  # The workflow's last step: drop every gate branch this run recorded (it may be gone already), but
  # not one whose checks it dispatched: that one is handed to the finish runs.
  [ -n "$BRANCHES_FILE" ] && [ -s "$BRANCHES_FILE" ] || { echo "agent-merge-gate: no gate branch to clean up"; exit 0; }
  cp "$BRANCHES_FILE" "$work/branches.txt" || exit 1
  while read -r br sha mark; do
    [ -n "${br:-}" ] && [ -z "${mark:-}" ] || continue
    if grep -qxF "$br ${sha:-} started" "$work/branches.txt"; then say "$br: its checks were dispatched; a finish run takes it"; continue; fi
    drop_branch "$br" "${sha:-}"
  done < "$work/branches.txt"
  finish 0
fi

# The `Head:` line a publisher wrote sits at a fixed place: line 3 of the comment (the first line, a
# blank line, then `Head: <sha>`). A `Head:` line anywhere else is the reviewer's own text and never
# counts. jq: the comment's third line, or "".
HEAD3='(.body // "" | split("\n") | map(sub("\r$"; "")) | .[2] // "")'

# Whether the approval of the reviewed head carries to the PR's head (approval_carry in
# agent-review-lib.sh): the head branch and the base branch are fetched first, and the head must be
# fetched at the sha the PR names. Prints approval_carry's line; non-zero unless it carries.
carry_to() { # reviewed-head head head-ref base-ref
  local no="approval of $1 does not carry to $2"
  if ! fetch_ref "$3" || [ "$(git rev-parse "refs/remotes/origin/$3" 2> /dev/null)" != "$2" ]; then
    echo "$no: check 1 failed: the head branch could not be fetched at the head (could not be computed)"; return 1
  fi
  fetch_ref "$4" || { echo "$no: check 1 failed: the base branch $4 could not be fetched (could not be computed)"; return 1; }
  approval_carry "$1" "$2" "$(git rev-parse "refs/remotes/origin/$4" 2> /dev/null)"
}

# --- readiness of one PR: prints `<word> <reason>`, the word one of
#   ready <tries>  ready; tries is 1 when it was in a red batch at this head (it goes alone)
#   hold           the gate already failed with this head too often: hold its issue
#   not            refused for a reason only a new head or the owner changes (a marker may be left)
#   wait           refused for now (an answer that could not be read, the precheck status)
# It writes $work/p-<n>.* for the caller: .bot (the bot's comments), .carry (the line saying that the
# approval of an earlier head carries to this one, approval_carry), .paidhead (exists when a paid
# review of this head exists, so the autopilot would start the gate for it), .timeouts.
ready_pr() { # pr-number [pr-json-file: a fresh copy of the PR; default: the open PR list]
  local n="$1" pj="$work/p-$1" ref head base issue labels first want precheck rf_sha rf tries timeouts reviewed carried
  rm -f "$pj.paidhead" "$pj.timeouts" "$pj.carry"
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
  # Its Head: line names the head it read. Another head's approval counts only when it carries to this
  # head: everything since is a clean merge of the base branch and the change is the same (carry_to).
  reviewed="$(jq -r "$HEAD3" "$pj.paid" | sed -n 's/^Head: \([0-9a-f]\{40\}\)$/\1/p')"
  [ -n "$reviewed" ] || { echo "not the latest paid review is not for the head ${head:0:9} (its line 3 is not Head: ${head:0:9}...)"; return; }
  jq -r '.body' "$pj.paid" | tr -d '\r' > "$pj.paid.md"
  ! grep -qxF "needs fable final" "$pj.paid.md" || { echo "not needs a Fable final review"; return; }
  [ "$(body_verdict < "$pj.paid.md")" = APPROVE ] || { echo "not the latest paid review is not one clean VERDICT: APPROVE"; return; }
  if [ "$reviewed" != "$head" ]; then
    # Only a clean approval is weighed. A head it is weighed for gets a not-ready marker like a head
    # with a paid review of its own, so the gate says which check failed.
    : > "$pj.paidhead"
    if ! carried="$(carry_to "$reviewed" "$head" "$ref" "$base")"; then echo "not the $carried"; return; fi
    echo "$carried" > "$pj.carry"
  fi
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
  local n verdict issue ref head picked=0 commits title range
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
  while read -r n; do
    [ -n "$n" ] || continue
    verdict="$(ready_pr "$n")"
    head="$(jq -r --argjson n "$n" '.[] | select(.number == $n) | .head.sha' "$work/pulls.json")"
    issue="$(jq -r --argjson n "$n" '.[] | select(.number == $n) | .head.ref' "$work/pulls.json")"; issue="${issue#agent/}"; issue="${issue%%-*}"
    case "$verdict" in
      ready\ *)
        echo "${verdict#ready } $n" >> "$work/ready.txt"
        [ ! -s "$work/p-$n.carry" ] || say "PR $n: $(cat "$work/p-$n.carry")" ;;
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
  # A PR tried once at this head goes alone, first; otherwise up to MAX_BATCH, oldest first.
  if grep -q '^1 ' "$work/ready.txt"; then
    grep '^1 ' "$work/ready.txt" | head -n 1 | cut -d' ' -f2 > "$work/pick.txt"
  else
    cut -d' ' -f2 "$work/ready.txt" > "$work/pick.txt"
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
      # A copied line that looks like the gate's own state (Merge-Gate-...) is dropped: only the gate
      # writes those, on the gate head (record_state).
      commits="$(git log --format='%(trailers:only,unfold)' "$range" | grep -v '^[[:space:]]*$' | grep -v -i '^merge-gate-' | awk '!seen[$0]++')"
      [ -z "$commits" ] || { echo; printf '%s\n' "$commits"; }
    } > "$work/msg-$n.txt"
    # The name check (name_text, name_hit): the squash's file names and added lines, and its message.
    { name_text --cached; cat "$work/msg-$n.txt"; } > "$work/added-$n.txt"
    if name_hit "$work/added-$n.txt"; then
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
  # The batch is recorded on its own head, where a later run reads it (record_state).
  if [ -n "$batch" ]; then record_state || return 1; fi
  gate_sha="$(git rev-parse HEAD)"
}

# --- the three checks at the gate sha, read once: green, red or pending; writes $work/checks.md ---
read_checks() { # sha branch
  local sha="$1" br="$2" f st all=1 red=""
  : > "$work/checks.md"
  if ! api_runs "repos/$REPO/actions/runs?head_sha=$sha&per_page=100" "$work/runs.json"; then
    echo "- the runs at this sha could not be read" >> "$work/checks.md"; echo pending; return
  fi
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
          # cannot be read are asked for again by the next finish run (never read as green).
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
  if [ -n "$red" ]; then echo red; elif [ "$all" = 0 ]; then echo pending; else echo green; fi
}

# --- the start: build a batch, push its gate branch, dispatch the checks, exit ---
# Sets gate_branch and gate_sha. Non-zero when it failed; no batch is not a failure.
start_batch() { # restart-count
  restart="$1"
  api_list "repos/$REPO/pulls?state=open&per_page=100" "$work/pulls.json" || { say "the open pull requests could not be read; nothing started"; return 1; }
  build_batch || return 1
  if [ -z "$batch" ]; then say "no PR ready to land"; return 0; fi
  gate_branch="feat/gate-${gate_sha:0:12}"
  say "batch on $FEAT at ${tip:0:9}: PR ${batch// /, PR } as $gate_sha"
  if [ "$dry" = 1 ]; then
    say "DRY would push $gate_branch, dispatch $CHECKS on it and exit; a finish run would fast-forward $FEAT to $gate_sha once all three are green"
    return 0
  fi
  still_on || { say "the workflow is disabled (or its state unreadable): stopped before the gate push"; return 1; }
  [ -z "$BRANCHES_FILE" ] || echo "$gate_branch $gate_sha" >> "$BRANCHES_FILE"
  git_push "$gate_sha:refs/heads/$gate_branch" || { say "the push of $gate_branch was refused ($(head -c 200 "$work/push.err" | tr '\n' ' '))"; return 1; }
  say "pushed $gate_branch"
  for f in $CHECKS; do
    if ! gh api -X POST "repos/$REPO/actions/workflows/$f/dispatches" -f "ref=$gate_branch" > /dev/null 2> "$work/err"; then
      say "the dispatch of $f on $gate_branch failed ($(head -c 200 "$work/err" | tr '\n' ' ')); nothing landed"
      drop_branch "$gate_branch" "$gate_sha"
      return 1
    fi
  done
  # Handed to the finish runs: the cleanup step leaves a started branch on origin.
  [ -z "$BRANCHES_FILE" ] || echo "$gate_branch $gate_sha started" >> "$BRANCHES_FILE"
  in_flight="$gate_branch"
  say "started $gate_branch: dispatched $CHECKS; a finish run lands it once all three are green (deadline $WAIT_MINUTES minutes)"
}

# --- the finish: read a gate branch's recorded batch with git alone ---
# A batch is this gate's only when every part of it agrees: the branch is named after its head, the head
# records one base and one to eight PRs, the base is exactly that many first parents back and each of
# those commits is a squash by the Actions bot whose subject and source line name its PR and head, in
# order. Anything else is not a batch this gate started (a branch pushed by hand, one left by the
# one-run gate, a commit pushed on top after the start) and is left alone. Sets st_base, st_restart,
# batch (the PR numbers) and $work/batch.txt ("<pr> <head> <commit> <issue>" per squash); or returns 1
# with the reason in why.
read_state() { # branch sha
  local br="$1" sha="$2" n head commit i=0 count ref issue line
  why=""; batch=""; : > "$work/batch.txt"
  [[ "$br" =~ ^feat/gate-[0-9a-f]{12}$ ]] && [ "${sha:0:12}" = "${br#feat/gate-}" ] || { why="its name is not its head"; return 1; }
  git log -1 --format=%B "$sha" > "$work/state-msg.txt" 2> /dev/null || { why="its head cannot be read"; return 1; }
  [ "$(grep -c '^Merge-Gate-Base: ' "$work/state-msg.txt")" = 1 ] && [ "$(grep -c '^Merge-Gate-Restart: ' "$work/state-msg.txt")" = 1 ] \
    || { why="no recorded batch"; return 1; }
  st_base="$(sed -n 's/^Merge-Gate-Base: \([0-9a-f]\{40\}\)$/\1/p' "$work/state-msg.txt")"
  st_restart="$(sed -n 's/^Merge-Gate-Restart: \([0-9]\)$/\1/p' "$work/state-msg.txt")"
  [ -n "$st_base" ] && [ -n "$st_restart" ] || { why="its recorded batch does not parse"; return 1; }
  grep '^Merge-Gate-PR: ' "$work/state-msg.txt" > "$work/state-prs.txt"
  count="$(grep -c . "$work/state-prs.txt")"
  [ "$count" -ge 1 ] && [ "$count" -le 8 ] || { why="it records $count PRs"; return 1; }
  ! grep -vqE '^Merge-Gate-PR: [0-9]{1,9} [0-9a-f]{40}$' "$work/state-prs.txt" || { why="its recorded batch does not parse"; return 1; }
  [ "$(cut -d' ' -f2 "$work/state-prs.txt" | sort -u | grep -c .)" = "$count" ] || { why="it records a PR twice"; return 1; }
  [ "$(git rev-parse -q --verify "$sha~$count" 2> /dev/null)" = "$st_base" ] && [ "$(git rev-list --count "$st_base..$sha" 2> /dev/null)" = "$count" ] \
    && [ -z "$(git rev-list --min-parents=2 "$st_base..$sha" 2> /dev/null)" ] || { why="its commits do not start at its recorded base"; return 1; }
  git rev-list --reverse "$st_base..$sha" > "$work/state-commits.txt"
  while read -r commit; do
    i=$((i + 1))
    line="$(sed -n "${i}p" "$work/state-prs.txt")"; n="$(echo "$line" | cut -d' ' -f2)"; head="$(echo "$line" | cut -d' ' -f3)"
    [ "$(git log -1 --format='%an <%ae>|%cn <%ce>' "$commit")" = "$BOT <$GIT_AUTHOR_EMAIL>|$BOT <$GIT_AUTHOR_EMAIL>" ] \
      || { why="commit ${commit:0:9} is not the Actions bot's"; return 1; }
    case "$(git log -1 --format=%s "$commit")" in *" (PR $n)") ;; *) why="commit ${commit:0:9} is not the squash of PR $n"; return 1 ;; esac
    ref="$(git log -1 --format=%B "$commit" | sed -n "s/^Squashed by the merge gate from \(agent\/[0-9]\{1,9\}-[A-Za-z0-9._-]*\) at $head\.\$/\1/p" | head -n 1)"
    [ -n "$ref" ] || { why="commit ${commit:0:9} is not the squash of PR $n at ${head:0:9}"; return 1; }
    issue="${ref#agent/}"; issue="${issue%%-*}"
    echo "$n $head $commit $issue" >> "$work/batch.txt"
    batch="${batch:+$batch }$n"
  done < "$work/state-commits.txt"
}

# Before a landing, what would land is checked against the PRs themselves: each squash commit's tree
# must be exactly the squash of its PR's head (fetched again at that sha) onto the commit before it, and
# its file names, added lines and message pass the name check now (a name may have been added to the
# pattern since the start). Prints `ok`, `held <pr> <issue>` or `mismatch <reason>`.
check_content() {
  local n head commit issue ref
  if [ ! -d "$wt" ]; then git worktree add -q --detach "$wt" "$st_base" > /dev/null 2>&1 || { echo "mismatch no worktree"; return; }; fi
  while read -r n head commit issue; do
    ref="$(jq -r '.head.ref // ""' "$work/now-$n.json")"
    if ! fetch_ref "$ref" || [ "$(git rev-parse "refs/remotes/origin/$ref" 2> /dev/null)" != "$head" ]; then
      echo "mismatch PR $n could not be fetched at ${head:0:9}"; return
    fi
    git -C "$wt" checkout -q --detach "$commit^" > /dev/null 2>&1 || { echo "mismatch the parent of ${commit:0:9} cannot be checked out"; return; }
    if ! git -C "$wt" merge --squash --no-commit "$head" > /dev/null 2>&1 \
      || [ "$(git -C "$wt" write-tree 2> /dev/null)" != "$(git rev-parse "$commit^{tree}")" ]; then
      git -C "$wt" reset -q --hard > /dev/null 2>&1
      echo "mismatch commit ${commit:0:9} is not the squash of PR $n at ${head:0:9}"; return
    fi
    git -C "$wt" reset -q --hard > /dev/null 2>&1
    { name_text "$commit^" "$commit"; git log -1 --format=%B "$commit"; } > "$work/landing-$n.txt"
    if name_hit "$work/landing-$n.txt"; then echo "held $n $issue"; return; fi
  done < "$work/batch.txt"
  echo ok
}

# The landing comments: each PR still open at its recorded head gets `Merge gate: landed` and is closed,
# and older open rounds of the same story (the same issue number exactly) are closed as superseded. A PR
# already closed is skipped, so a finish run after a landing that stopped short writes only what is left.
close_landed() {
  local n head commit issue old ok=0
  while read -r n head commit issue; do
    if ! api_get "repos/$REPO/pulls/$n" "$work/now-$n.json"; then say "PR $n could not be read; the next finish run closes it"; ok=1; continue; fi
    if [ "$(jq -r '.state // ""' "$work/now-$n.json")" != open ] || [ "$(jq -r '.head.sha // ""' "$work/now-$n.json")" != "$head" ]; then
      say "PR $n: closed already, or at another head; nothing to write"; continue
    fi
    printf 'Landed on `%s` as %s (squashed from head `%s`). CI (full suite), UI checks and Script tests were green at `%s` on `%s`:\n\n' \
      "$FEAT" "$commit" "$head" "$gate_sha" "$gate_branch" > "$work/ok.md"
    cat "$work/checks.md" >> "$work/ok.md"
    # The review was of an earlier head: say why it counted (written by the re-check before the landing).
    [ ! -s "$work/p-$n.carry" ] || { echo; echo "The $(cat "$work/p-$n.carry")."; } >> "$work/ok.md"
    gate_comment "$n" "$head" landed "$work/ok.md"
    write_api "close PR $n" -X PATCH "repos/$REPO/pulls/$n" -f state=closed || ok=1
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
  return "$ok"
}

# Start over on the integration branch's tip, as the one-run gate did, at most MAX_RESTARTS times per
# batch: the count is carried on the new gate head (Merge-Gate-Restart).
start_over() {
  drop_branch "$gate_branch" "$gate_sha"
  local next=$((st_restart + 1))
  if [ "$next" -gt "$MAX_RESTARTS" ]; then say "started over $MAX_RESTARTS times; nothing landed"; return 1; fi
  say "starting over on the new tip (restart $next of $MAX_RESTARTS)"
  start_batch "$next"
}

# One gate branch: waits, lands, reports red or a timeout or starts over. Returns non-zero for a red run.
finish_branch() { # branch sha
  local result moved n head commit issue try verdict refusal count kind content
  gate_branch="$1"; gate_sha="$2"
  if ! read_state "$gate_branch" "$gate_sha"; then say "$gate_branch: not a batch this gate started ($why); left alone"; return 0; fi
  ours="$gate_branch"; tip="$st_base"
  fetch_ref "$FEAT" || { say "could not fetch $FEAT; $gate_branch waits for the next finish run"; in_flight="$gate_branch"; return 1; }
  # Idempotent: a head already on the integration branch was landed; only what is left is written.
  if git merge-base --is-ancestor "$gate_sha" "refs/remotes/origin/$FEAT" 2> /dev/null; then
    say "$gate_branch: landed on $FEAT already"
    if [ "$dry" = 1 ]; then say "DRY would close what is left of $gate_branch and delete it"; return 0; fi
    read_checks "$gate_sha" "$gate_branch" > /dev/null
    if close_landed; then drop_branch "$gate_branch" "$gate_sha"; return 0; fi
    in_flight="$gate_branch"; return 1
  fi
  result="$(read_checks "$gate_sha" "$gate_branch")"
  if [ "$result" = pending ]; then
    # The deadline counts from the start: the gate head's commit time (set when the start made it).
    if [ "$(date +%s)" -lt "$(( $(git log -1 --format=%ct "$gate_sha") + WAIT_MINUTES * 60 ))" ]; then
      say "$gate_branch (PR ${batch// /, PR }): waiting for its checks"
      while read -r line; do say "  $line"; done < "$work/checks.md"
      in_flight="$gate_branch"; return 0
    fi
    result="timeout"
  fi
  say "checks at $gate_sha: $result"
  if [ "$dry" = 1 ]; then
    case "$result" in green) say "DRY would land $gate_branch on $FEAT" ;; *) say "DRY would report $gate_branch $result" ;; esac
    in_flight="$gate_branch"; return 0
  fi
  if [ "$result" = green ]; then
    # Every PR of the batch is read again, whole: the same head and still ready by every rule above (a
    # hold label, a later paid CHANGES or a moved head while the checks ran stops it landing).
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
      case "$verdict" in
        ready\ *) [ ! -s "$work/p-$n.carry" ] || say "PR $n: $(cat "$work/p-$n.carry")" ;;
        *) moved="$moved $n"; say "PR $n is no longer ready: $verdict" ;;
      esac
    done < "$work/batch.txt"
    if [ -n "$moved" ]; then
      say "PR$moved moved, closed or no longer ready while the checks ran"
      start_over; return
    fi
    if ! still_on; then
      say "the workflow is disabled (or its state unreadable): stopped before the fast-forward; nothing landed"
      drop_branch "$gate_branch" "$gate_sha"
      return 1
    fi
    if [ "$(git rev-parse "refs/remotes/origin/$FEAT")" != "$st_base" ]; then
      say "$FEAT moved while the checks ran"
      start_over; return
    fi
    content="$(check_content)"
    case "$content" in
      ok) ;;
      held\ *)
        n="$(echo "$content" | cut -d' ' -f2)"; issue="$(echo "$content" | cut -d' ' -f3)"
        head="$(grep "^$n " "$work/batch.txt" | cut -d' ' -f2)"
        say "PR $n: the name check found a name that must not appear in this repository; dropped and held"
        printf 'The name check found a name that must not appear in this public repository in the changes or the commit messages of PR %s. Nothing was pushed. The owner removes it and lifts the hold.\n' "$n" > "$work/leak.md"
        gate_comment "$n" "$head" held "$work/leak.md"
        hold "$issue" "the merge gate's name check matched PR $n"
        start_over; return ;;
      *)
        # Not what the recorded PRs make: this gate did not build it. Never landed, left alone.
        say "$gate_branch: its content does not match its recorded batch (${content#mismatch }); left alone, nothing landed"
        ours=""; return 1 ;;
    esac
    if git_push "$gate_sha:refs/heads/$FEAT"; then
      say "fast-forwarded $FEAT to $gate_sha"
      if close_landed; then drop_branch "$gate_branch" "$gate_sha"; return 0; fi
      in_flight="$gate_branch"; return 1
    fi
    # Refused: start over only when the integration branch really moved; any other refusal (a
    # protection, a permission) ends the run, since a new attempt would be refused the same way.
    refusal="$(head -c 200 "$work/push.err" | tr '\n' ' ')"
    if fetch_ref "$FEAT" && [ "$(git rev-parse "refs/remotes/origin/$FEAT")" != "$st_base" ]; then
      say "$FEAT moved while the checks ran ($refusal)"
      start_over; return
    fi
    say "the push to $FEAT was refused and $FEAT did not move ($refusal); nothing landed"
    drop_branch "$gate_branch" "$gate_sha"
    return 1
  fi
  drop_branch "$gate_branch" "$gate_sha"
  if [ "$result" = timeout ]; then
    # Not the PRs' fault, so not a red try: a marker per head (the autopilot waits an hour before it
    # starts the gate again for that head) and GATE_MAX_TIMEOUTS of them hold the story.
    say "the checks at $gate_sha did not finish in $WAIT_MINUTES minutes; nothing landed"
    while read -r n head commit issue; do
      # The timeouts so far at this head, from the bot's comments on the PR (unreadable: none counted).
      echo 0 > "$work/p-$n.timeouts"
      if api_list "repos/$REPO/issues/$n/comments?per_page=100" "$work/to-$n.json"; then
        jq --arg bot "$BOT" --arg h "Head: $head" "[.[] | select(.user.login == \$bot and ((.body // \"\") | split(\"\\n\")[0] | sub(\"\\r\$\"; \"\")) == \"Merge gate: timeout\" and $HEAD3 == \$h)] | length" \
          "$work/to-$n.json" > "$work/p-$n.timeouts" 2> /dev/null || echo 0 > "$work/p-$n.timeouts"
      fi
      printf 'The checks at `%s` (`%s`) did not finish in %s minutes, most likely the runner queue; nothing landed. The autopilot starts the gate for this head again after an hour; %s timeouts at one head hold the story.\n\n' \
        "$gate_sha" "$gate_branch" "$WAIT_MINUTES" "$MAX_TIMEOUTS" > "$work/bad.md"
      sed "s/@/@${zwsp}/g" "$work/checks.md" >> "$work/bad.md"
      gate_comment "$n" "$head" timeout "$work/bad.md"
      if [ "$(( $(cat "$work/p-$n.timeouts" 2> /dev/null || echo 0) + 1 ))" -ge "$MAX_TIMEOUTS" ]; then
        hold "$issue" "the merge gate's checks timed out $MAX_TIMEOUTS times at the head ${head:0:9} of PR $n"
      fi
    done < "$work/batch.txt"
    return 1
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
  return 1
}

# ================= main =================
# Every run finishes first: each gate branch on origin is read, and one this gate started is waited
# for, landed, reported or started over. A dispatched run (the owner's) then starts a new batch, but
# only when it found no batch of this gate at all; a workflow_run or scheduled run starts nothing new.
rc=0; ours=""; in_flight=""
api_list "repos/$REPO/pulls?state=open&per_page=100" "$work/pulls.json" || { say "the open pull requests could not be read; nothing done"; finish 1; }
git fetch --no-tags -q --prune origin '+refs/heads/feat/gate-*:refs/remotes/origin/feat/gate-*' > /dev/null 2>&1 \
  || { say "the gate branches could not be read; nothing done"; finish 1; }
git for-each-ref --format='%(refname:lstrip=3) %(objectname)' 'refs/remotes/origin/feat/gate-*' > "$work/gate-branches.txt"
while read -r br sha; do
  [ -n "${br:-}" ] || continue
  finish_branch "$br" "$sha" || rc=1
done < "$work/gate-branches.txt"
if [ "$start_new" = 1 ]; then
  # in_flight names a batch of this gate still on origin after the finish (waiting, or started over);
  # ours without it is one this run ended (landed, red, timed out). Either way no new batch here: one
  # batch per run, and the next dispatched run starts the next.
  if [ -n "$in_flight" ]; then
    say "a gate batch is in flight ($in_flight); this run starts no new batch"
  elif [ -n "$ours" ]; then
    say "this run ended the gate batch $ours; the next dispatched run starts a new batch"
  else
    start_batch 0 || rc=1
  fi
fi
finish "$rc"
