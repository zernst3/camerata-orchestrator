#!/usr/bin/env bash
# The merge gate (.github/workflows/agent-merge-gate.yml): lands approved agent PRs on the
# integration branch with no Mac step (docs/AGENT_BUILDS.md, "Merge gate (GitHub)").
#
# One run:
#   1. Reads the open PRs and keeps the ready ones: head `agent/<issue>-...` in this repository,
#      opened by the Actions bot, base the integration branch or an older round of the same story
#      (`agent/<issue>-...`), no hold label on the PR or its issue (the issue opened by the owner),
#      the latest paid review (`Automated review (`) by the bot has a `Head:` line equal to the
#      current head, no HEAD MOVED, no `needs fable final`, exactly one `VERDICT: APPROVE`, the PR
#      labeled review:approve, the agent-precheck status success at the head, and Red first success
#      when the issue is labeled check:script (the review gate's rule, scripts/agent-review-lib.sh).
#   2. Batches up to GATE_MAX_BATCH of them (oldest first, one PR per issue). A PR that was in a red
#      batch once at this head goes alone; twice, or red alone, holds its issue (autopilot-hold).
#   3. Squashes each onto the integration branch tip, one commit each. A PR that does not apply is
#      skipped: when it does not apply on the bare tip either, its agent-precheck status is set to
#      failure, so the autopilot reruns the precheck (check 7, merge-tree) and sends it back. The
#      gate never resolves a conflict.
#   4. The name check: the added lines and the commit message of each squash are matched against the
#      secret AUTOPILOT_LEAK_EXTRA (one extended regex, case-insensitive; empty fails closed). A hit
#      drops the PR and holds its issue; the matched text is never printed.
#   5. Pushes the batch tip to a NEW branch `feat/gate-<sha12>` (never forced, never reused) and
#      dispatches the full CI, UI checks and Script tests on it, then waits for all three (GATE_WAIT_MINUTES,
#      240: most of a gate's wall time is the runner queue). A green CI run must be the full suite,
#      never the light set.
#   6. Green: reads each PR again (open, same head) and fast-forwards the integration branch to that
#      exact sha with a plain push. If the branch or a head moved, it starts over on the new tip, at
#      most twice. Each PR is then closed with a comment naming its commit, and older open rounds of the
#      same story are closed as superseded. Red: a comment on each PR (with the failing jobs). Red or
#      timed out: the gate's runs still going are cancelled, the run is red, nothing reaches the
#      integration branch. A timeout is the queue, not the PR: it is not counted against the PR.
#
# Never pushes a sha whose three checks it did not see green, never forces, never comments the
# matched name. Any GitHub answer that fails or does not parse refuses that PR (or, for the PR list,
# the whole run). DRY=true squashes locally and prints the plan; it pushes, dispatches and writes
# nothing.
#
# Environment: GATE (must be `on`, unless DRY), GH_TOKEN (the job's token: contents, actions,
# pull-requests, issues and statuses write), REPO, ACTOR and TRIGGERING_ACTOR (both must be OWNER),
# AUTOPILOT_LEAK_EXTRA, GATE_MAX_BATCH (4), GATE_WAIT_MINUTES (240), GATE_POLL_SECONDS (60),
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
if [ "${GATE:-}" != on ] && [ "$dry" = 0 ]; then
  echo "agent-merge-gate: off (the repository variable GATE is not 'on'); nothing done"
  exit 0
fi
die() { echo "agent-merge-gate: $*" >&2; exit 1; }
[ -n "${GH_TOKEN:-}" ] || die "no token; failing closed"
[[ "$REPO" =~ ^[A-Za-z0-9._-]+/[A-Za-z0-9._-]+$ ]] || die "REPO is not owner/name"
[ "${ACTOR:-}" = "$OWNER" ] && [ "${TRIGGERING_ACTOR:-}" = "$OWNER" ] \
  || die "only $OWNER may run the gate (actor '${ACTOR:-}', triggering actor '${TRIGGERING_ACTOR:-}')"
[[ "$MAX_BATCH" =~ ^[1-8]$ ]] || die "GATE_MAX_BATCH must be 1 to 8"
[[ "$WAIT_MINUTES" =~ ^[0-9]{1,3}$ ]] || die "GATE_WAIT_MINUTES must be a whole number"
[[ "$POLL" =~ ^[0-9]{1,4}$ ]] || die "GATE_POLL_SECONDS must be a whole number"
[[ "$BUDGET_MINUTES" =~ ^[0-9]{1,4}$ ]] || die "GATE_BUDGET_MINUTES must be a whole number"
[ -n "${AUTOPILOT_LEAK_EXTRA:-}" ] || die "the secret AUTOPILOT_LEAK_EXTRA is empty, so the name check cannot run; nothing landed"
# A bad pattern is exit 2: refuse now rather than read every diff as a hit.
printf 'x\n' | grep -i -E -- "$AUTOPILOT_LEAK_EXTRA" > /dev/null 2>&1
[ $? -le 1 ] || die "AUTOPILOT_LEAK_EXTRA is not a valid extended regex; nothing landed"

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

# --- readiness of one PR: prints `ready <alone 0|1>` or `not <reason>` (`hold <reason>` holds) ---
ready_pr() { # pr-number
  local n="$1" pj="$work/p-$1" ref head base issue labels paid first want precheck rf_sha rf tries
  jq --argjson n "$n" '.[] | select(.number == $n)' "$work/pulls.json" > "$pj.json" || { echo "not unreadable"; return; }
  ref="$(jq -r '.head.ref // ""' "$pj.json")"; head="$(jq -r '.head.sha // ""' "$pj.json")"; base="$(jq -r '.base.ref // ""' "$pj.json")"
  [[ "$head" =~ ^[0-9a-f]{40}$ ]] || { echo "not head sha unreadable"; return; }
  issue="${ref#agent/}"; issue="${issue%%-*}"
  labels=",$(jq -r '[.labels[].name] | join(",")' "$pj.json"),"
  case "$labels" in *,$HOLD,* | *,needs-po,* | *,prereview-stuck,* | *,needs-fable-final,* | *,review:changes,*)
    echo "not held by a label on the PR"; return ;; esac
  case "$labels" in *,review:approve,*) ;; *) echo "not no review:approve label"; return ;; esac
  if [ "$base" != "$FEAT" ] && ! [[ "$base" =~ ^agent/${issue}-[A-Za-z0-9._-]+$ ]]; then echo "not base $base is neither $FEAT nor an older round of #$issue"; return; fi
  api_get "repos/$REPO/issues/$issue" "$pj.issue" || { echo "not issue #$issue unreadable"; return; }
  [ "$(jq -r '.user.login // ""' "$pj.issue")" = "$OWNER" ] || { echo "not issue #$issue was not opened by $OWNER"; return; }
  labels=",$(jq -r '[.labels[].name] | join(",")' "$pj.issue"),"
  case "$labels" in *,$HOLD,* | *,needs-po,* | *,prereview-stuck,*) echo "not issue #$issue is held by a label"; return ;; esac
  api_list "repos/$REPO/issues/$n/comments?per_page=100" "$pj.comments" || { echo "not comments unreadable"; return; }
  jq --arg bot "$BOT" '[.[] | select(.user.login == $bot) | {id, at: .created_at, body: (.body // ""),
    first: ((.body // "") | split("\n")[0] | sub("\r$"; ""))}] | sort_by(.at, .id)' "$pj.comments" > "$pj.bot" \
    || { echo "not comments unreadable"; return; }
  # The latest paid review must be for this head.
  jq '[.[] | select(.first | startswith("Automated review ("))] | last // empty' "$pj.bot" > "$pj.paid"
  [ -s "$pj.paid" ] || { echo "not no paid review"; return; }
  first="$(jq -r '.first' "$pj.paid")"
  case "$first" in *"HEAD MOVED"*) echo "not the latest paid review says HEAD MOVED"; return ;; esac
  jq -r '.body' "$pj.paid" | tr -d '\r' > "$pj.paid.md"
  grep -qxF "Head: $head" "$pj.paid.md" || { echo "not the latest paid review has no Head: line for the head ${head:0:9}"; return; }
  ! grep -qxF "needs fable final" "$pj.paid.md" || { echo "not needs a Fable final review"; return; }
  [ "$(body_verdict < "$pj.paid.md")" = APPROVE ] || { echo "not the latest paid review is not one clean VERDICT: APPROVE"; return; }
  api_get "repos/$REPO/commits/$head/statuses?per_page=100" "$pj.st" || { echo "not statuses unreadable"; return; }
  precheck="$(jq -r '[.[] | select(.context == "agent-precheck")][0].state // "missing"' "$pj.st")"
  [ "$precheck" = success ] || { echo "not agent-precheck is $precheck"; return; }
  if jq -e '[.labels[].name] | index("check:script") != null' "$pj.issue" > /dev/null; then
    rf_sha="$head"
    if [ "$base" != "$FEAT" ]; then
      want="$(first_round_pr "$issue" "$OWNER" "$n")" || { echo "not the first round of #$issue unreadable"; return; }
      [ -n "$want" ] || { echo "not no first round PR of #$issue for its Red first result"; return; }
      rf_sha="${want#* }"
    fi
    rf="$(red_first_state "$rf_sha")" || { echo "not Red first unreadable"; return; }
    [ "$rf" = success ] || { echo "not Red first is $rf"; return; }
  fi
  # Earlier gate tries at this head.
  tries="$(jq --arg h "Head: $head" '[.[] | select((.first == "Merge gate: red-batch" or .first == "Merge gate: red-alone")
    and (.body | split("\n") | map(sub("\r$"; "")) | any(.[]; . == $h)))] | length' "$pj.bot")" || { echo "not comments unreadable"; return; }
  if jq -e --arg h "Head: $head" 'any(.[]; .first == "Merge gate: red-alone" and (.body | split("\n") | map(sub("\r$"; "")) | any(.[]; . == $h)))' "$pj.bot" > /dev/null \
    || [ "$tries" -ge 2 ]; then
    echo "hold the gate already failed with this head ${head:0:9} ($tries tries)"; return
  fi
  echo "ready $tries"
}

# --- one attempt: build the batch on the current tip; sets batch, tip, gate_sha ---
build_batch() {
  local line n verdict issue ref head reason alone picked=0 commits title author range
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
    case "$verdict" in
      ready*) echo "${verdict#ready } $n" >> "$work/ready.txt" ;;
      hold*)
        reason="${verdict#hold }"
        issue="$(jq -r --argjson n "$n" '.[] | select(.number == $n) | .head.ref' "$work/pulls.json")"; issue="${issue#agent/}"; issue="${issue%%-*}"
        hold "$issue" "PR $n: $reason" ;;
      *) say "PR $n: not ready: ${verdict#not }" ;;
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
      continue
    fi
    if ! git merge --squash --no-commit "$head" > "$work/merge.out" 2>&1; then
      git reset -q --hard HEAD > /dev/null 2>&1
      # merge-tree: 0 merges cleanly on the bare tip, 1 conflicts there, anything else is an error.
      git merge-tree --write-tree "$tip" "$head" > /dev/null 2>&1
      case $? in
        0)
          if [ -n "$batch" ]; then say "PR $n: conflicts with an earlier PR of this batch only; it waits for the next batch"
          else say "PR $n: the squash failed although it merges on the bare tip; skipped"; fi
          continue ;;
        1) ;;
        *) say "PR $n: could not test whether it merges onto $FEAT; skipped"; continue ;;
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
      continue
    fi
    # The squash message: the PR title and number, the source, and the trailers of its commits.
    title="$(jq -r --argjson n "$n" '.[] | select(.number == $n) | .title // ""' "$work/pulls.json" | tr -d '\000-\037' | cut -c1-200)"
    range="$(git merge-base "$tip" "$head")..$head"
    author="$(git log -1 --format='%an <%ae>' "$head")"
    {
      echo "${title:-Agent PR $n} (PR $n)"
      echo
      echo "Squashed by the merge gate from $ref at $head."
      commits="$(git log --format='%(trailers:only,unfold)' "$range" | grep -v '^[[:space:]]*$' | awk '!seen[$0]++')"
      [ -z "$commits" ] || { echo; printf '%s\n' "$commits"; }
    } > "$work/msg-$n.txt"
    # The name check: added lines and the message. Exit 1 of grep is "no match"; anything else is a hit.
    { git diff --cached -U0 | grep '^+' | grep -v '^+++ '; cat "$work/msg-$n.txt"; } > "$work/added-$n.txt"
    grep -i -E -- "$AUTOPILOT_LEAK_EXTRA" "$work/added-$n.txt" > /dev/null 2>&1
    if [ $? -ne 1 ]; then
      git reset -q --hard HEAD > /dev/null 2>&1
      say "PR $n: the name check found a name that must not appear in this repository; dropped and held"
      printf 'The name check found a name that must not appear in this public repository in the changes or the commit messages of PR %s. Nothing was pushed. The owner removes it and lifts the hold.\n' "$n" > "$work/leak.md"
      gate_comment "$n" "$head" held "$work/leak.md"
      hold "$issue" "the merge gate's name check matched PR $n"
      continue
    fi
    if ! git -c user.name="$BOT" -c user.email="41898282+github-actions[bot]@users.noreply.github.com" \
      commit -q --author="$author" -F "$work/msg-$n.txt" > /dev/null 2>&1; then
      git reset -q --hard HEAD > /dev/null 2>&1
      say "PR $n: the squash commit failed; skipped"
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
        st="$(jq -r --arg f "$f" --arg br "$br" '[.[] | select((.path // "" | split("/") | last | split("@") | first) == $f and .head_branch == $br)]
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

# The gate's own runs still going at a sha it gives up on are cancelled: they would only spend runners.
cancel_rest() { # sha
  local id
  api_runs "repos/$REPO/actions/runs?head_sha=$1&per_page=100" "$work/left.json" || return 0
  for id in $(jq -r '.[] | select(.status != "completed") | .id' "$work/left.json"); do
    [[ "$id" =~ ^[0-9]{1,20}$ ]] || continue
    write_api "cancel run $id at ${1:0:9}" -X POST "repos/$REPO/actions/runs/$id/cancel" || true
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
  git_push "$gate_sha:refs/heads/$gate_branch" || { say "the push of $gate_branch was refused ($(head -c 200 "$work/push.err" | tr '\n' ' '))"; finish 1; }
  say "pushed $gate_branch"
  for f in $CHECKS; do
    gh api -X POST "repos/$REPO/actions/workflows/$f/dispatches" -f "ref=$gate_branch" > /dev/null 2> "$work/err" \
      || { say "the dispatch of $f on $gate_branch failed ($(head -c 200 "$work/err" | tr '\n' ' ')); nothing landed"; finish 1; }
  done
  say "dispatched $CHECKS on $gate_branch; waiting up to $((cap / 60)) minutes"
  result="$(wait_checks "$gate_sha" "$gate_branch" "$cap")"
  say "checks at $gate_sha: $result"
  if [ "$result" = green ]; then
    moved=""
    while read -r n head commit issue; do
      if ! api_get "repos/$REPO/pulls/$n" "$work/now.json" \
        || [ "$(jq -r '.state + " " + (.head.sha // "")' "$work/now.json")" != "open $head" ]; then moved="$moved $n"; fi
    done < "$work/batch.txt"
    if [ -z "$moved" ] && git_push "$gate_sha:refs/heads/$FEAT"; then
      say "fast-forwarded $FEAT to $gate_sha"
      while read -r n head commit issue; do
        printf 'Landed on `%s` as %s (squashed from head `%s`). CI (full suite), UI checks and Script tests were green at `%s` on `%s`:\n\n' \
          "$FEAT" "$commit" "$head" "$gate_sha" "$gate_branch" > "$work/ok.md"
        cat "$work/checks.md" >> "$work/ok.md"
        gate_comment "$n" "$head" landed "$work/ok.md"
        write_api "close PR $n" -X PATCH "repos/$REPO/pulls/$n" -f state=closed
        # Older open rounds of the same story are superseded.
        jq -r --arg repo "$REPO" --arg bot "$BOT" --arg p "agent/$issue-" --argjson n "$n" '.[] | select(.number < $n
          and .head.repo.full_name == $repo and .user.login == $bot and (.head.ref | startswith($p))) | .number' "$work/pulls.json" > "$work/older.txt"
        while read -r old; do
          [ -n "$old" ] || continue
          printf 'Superseded: the story landed on `%s` as %s through PR %s.\n\n%s\n' "$FEAT" "$commit" "$n" "$footer" > "$work/sup-$old.md"
          comment "$old" "$work/sup-$old.md" "comment on PR $old (superseded by PR $n)"
          write_api "close PR $old (superseded)" -X PATCH "repos/$REPO/pulls/$old" -f state=closed
        done < "$work/older.txt"
      done < "$work/batch.txt"
      git_push ":refs/heads/$gate_branch" || say "the gate branch $gate_branch could not be deleted (harmless)"
      finish 0
    fi
    if [ -n "$moved" ]; then say "PR$moved moved or closed while the checks ran"; else say "$FEAT moved while the checks ran ($(head -c 200 "$work/push.err" | tr '\n' ' '))"; fi
    attempt=$((attempt + 1))
    if [ "$attempt" -gt "$MAX_RESTARTS" ]; then say "started over $MAX_RESTARTS times; nothing landed"; finish 1; fi
    say "starting over on the new tip (restart $attempt of $MAX_RESTARTS)"
    continue
  fi
  cancel_rest "$gate_sha"
  if [ "$result" = timeout ]; then
    say "the checks at $gate_sha did not finish in $((cap / 60)) minutes (the runner queue, not the PRs); nothing landed, the next run tries again"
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
