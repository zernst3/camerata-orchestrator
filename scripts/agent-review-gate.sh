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
# No review until CI is green at the head (#1417). The gate reads the workflow runs at each PR's head
# sha (every event, dispatched runs included, the latest run of each workflow) and refuses, spending
# nothing, unless every required workflow there completed with success. The required workflows are one
# setting, REQUIRED_WORKFLOWS (default below): `Label=file.yml` entries separated by `;`. CI (ci.yml) is
# always required; any other entry is required once its file exists on the PR's base branch. The
# commit statuses in REQUIRED_STATUSES (default agent-precheck) are required once the base tip carries
# one of that name. The refusal prints one line per workflow that is missing, running or red, with the
# failing job names. A query that fails, returns nothing or cannot be parsed refuses (fail closed). The
# head is read again at the end and a head that moved refuses. Owner-only override: ALLOW_RED=true with
# ALLOW_RED_REASON (three words or more) lets the review run over a red; the reason goes into ci.txt,
# into OUT_DIR/allow-red-reason.txt and from there into the first line of the review comment.
#
# For each PR it saves plain files under OUT_DIR/pr-<n>/ (no secrets): title.txt, body.md, meta.txt,
# brief-<issue>.md (every linked issue's body: the brief; a note instead when the issue was not
# opened by the owner), comments.md (the PR's comments from the owner and the Actions bot; any other
# comment is one `comment by <login> left out` line), issue-<issue>-comments.md (the round history,
# filtered the same way), ci.txt (the workflow runs, statuses and check runs at the head sha) and
# base-ci.txt (the same workflows and statuses at the base branch tip, marked with its sha). PR and
# issue text is attacker-controllable on a public repository, so it is only ever data for the
# reviewer; the reviewer has no write tool, no network tool and no token.
# OUT_DIR/prs.txt and OUT_DIR/model-id.txt are written too, and the same values go to GITHUB_OUTPUT.
#
# Spend cap: the last check, see scripts/agent-spend-check.sh (needs SPEND_LEDGER_DEPLOY_KEY and the AGENT_SPEND_CAP_* secrets).
#
# Tested by scripts/test-agent-review.sh, which stubs gh. Kept to bash 3.2.

set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=scripts/agent-review-lib.sh
. "${here}/agent-review-lib.sh"

owner="${OWNER:-zernst3}"
prereview_cap="${PREREVIEW_CAP:-6}"
# Which model reviews what (#1422). With MODEL=auto a review of a fix round or a merge round runs on
# sonnet when sonnet_fix_rounds is true and the round's diff is at most round_max_lines changed code
# lines (tests excluded); anything else runs on first_round_model. An explicit MODEL always wins.
sonnet_fix_rounds="${SONNET_FIX_ROUNDS:-true}"
first_round_model="${FIRST_ROUND_MODEL:-opus}"
round_max_lines="${ROUND_MAX_LINES:-400}"
# A story needs a Fable final when its issue has this label or its PR touches one of these paths.
fable_label="fable-final"
fable_path_re='^(\.github/|ci/|scripts/agent-|scripts/[^/]*(gate|guard)|scripts/red-first|scripts/story-check\.sh)'
# The markers around the pre-review's fix section in an issue body (written by agent-review-publish.sh).
prereview_start='<!-- prereview-fixes:start -->'
prereview_end='<!-- prereview-fixes:end -->'
test_path_re='(^|/)(tests?|__tests__)/|(^|/)test-[^/]*$|_tests?\.|\.test\.|\.spec\.'
: "${REPO:?}" "${PRS:?}" "${MODEL:?}" "${GROUP:?}" "${MAX_TURNS:?}" "${MAX_BUDGET_USD:?}"
: "${ACTOR:?}" "${TRIGGERING_ACTOR:?}" "${OUT_DIR:?}"

# The setting: which workflows must be green at the head. One list, read here and nowhere else.
# `Label=file.yml` entries, `;` between them. CI (ci.yml) is always required; the others are required
# once their file exists on the base branch.
DEFAULT_REQUIRED_WORKFLOWS="CI=ci.yml;UI checks (Linux)=ui-checks.yml;Script tests=script-tests.yml"
DEFAULT_REQUIRED_STATUSES="agent-precheck"
# agent-precheck is required of every agent-built PR (head branch agent/**) once this script is on main,
# the branch the agent-build workflow runs from. It does not depend on what the PR's base tip carries:
# a first round PR's base never has the status.
precheck_script="agent-build-precheck.sh"
agent_branch_re='^agent/'
# Red first is required only of a story whose linked issue has this label, and is matched by the result
# artifact of the PR head sha from a completed, successful run of this workflow file (a dispatched run
# runs at the trusted ref's sha, not at the PR head, so the head sha is in the artifact name).
check_script_label="check:script"
red_first_file="red-first.yml"
red_first_artifact="red-first-result-"
# The branches a dispatched Red first run may come from (comma separated). Read here, in the trusted
# checkout, never from the dispatched ref.
red_first_trusted_refs="${RED_FIRST_TRUSTED_REFS:-main,feat/audit-report-export}"
ALWAYS_REQUIRED_FILE="ci.yml"
# The click-through workflow: a pre-review of an agent head does not wait for it (see the CI check).
UI_CHECKS_FILE="ui-checks.yml"
required_workflows="${REQUIRED_WORKFLOWS:-$DEFAULT_REQUIRED_WORKFLOWS}"
required_statuses="${REQUIRED_STATUSES:-$DEFAULT_REQUIRED_STATUSES}"
allow_red="${ALLOW_RED:-false}"
allow_red_reason="${ALLOW_RED_REASON:-}"

refuse() {
  echo "agent-review-gate: refused: $1" >&2
  exit 1
}

# The one place the review models are mapped. The owner checks these ids (docs/AGENT_BUILDS.md).
# prereview is the cheap pre-review (#1420): its model is the setting PREREVIEW_MODEL (an OpenRouter
# deepseek/ slug, the same model the agent builds use), never named anywhere else.
model_id() {
  case "$1" in
    opus) echo "claude-opus-5-5" ;;
    fable) echo "claude-fable-5-2" ;;
    sonnet) echo "claude-sonnet-5-5" ;;
    prereview)
      [[ "${PREREVIEW_MODEL:-}" =~ ^deepseek/[a-z0-9][a-z0-9._:-]{0,80}$ ]] || return 1
      echo "$PREREVIEW_MODEL"
      ;;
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

# The workflow runs at a commit, as one JSON array of runs, for every event and every branch. Fails
# (returns 1) when the query fails, answers with something that is not a run list or is not JSON.
runs_at() { # sha
  local raw
  raw="$(gh api --paginate "repos/${REPO}/actions/runs?head_sha=${1}&per_page=100")" || return 1
  printf '%s' "$raw" | jq -s -e 'if length > 0 and all(.[]; type == "object" and (.workflow_runs | type) == "array")
    then [.[].workflow_runs[]] else error("not a run list") end' 2> /dev/null
}

# The commit statuses at a commit, as one JSON array. Same failure rule.
statuses_at() { # sha
  local raw
  raw="$(gh api --paginate "repos/${REPO}/commits/${1}/statuses")" || return 1
  printf '%s' "$raw" | jq -s -e 'if length > 0 and all(.[]; type == "array")
    then [.[][]] else error("not a status list") end' 2> /dev/null
}

# The state of one workflow file among the runs: "<state>|<run id>". The latest run (then the latest
# attempt) of that file decides, so an earlier failed attempt never counts against a green later one.
# Matches the workflow file (the run name can be a custom run-name), whatever the event.
workflow_state() { # runs-json file
  printf '%s' "$1" | jq -r --arg f "$2" '
    [ .[] | select(((.path // "") | sub("@.*$"; "") | split("/") | last) == $f) ]
    | sort_by(.created_at, .id, (.run_attempt // 0)) | last
    | if . == null then "missing|"
      elif .status != "completed" then "running (" + (.status // "unknown") + ")|" + (.id | tostring)
      elif .conclusion == "success" then "success|" + (.id | tostring)
      else "red (" + (.conclusion // "unknown") + ")|" + (.id | tostring) end'
}

# The state of one commit status context: the newest status of that context decides.
status_state() { # statuses-json context
  printf '%s' "$1" | jq -r --arg c "$2" '
    [ .[] | select(.context == $c) ] | sort_by(.id) | last
    | if . == null then "missing"
      elif .state == "success" then "success"
      else "red (" + (.state // "unknown") + ")" end'
}

# red_first_state (the Red first state of a head sha) is in scripts/agent-review-lib.sh, shared with
# the merge gate.

# The names of the jobs that failed in a run, for the operator to send back to the builder.
failing_jobs() { # run-id
  gh api --paginate "repos/${REPO}/actions/runs/${1}/jobs?filter=latest&per_page=100" 2> /dev/null \
    | jq -s -r '[.[].jobs[]? | select(.conclusion == "failure" or .conclusion == "timed_out" or .conclusion == "cancelled") | .name | gsub("[\r\n]"; " ")] | join(", ")' 2> /dev/null || true
}

# Which set a green CI run was, told from the run's JOBS only (#1448): never from its title, its name,
# its event or any input, which the branch or the dispatcher can write. Prints one word.
#   light  the job "Changed crate tests (light set)" succeeded, and there is at least one test partition
#          job and every partition and long test job was skipped
#   full   at least one partition and one long test job, all succeeded, and the light job did not succeed
#   mixed  anything else (a half run, a cancelled job, a renamed job, no test job at all)
# Fails (returns 1) when the jobs cannot be read or are not a job list.
ci_run_kind() { # run-id
  local raw
  raw="$(gh api --paginate "repos/${REPO}/actions/runs/${1}/jobs?filter=latest&per_page=100")" || return 1
  printf '%s' "$raw" | jq -s -r -e 'if length > 0 and all(.[]; type == "object" and (.jobs | type) == "array") then
      [.[].jobs[]] as $j
      | [ $j[] | select((.name // "") | startswith("Test gate (partition ")) ] as $p
      | [ $j[] | select((.name // "") | startswith("Test gate (long test ")) ] as $l
      | [ $j[] | select(.name == "Changed crate tests (light set)") ] as $c
      | if ($c | length) == 1 and $c[0].conclusion == "success" and ($p | length) > 0
           and all(($p + $l)[]; .conclusion == "skipped") then "light"
        elif ($p | length) > 0 and ($l | length) > 0 and all(($p + $l)[]; .conclusion == "success")
           and all($c[]; .conclusion != "success") then "full"
        else "mixed" end
    else error("not a job list") end' 2> /dev/null
}

# The number of crates a light run tested, from the name of a step of its light job ("Light set crates:
# <n>", written by ci.yml from the scope job's count): a number, or "unknown" when it cannot be read.
# Never a reason to refuse (#1448).
ci_light_crates() { # run-id
  local n
  n="$(gh api --paginate "repos/${REPO}/actions/runs/${1}/jobs?filter=latest&per_page=100" 2> /dev/null \
    | jq -s -r '[.[].jobs[]? | select(.name == "Changed crate tests (light set)") | .steps[]?.name
        | select(test("^Light set crates: [0-9]{1,6}$")) | sub("^Light set crates: "; "")] | if length == 1 then .[0] else "unknown" end' 2> /dev/null)" || n=""
  case "$n" in '' | *[!0-9]*) echo unknown ;; *) echo "$n" ;; esac
}

# Whether an earlier completed CI run at this head was a red FULL run: its conclusion is failure or
# timed_out and a test partition or long test job of it ran (was not skipped). Prints the run id of the
# first such run, or nothing. Returns 1 when a run's jobs cannot be read (the caller refuses).
earlier_red_full_run() { # runs-json current-run-id
  local id raw hit
  for id in $(printf '%s' "$1" | jq -r --arg cur "$2" '[ .[] | select(((.path // "") | sub("@.*$"; "") | split("/") | last) == "ci.yml"
      and (.id | tostring) != $cur and .status == "completed" and (.conclusion == "failure" or .conclusion == "timed_out")) | .id | tostring ] | .[]'); do
    [[ "$id" =~ ^[0-9]{1,20}$ ]] || return 1
    raw="$(gh api --paginate "repos/${REPO}/actions/runs/${id}/jobs?filter=latest&per_page=100")" || return 1
    # a red run is light only when the light job actually ran; every other red run (the build failed,
    # a partition failed, the run timed out) is a full run and blocks a later light run
    hit="$(printf '%s' "$raw" | jq -s -r -e 'if length > 0 and all(.[]; type == "object" and (.jobs | type) == "array") then
        [.[].jobs[] | select((.name // "") == "Changed crate tests (light set)")
          | select(.conclusion != "skipped" and .conclusion != null)] | length
      else error("not a job list") end' 2> /dev/null)" || return 1
    if [ "$hit" -eq 0 ]; then echo "$id"; return 0; fi
  done
  return 0
}

# The same filter for an earlier PR's comments, which also leaves out the bot's pre-review comments:
# a pre-review is a cheap first pass and never an earlier verdict of a paid review (#1419).
keep_trusted_review_comments() {
  jq -r --arg owner "$owner" '.[]
    | (.user.login // "unknown") as $raw
    | ($raw | gsub("[^-A-Za-z0-9_.]"; "?") | .[0:39]) as $login
    | if $raw == $owner or $raw == "github-actions[bot]"
      then (if ((.body // "") | startswith("Pre-review (")) then empty
            else "### " + $login + " at " + (.created_at // "") + "\n\n" + (.body // "") + "\n" end)
      else "### comment by " + $login + " left out\n"
      end'
}

# The earlier round of a fix round pushed onto the same PR (#1480): the latest verdict the Actions bot
# posted on this PR for another head. A verdict is a bot comment whose first line starts with
# "Automated review (" (a paid review) or, only when the run is itself a pre-review, "Pre-review (" (a
# pre-review is never an earlier round of a paid review, #1419), whose first line does not say HEAD MOVED
# (that review was not counted) and whose line 3 is exactly "Head: <40 hex>" (where publish writes it;
# the same line anywhere else is model text). A comment by anyone else is ignored, whatever it says.
# Prints the head sha of that verdict and writes its body to body-file, or prints nothing when there is
# none. Fails (returns 1) when the comments cannot be read or are not a comment list: the caller then
# reviews a first round (fail closed).
earlier_verdict_in_pr() { # pr current-head-sha pre-reviews-count(yes|no) body-file
  local raw sel head
  raw="$(gh api --paginate "repos/${REPO}/issues/${1}/comments")" || return 1
  sel="$(printf '%s' "$raw" | jq -s -c -e --arg head "$2" --arg pre "$3" 'if length > 0 and all(.[]; type == "array")
      and all(.[][]; type == "object")
    then [.[][] | select((.user.login // "") == "github-actions[bot]")
          | ((.body // "") | tostring | gsub("\r"; "") | split("\n")) as $l
          | ($l[0] // "") as $first
          | select(($first | startswith("Automated review (")) or ($pre == "yes" and ($first | startswith("Pre-review ("))))
          | select(($first | contains("HEAD MOVED")) | not)
          | select(($l[1] // "") == "" and (($l[2] // "") | test("^Head: [0-9a-f]{40}$")))
          | {id: (.id // 0), at: (.created_at // ""), head: ($l[2] | .[6:]), body: (.body // "")}
          | select(.head != $head)]
         | sort_by(.at, .id) | [last]
    else error("not a comment list") end' 2> /dev/null)" || return 1
  head="$(printf '%s' "$sel" | jq -r '.[0].head // ""')" || return 1
  [ -z "$head" ] || [[ "$head" =~ ^[0-9a-f]{40}$ ]] || return 1
  printf '%s' "$sel" | jq -r '.[0].body // ""' > "$4" || return 1
  printf '%s\n' "$head"
}

one_line() { # name value
  case "$2" in *$'\n'* | *$'\r'*) refuse "$1 must be one line" ;; esac
}
one_line prs "$PRS"; one_line model "$MODEL"; one_line group "$GROUP"
one_line max_turns "$MAX_TURNS"; one_line max_budget_usd "$MAX_BUDGET_USD"

case "$sonnet_fix_rounds" in true | false) ;; *) refuse "SONNET_FIX_ROUNDS must be true or false" ;; esac
case "$first_round_model" in opus | fable) ;; *) refuse "FIRST_ROUND_MODEL must be opus or fable" ;; esac
[[ "$round_max_lines" =~ ^[0-9]{1,6}$ ]] || refuse "ROUND_MAX_LINES must be a whole number"
MODEL_ID=""
# auto is resolved after the PRs are read, when it is known whether each is a fix round
if [ "$MODEL" != auto ]; then
  MODEL_ID="$(model_id "$MODEL")" || refuse "model '$MODEL' is not auto, opus, fable, sonnet or prereview, or (prereview) the setting PREREVIEW_MODEL is not a deepseek/ slug"
fi
PROVIDER=anthropic
if [ "$MODEL" = prereview ]; then PROVIDER=openrouter; fi
[[ "$prereview_cap" =~ ^[0-9]{1,3}$ ]] && [ "$prereview_cap" -ge 1 ] || refuse "PREREVIEW_CAP must be a whole number from 1 to 999"
case "$GROUP" in true | false) ;; *) refuse "group must be true or false" ;; esac
[[ "$MAX_TURNS" =~ ^[0-9]{1,4}$ ]] || refuse "max_turns must be a whole number"
[ "$MAX_TURNS" -ge 1 ] && [ "$MAX_TURNS" -le 1000 ] || refuse "max_turns must be 1 to 1000"
[[ "$MAX_BUDGET_USD" =~ ^[0-9]{1,3}(\.[0-9]{1,2})?$ ]] || refuse "max_budget_usd must be a plain dollar amount"
if [ "$(awk -v b="$MAX_BUDGET_USD" 'BEGIN { print (b > 50 || b <= 0) ? 1 : 0 }')" -eq 1 ]; then
  refuse "max_budget_usd must be above 0 and at most 50"
fi

# allow_red: owner only, in code, with a reason of three words or more. Checked before the general
# actor check so a non-owner is told why. The reason is printed into ci.txt and the review comment.
one_line allow_red "$allow_red"; one_line allow_red_reason "$allow_red_reason"
case "$allow_red" in
  true)
    { [ "$ACTOR" = "$owner" ] && [ "$TRIGGERING_ACTOR" = "$owner" ]; } || refuse "allow_red is owner-only: only $owner may run a review over a red"
    allow_red_reason="$(printf '%s' "$allow_red_reason" | tr -c '[:print:]' ' ' | sed 's/^ *//; s/ *$//')"
    [ "$(printf '%s' "$allow_red_reason" | wc -w | tr -d ' ')" -ge 3 ] || refuse "allow_red needs a reason of at least three words"
    ;;
  false) ;;
  *) refuse "allow_red must be true or false" ;;
esac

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

# The setting, parsed once: `Label=file.yml;...` and `context;...`. Fail closed on a malformed one, and
# on one that leaves CI out (CI is the floor).
set -f
old_ifs="$IFS"; IFS=';'
wf_entries=($required_workflows)
st_entries=($required_statuses)
IFS="$old_ifs"; set +f
wf_labels=(); wf_files=(); st_contexts=()
for entry in "${wf_entries[@]}"; do
  label="${entry%%=*}"; file="${entry#*=}"
  { [ "$label" != "$entry" ] && [ -n "$label" ] && [[ "$file" =~ ^[A-Za-z0-9._-]+\.ya?ml$ ]]; } \
    || refuse "REQUIRED_WORKFLOWS entry '$entry' is not Label=file.yml"
  wf_labels+=("$label"); wf_files+=("$file")
done
case ";${required_workflows};" in *"=${ALWAYS_REQUIRED_FILE};"*) ;; *) refuse "REQUIRED_WORKFLOWS must list ${ALWAYS_REQUIRED_FILE} (CI is always required)" ;; esac
for entry in ${st_entries[@]+"${st_entries[@]}"}; do
  [[ "$entry" =~ ^[A-Za-z0-9._\ /-]+$ ]] || refuse "REQUIRED_STATUSES entry '$entry' is not a status name"
  st_contexts+=("$entry")
done

mkdir -p "$OUT_DIR"
all_rounds_small=yes
if [ "$allow_red" = true ]; then printf '%s\n' "$allow_red_reason" > "${OUT_DIR}/allow-red-reason.txt"; fi
alone_seen=""

# The scripts on main: whether agent-precheck is required yet (a failed read refuses).
main_scripts="$(gh api "repos/${REPO}/contents/scripts?ref=main" \
  | jq -r 'if type == "array" then .[].name else error("not a file list") end')" \
  || refuse "could not read the scripts on main"
precheck_on_main=no
if grep -qxF "$precheck_script" <<< "$main_scripts"; then precheck_on_main=yes; fi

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

  check_script=no; check_script_issue=""
  pr_alone=false
  if printf '%s' "$pr_json" | jq -e '[.labels[].name] | index("review-alone") != null' > /dev/null; then pr_alone=true; fi
  [ "$pr_alone" = false ] || alone_seen="${alone_seen} #${n}"

  earlier_found=no
  fix_round=""; prev_cand=0; fable_why=""
  : > "${dir}/earlier-reviews.md"
  for i in $issues; do
    issue_json="$(gh api "repos/${REPO}/issues/${i}")" || refuse "could not read issue #${i} linked from #${n}"
    if printf '%s' "$issue_json" | jq -e '[.labels[].name] | index("review-alone") != null' > /dev/null; then
      alone_seen="${alone_seen} issue #${i} (of #${n})"
    fi
    if [ "$MODEL" = prereview ]; then
      # An owner question stops the loop until the PO rules (the label is lifted by hand).
      if printf '%s' "$issue_json" | jq -e '[.labels[].name] | index("needs-po") != null' > /dev/null; then
        refuse "issue #${i} (of #${n}) is labeled needs-po: the pre-review loop is stopped until the PO rules"
      fi
      # The safety cap: pre-reviews already posted by the bot on the issue's PRs.
      done_loops="$(prereview_count "$i" "$n")" || refuse "could not count the pre-reviews of issue #${i}"
      if [ "$done_loops" -ge "$prereview_cap" ]; then
        if [ -n "${GITHUB_OUTPUT:-}" ]; then echo "stuck_issues=${i}" >> "$GITHUB_OUTPUT"; fi
        refuse "issue #${i} has ${done_loops} pre-reviews, the cap is ${prereview_cap} (PREREVIEW_CAP): it is stuck; the label prereview-stuck is set and the EM decides"
      fi
    fi
    # Only the owner's briefs are saved: anyone can open an issue on a public repository.
    issue_author="$(printf '%s' "$issue_json" | jq -r '(.user.login // "unknown") | gsub("[^-A-Za-z0-9_.]"; "?") | .[0:39]')"
    if [ "$issue_author" != "$owner" ]; then
      printf 'Issue #%s was left out: it was opened by %s, not %s, so its body and comments are not given to the reviewer.\n' \
        "$i" "$issue_author" "$owner" > "${dir}/brief-${i}.md"
      continue
    fi
    if printf '%s' "$issue_json" | jq -e --arg l "$check_script_label" '[.labels[].name] | index($l) != null' > /dev/null; then check_script=yes; check_script_issue="$i"; fi
    printf '%s' "$issue_json" | jq -r '.body // ""' > "${dir}/brief-${i}.md"
    printf '%s' "$issue_json" | jq -r '"state: " + (.state // "unknown")' >> "${dir}/brief-${i}.state.txt"
    gh api --paginate "repos/${REPO}/issues/${i}/comments" \
      | keep_trusted_comments \
      > "${dir}/issue-${i}-comments.md" || refuse "could not read the comments of issue #${i}"
    # The review comments of this issue's earlier PRs (each round is a new PR), so a fix round can
    # check the earlier must-fixes. The PR itself is left out.
    earlier_prs="$(issue_prs "$i")" || refuse "could not list the earlier PRs of issue #${i}"
    for p in $earlier_prs; do
      [ "$p" != "$n" ] || continue
      # Only a PR of this repository (not a fork) by the bot or the owner is an earlier round.
      earlier_json="$(gh api "repos/${REPO}/pulls/${p}")" || refuse "could not read the earlier PR #${p} of issue #${i}"
      printf '%s' "$earlier_json" | pr_qualifies "$owner" || continue
      earlier_found=yes
      if [ "$p" -lt "$n" ] && [ "$p" -gt "$prev_cand" ]; then prev_cand="$p"; fi
      { echo "## Earlier PR #${p} (issue #${i})"; echo; gh api --paginate "repos/${REPO}/issues/${p}/comments" | keep_trusted_review_comments; } \
        >> "${dir}/earlier-reviews.md" || refuse "could not read the comments of the earlier PR #${p} of issue #${i}"
    done
    # A fix round: the issue has a "## ROUND N FIXES" section with N of 2 or more.
    # The pre-review's own section (between its markers) holds model text, so it is never read here.
    issue_round="$(printf '%s' "$issue_json" | jq -r '.body // ""' | awk -v s="$prereview_start" -v e="$prereview_end" 'index($0, s) { skip = 1 } !skip { print } index($0, e) { skip = 0 }' | sed -n 's/^## ROUND \([0-9][0-9]*\) FIXES.*$/\1/p' | sort -n | tail -n 1)"
    if [ -n "$issue_round" ] && [ "$issue_round" -ge 2 ] && [ "$issue_round" -gt "${fix_round:-0}" ]; then fix_round="$issue_round"; fi
    if printf '%s' "$issue_json" | jq -e --arg l "$fable_label" '[.labels[].name] | index($l) != null' > /dev/null; then
      fable_why="label ${fable_label} on issue #${i}"
    fi
  done
  # The earlier round inside this PR (#1480): with one PR per story a fix round pushes onto the same PR,
  # so the latest earlier verdict of the Actions bot on it (see earlier_verdict_in_pr) is the previous
  # round. A pre-review run counts earlier pre-reviews and paid reviews; a paid review counts paid ones.
  # Comments that cannot be read or parsed give a first round, on the first-round model (fail closed):
  # never a fix round with no must-fix list, and never the Replaces PR or ROUND N FIXES path below, which
  # would skip a verdict this PR may hold.
  count_pre=no; [ "$MODEL" != prereview ] || count_pre=yes
  same_head=""; same_unreadable=no
  if same_head="$(earlier_verdict_in_pr "$n" "$head_sha" "$count_pre" "${dir}/earlier-verdict.md")"; then
    if [ -n "$same_head" ]; then
      {
        echo "## Earlier round in this PR #${n} (head ${same_head})"
        echo
        echo "The latest verdict of the Actions bot on this PR for another head. If it has a must-fix list, that is the list to check."
        echo
        cat "${dir}/earlier-verdict.md"
        echo
        if [ "$earlier_found" = yes ]; then cat "${dir}/earlier-reviews.md"; fi
      } > "${dir}/earlier-reviews.new"
      mv "${dir}/earlier-reviews.new" "${dir}/earlier-reviews.md"
      earlier_found=yes
    fi
  else
    same_head=""; same_unreadable=yes
  fi
  rm -f "${dir}/earlier-verdict.md"
  if [ "$earlier_found" = no ]; then echo "no earlier reviews" > "${dir}/earlier-reviews.md"; fi

  # What kind of round is this (#1422)? A fix round in this PR (above) is diffed against the head of its
  # earlier verdict. Otherwise a merge round (a new PR that says it replaces an earlier one) counts as a
  # fix round and is diffed against the replaced PR's last head; so is a PR whose issue has a ROUND N
  # FIXES section (N of 2 or more), against the latest earlier PR of that issue.
  # A merge round is recognised only by a line that is exactly "Replaces PR <n>" (a trailing period
  # allowed) in the body of a PR opened by the bot or the owner; prose that happens to say "replaces"
  # is not one.
  replaced=""
  if printf '%s' "$pr_json" | pr_qualifies "$owner"; then
    replaced="$(printf '%s' "$pr_json" | jq -r '.body // ""' | tr -d '\r' | grep -E '^Replaces PR [0-9]{1,9}\.?$' | head -n 1 | grep -oE '[0-9]+' || true)"
  fi
  round_kind="first round"; prev_pr=""; prev_sha=""
  if [ "$same_unreadable" = yes ]; then
    round_kind="first round (the comments of #${n} could not be read or parsed to find an earlier round, so the first-round model reviews it all)"
  elif [ -n "$same_head" ]; then
    round_kind="fix round in this PR against ${same_head}"; prev_pr="$n"; prev_sha="$same_head"
  elif [ -n "$replaced" ] && [ "$replaced" != "$n" ]; then
    round_kind="merge round"; prev_pr="$replaced"
  elif [ -n "$fix_round" ]; then
    if [ "$prev_cand" -gt 0 ]; then
      round_kind="fix round ${fix_round}"; prev_pr="$prev_cand"
    else
      round_kind="first round (ROUND ${fix_round} FIXES, but no earlier PR was found to diff against)"
    fi
  fi
  round_ok=no; no_round_diff=no
  if [ -n "$prev_pr" ]; then
    if [ "$prev_pr" != "$n" ]; then
      prev_json="$(gh api "repos/${REPO}/pulls/${prev_pr}")" || refuse "could not read the previous round PR #${prev_pr} of #${n}"
      printf '%s' "$prev_json" | pr_qualifies "$owner" \
        || refuse "#${n} says it replaces PR #${prev_pr}, which is not a PR of this repository opened by the Actions bot or ${owner}"
      prev_sha="$(printf '%s' "$prev_json" | jq -r '.head.sha // empty')"
      [[ "$prev_sha" =~ ^[0-9a-f]{40}$ ]] || refuse "the previous round PR #${prev_pr} of #${n} has an odd head sha"
    fi
    # The round's line count is trusted only when it is the diff the reviewer reads: the previous head must
    # be an ancestor of this head (then the compare's three dots and the round diff's two dots agree), and
    # the answer must hold every file (the API lists 300 at most). Otherwise the more thorough review runs.
    cmp_out="$(gh api --paginate "repos/${REPO}/compare/${prev_sha}...${head_sha}" \
      | jq -s -r --arg t "$test_path_re" 'if length > 0 and all(.[]; type == "object" and (.files | type) == "array")
          then ([.[].files[]] | unique_by(.filename)) as $f
               | [(.[0].status // "unknown"), ((.[0].behind_by // -1) | tostring), ($f | length | tostring),
                  ($f | map(select(.filename | test($t) | not)) | map((.additions // 0) + (.deletions // 0)) | add // 0 | tostring)]
               | join(" ")
          else error("not a compare result") end' 2> /dev/null)" || cmp_out=""
    untrusted=""; ancestor=no
    if [ -z "$cmp_out" ]; then
      untrusted="the compare of the previous head with this head could not be read"
    else
      read -r cmp_status cmp_behind cmp_files round_lines <<< "$cmp_out"
      if [ "$cmp_status" != ahead ] && [ "$cmp_status" != identical ]; then
        untrusted="the previous head is not an ancestor of this head (compare status ${cmp_status})"
      elif [ "$cmp_behind" != 0 ]; then
        untrusted="the previous head is not an ancestor of this head (behind by ${cmp_behind})"
      else
        ancestor=yes
        if [ "$cmp_files" -ge 300 ]; then
          untrusted="the compare lists ${cmp_files} files, the API's limit of 300, so the count may be short"
        fi
      fi
    fi
    # A round diff needs the previous head in the review checkout. Another PR's head is fetched by its
    # number; a same-PR earlier head is not (refs/pull/<n>/head is this head now), so it is only there as
    # an ancestor of this head: with no proven ancestry there is no round diff, only the must-fix list.
    if [ "$prev_pr" != "$n" ] || [ "$ancestor" = yes ]; then
      printf '%s\n' "$prev_pr" > "${dir}/prev-pr.txt"
      printf '%s\n' "$prev_sha" > "${dir}/prev-head-sha.txt"
    else
      untrusted="${untrusted}; so there is no round diff"
      no_round_diff=yes
    fi
    if [ "$no_round_diff" = yes ]; then
      # Safe direction (#1480): with no trustworthy round diff the review is a first round in substance,
      # so the prompt's "Fix rounds converge" rule does not apply and every finding blocks. The earlier
      # verdict stays in earlier-reviews.md as context.
      round_kind="first round (the earlier verdict in this PR is at ${prev_sha} but there is no round diff: ${untrusted}; the whole PR is reviewed as a first round, every finding blocking, on the first-round model)"
    elif [ -n "$untrusted" ]; then
      round_kind="${round_kind} (line count not trusted: ${untrusted}; the first-round model is used)"
    else
      printf '%s\n' "$round_lines" > "${dir}/round-lines.txt"
      if [ "$round_lines" -le "$round_max_lines" ]; then round_ok=yes; fi
    fi
  fi
  printf '%s\n' "$round_kind" > "${dir}/round-kind.txt"
  if [ "$round_ok" = no ]; then all_rounds_small=no; fi

  # A Fable final is required for a story with the label or a PR touching the guarded paths.
  changed_paths="$(gh api --paginate "repos/${REPO}/pulls/${n}/files" \
    | jq -s -r 'if length > 0 and all(.[]; type == "array") then .[][] | .filename, (.previous_filename // empty) else error("not a file list") end')" \
    || refuse "could not read the files changed by #${n}"
  if [ -z "$fable_why" ]; then
    hit="$(printf '%s\n' "$changed_paths" | grep -E "$fable_path_re" | head -n 1 || true)"
    if [ -n "$hit" ]; then fable_why="path ${hit}"; fi
  fi
  if [ -n "$fable_why" ]; then printf '%s\n' "$fable_why" > "${dir}/fable-required.txt"; fi

  gh api --paginate "repos/${REPO}/issues/${n}/comments" \
    | keep_trusted_comments \
    > "${dir}/comments.md" || refuse "could not read the comments of #${n}"
  check_runs="$(gh api --paginate "repos/${REPO}/commits/${head_sha}/check-runs" \
    | jq -r '.check_runs[] | .name + ": " + (.conclusion // .status // "unknown")')" || refuse "could not read the checks of #${n}"

  # No review until CI is green at the head (#1417), and the base's own results for comparison.
  tip_json="$(gh api "repos/${REPO}/branches/${base_ref}")" || refuse "could not read the tip of the base branch ${base_ref} of #${n}"
  base_sha="$(printf '%s' "$tip_json" | jq -r '.commit.sha // empty')"
  [[ "$base_sha" =~ ^[0-9a-f]{40}$ ]] || refuse "the base branch ${base_ref} of #${n} has an odd tip sha"
  base_files="$(gh api "repos/${REPO}/contents/.github/workflows?ref=${base_ref}" \
    | jq -r 'if type == "array" then .[].name else error("not a file list") end')" \
    || refuse "could not read the workflow files on the base branch ${base_ref} of #${n}"
  head_runs="$(runs_at "$head_sha")" || refuse "could not read the workflow runs at the head of #${n}"
  [ "$(printf '%s' "$head_runs" | jq 'length')" -gt 0 ] || refuse "no workflow run at the head ${head_sha} of #${n}: CI has not started"
  head_statuses="$(statuses_at "$head_sha")" || refuse "could not read the commit statuses at the head of #${n}"
  base_runs="$(runs_at "$base_sha")" || refuse "could not read the workflow runs at the tip of ${base_ref}"
  base_statuses="$(statuses_at "$base_sha")" || refuse "could not read the commit statuses at the tip of ${base_ref}"

  head_lines=""; base_lines=""; problems=""; ci_kind=""; ci_crates=""
  rm -f "${dir}/ci-kind.txt"
  i=0
  while [ "$i" -lt "${#wf_files[@]}" ]; do
    label="${wf_labels[$i]}"; file="${wf_files[$i]}"; i=$((i + 1))
    hs="$(workflow_state "$head_runs" "$file")"; hstate="${hs%%|*}"; hid="${hs#*|}"
    bs="$(workflow_state "$base_runs" "$file")"; base_lines="${base_lines}${label}: ${bs%%|*}"$'\n'
    required=no
    if [ "$file" = "$ALWAYS_REQUIRED_FILE" ] || grep -qxF "$file" <<< "$base_files"; then required=yes; fi
    if [ "$required" = no ]; then
      head_lines="${head_lines}${label}: ${hstate} (not on the base branch, so not required)"$'\n'
      continue
    fi
    # UI checks run once per agent head, after the pre-review approves it (owner, 2026-12-18): the
    # click-throughs are about 80 machine-minutes, so a pre-review of an agent head does not wait for
    # them. A paid review still requires them green, and so does every head that is not an agent's.
    if [ "$MODEL" = prereview ] && [ "$file" = "$UI_CHECKS_FILE" ] && [[ "$head_ref" =~ $agent_branch_re ]]; then
      head_lines="${head_lines}${label}: ${hstate} (not required for a pre-review: they run after it approves)"$'\n'
      continue
    fi
    head_lines="${head_lines}${label}: ${hstate}"$'\n'
    if [ "$hstate" != success ]; then
      jobs=""; [ -z "$hid" ] || jobs="$(failing_jobs "$hid")"
      problems="${problems}  - ${label}: ${hstate}${jobs:+; failing jobs: $jobs}"$'\n'
    elif [ "$file" = "$ALWAYS_REQUIRED_FILE" ]; then
      # A green CI run is the light set or the full suite (#1448). The light set is accepted only on an
      # agent/** head; any other mix is refused (not a red to allow over: it is a run that proves less).
      kind="$(ci_run_kind "$hid")" || refuse "could not read the jobs of the CI run ${hid} at the head of #${n}"
      case "$kind" in
        light)
          [[ "$head_ref" =~ $agent_branch_re ]] || refuse "the CI run ${hid} at the head ${head_sha} of #${n} is the light set, which is accepted only on an agent/** branch (this head is ${head_ref}); run the full suite"
          red_full="$(earlier_red_full_run "$head_runs" "$hid")" || refuse "could not read the jobs of an earlier CI run at the head ${head_sha} of #${n}"
          [ -z "$red_full" ] || refuse "the CI run ${hid} at the head ${head_sha} of #${n} is the light set, but an earlier full CI run (${red_full}) at the same head is red; fix it and run the full suite"
          ci_kind="light set"
          ci_crates="$(ci_light_crates "$hid")" ;;
        full) ci_kind="full suite" ;;
        *) refuse "the CI run ${hid} at the head ${head_sha} of #${n} is neither a light set (its changed crate job green, every test partition skipped) nor a full suite (every partition and long test job green); send it back or run the full suite by hand" ;;
      esac
    fi
  done
  for ctx in ${st_contexts[@]+"${st_contexts[@]}"}; do
    hstate="$(status_state "$head_statuses" "$ctx")"; bstate="$(status_state "$base_statuses" "$ctx")"
    base_lines="${base_lines}${ctx}: ${bstate}"$'\n'
    # Required of an agent PR once the precheck script is on main; the base tip does not decide it.
    if [ "$precheck_on_main" != yes ]; then
      head_lines="${head_lines}${ctx}: ${hstate} (not required: ${precheck_script} is not on main yet)"$'\n'
      continue
    fi
    if ! [[ "$head_ref" =~ $agent_branch_re ]]; then
      head_lines="${head_lines}${ctx}: ${hstate} (not required: not an agent PR)"$'\n'
      continue
    fi
    head_lines="${head_lines}${ctx}: ${hstate}"$'\n'
    if [ "$hstate" != success ]; then problems="${problems}  - ${ctx}: ${hstate}"$'\n'; fi
  done
  # Red first: only a check:script story is held to it. Red first does not run on agent/ bases, so a
  # fix round (base branch agent/...) is matched to the result of the story's first-round head.
  if [ "$check_script" = yes ]; then
    rf_sha="$head_sha"
    if [[ "$base_ref" =~ $agent_branch_re ]]; then
      first="$(first_round_pr "$check_script_issue" "$owner" "$n")" || refuse "could not find the first round PR of issue #${check_script_issue}"
      [ -n "$first" ] || refuse "#${n} is a fix round of a check:script story (issue #${check_script_issue}) and no first round PR of this repository, opened by the Actions bot or ${owner}, was found for its Red first result"
      rf_sha="${first#* }"
      head_lines="${head_lines}Red first: first round PR #${first%% *} at ${rf_sha}"$'\n'
    fi
    rfstate="$(red_first_state "$rf_sha")" || refuse "could not read the Red first result of #${n}"
    head_lines="${head_lines}Red first: ${rfstate}"$'\n'
    if [ "$rfstate" != success ]; then problems="${problems}  - Red first: ${rfstate}"$'\n'; fi
  else
    head_lines="${head_lines}Red first: not a check:script story"$'\n'
  fi
  if [ -n "$problems" ] && [ "$allow_red" != true ]; then
    refuse "CI is not green at the head ${head_sha} of #${n}; send it back to its builder with the failing jobs:"$'\n'"${problems%$'\n'}"
  fi
  {
    echo "head sha: ${head_sha}"
    [ -z "$ci_kind" ] || echo "CI: ${ci_kind}"
    [ -z "$ci_crates" ] || echo "CI crates: ${ci_crates}"
    printf '%s' "$head_lines"
    if [ "$allow_red" = true ]; then
      echo "allow_red used by ${owner}. Reason: ${allow_red_reason}"
      if [ -n "$problems" ]; then echo "Allowed over:"; printf '%s' "$problems"; fi
    fi
    echo "check runs:"
    printf '%s\n' "$check_runs"
  } > "${dir}/ci.txt"
  { echo "base branch tip: ${base_ref} ${base_sha}"; printf '%s' "$base_lines"; } > "${dir}/base-ci.txt"
  # publish reads this for the first line of the review comment
  [ -z "$ci_kind" ] || printf '%s\n' "$ci_kind" > "${dir}/ci-kind.txt"

  {
    echo "pull request: ${n}"
    echo "base branch: ${base_ref}"
    echo "head branch: ${head_ref}"
    echo "head sha: ${head_sha}"
    echo "created at: $(printf '%s' "$pr_json" | jq -r '.created_at // "unknown"')"
    echo "older than 10 days: ${old}"
    echo "linked issues: ${issues:-none}"
  } > "${dir}/meta.txt"

  # A paid review starts only when the latest pre-review of this PR approved the exact head. Only the
  # Actions bot's comments count, and a verdict that does not parse is not an approval.
  if [ "$MODEL" != prereview ]; then
    pre_all="$(prereview_comments "$n")" || refuse "could not read the pre-reviews of #${n}"
    pre_body="$(printf '%s' "$pre_all" | jq -r 'if length == 0 then "" else .[-1].body // "" end')"
    if [ -z "$pre_body" ]; then
      refuse "no paid review of #${n}: the latest pre-review is none (run the prereview model first)"
    fi
    pre_head="$(printf '%s\n' "$pre_body" | sed -n 's/^Head: \([0-9a-f]\{40\}\)$/\1/p' | head -n 1)"
    pre_verdict="$(printf '%s\n' "$pre_body" | body_verdict)"
    [ "$pre_head" = "$head_sha" ] || refuse "no paid review of #${n}: its latest pre-review read head ${pre_head:-unknown}, not ${head_sha} (it ended ${pre_verdict})"
    [ "$pre_verdict" = APPROVE ] || refuse "no paid review of #${n}: its latest pre-review of this head ends ${pre_verdict}, not APPROVE"
  fi

  # Every result above is for head_sha. If the head moved while the gate read, none of it counts.
  again="$(gh api "repos/${REPO}/pulls/${n}")" || refuse "could not read #${n} again to check its head"
  [ "$(printf '%s' "$again" | jq -r '.head.sha // empty')" = "$head_sha" ] \
    || refuse "#${n} moved while the gate read it (it was ${head_sha}); dispatch again"
done

# Reviewed alone: one PR per run when the PR or its issue asks for it.
if [ -n "$alone_seen" ] && [ "$count" -gt 1 ]; then
  refuse "labeled review-alone:${alone_seen}; review it one per run, not in a group of $count"
fi

printf '%s\n' "$prs" > "${OUT_DIR}/prs.txt"
if [ "$MODEL" = auto ]; then
  if [ "$sonnet_fix_rounds" = true ] && [ "$all_rounds_small" = yes ]; then MODEL=sonnet; else MODEL="$first_round_model"; fi
  MODEL_ID="$(model_id "$MODEL")" || refuse "the model chosen for the run is not mapped"
fi
# The spend cap, last: the model of the run must have a price row and the provider's rolling day and week must have
# room for one more run (scripts/agent-spend-check.sh). A refusal names the cap and the reset time, never an amount.
PROVIDER="$PROVIDER" MODELS="$MODEL_ID" "${here}/agent-spend-check.sh" || refuse "the spend cap check refused this run (see the line above); no review was started"
printf '%s\n' "$MODEL" > "${OUT_DIR}/model.txt"
printf '%s\n' "$MODEL_ID" > "${OUT_DIR}/model-id.txt"
printf '%s\n' "$PROVIDER" > "${OUT_DIR}/provider.txt"
if [ -n "${GITHUB_OUTPUT:-}" ]; then
  echo "prs=${prs}" >> "$GITHUB_OUTPUT"
  echo "model_id=${MODEL_ID}" >> "$GITHUB_OUTPUT"
  echo "provider=${PROVIDER}" >> "$GITHUB_OUTPUT"
  echo "model=${MODEL}" >> "$GITHUB_OUTPUT"
fi
echo "agent-review-gate: passed for #${prs// /, #} (${MODEL} = ${MODEL_ID}, group=${GROUP})"
