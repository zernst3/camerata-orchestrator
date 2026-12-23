#!/usr/bin/env bash
# Publishes an agent run: checks the bundle, pushes ONLY agent/<issue>-<run>, opens a DRAFT pull
# request against BASE (READY instead when PR_READY says the in-job critic approved), then comments the usage on the issue. Runs in the publish job, which has
# the write token and never runs agent code.
#
# One PR per story (owner, 2026-12-18). A FIX ROUND is a build whose BASE is this issue's own agent
# branch (agent/<ISSUE>-<n>) with exactly one open pull request on it, opened by the Actions bot from
# this repository, whose base is not an agent branch. A fix round pushes the checked tip onto BASE as a
# plain fast-forward (never forced; a branch that moved during the build rejects it), opens no pull
# request, comments the new head on the existing one and dispatches the same checks on BASE. Every
# other build (a feat or main base, a merge round, another issue's branch, no or an untrusted open PR)
# is a first round as before. A PR lookup that cannot be read stops the publish: it never falls back
# to opening a second pull request.
#
# Environment: REPO ISSUE RUN_ID BASE MODEL START_SHA RESULT_JSON, and optionally PROVIDER
# (anthropic or openrouter; with openrouter MODEL is the deepseek/ slug), BUNDLE, SUMMARY,
# AGENT_EXIT (claude's exit code; default 0), LOOP_NOTES (the warm loop's notes file, optional), PR_READY (true: the in-job critic approved a green pass, so the
# new pull request opens READY instead of draft; only when the precheck is clean too; the critic is advisory), SMOKE (true: a smoke run, usage comment only),
# WITHHELD (true: the key scan withheld the output; nothing is published) with WITHHELD_CAUSE
# (found or unfinished), OUTPUT_MISSING (true: no output was uploaded at all).
# Run inside a clone with origin/<BASE> fetched.
#
# The usage comment is ALWAYS posted: a refused bundle, a rejected push, a failed PR creation, a
# dead agent and a missing result all fall through to it, because the money was spent. The job
# then exits 1 if any of those happened or the agent's exit code was not 0, so the run is red.
# Every file from the agent is data: the summary goes to the PR only through --body-file (cut to a
# safe size), the result JSON only through agent-build-report.sh, and no agent text is ever a
# command argument. Tested by scripts/test-agent-build-publish.sh (gh stubbed). Bash 3.2.

set -uo pipefail

: "${REPO:?}" "${ISSUE:?}" "${RUN_ID:?}" "${BASE:?}" "${MODEL:?}" "${RESULT_JSON:?}"
here="$(cd "$(dirname "$0")" && pwd)"
branch="agent/${ISSUE}-${RUN_ID}"
footer='🤖 Generated with [Claude Code](https://claude.com/claude-code)'
agent_exit="${AGENT_EXIT:-0}"
[[ "$agent_exit" =~ ^[0-9]{1,3}$ ]] || agent_exit=999
status=0
notes=""
add_note() { notes="${notes}${1}"$'\n'; }

# A zero-width space after every @ in agent text, so "@name" pings nobody.
zwsp="$(printf '\342\200\213')"
report="$(mktemp)"
body="$(mktemp)"
fix_body="$(mktemp)"
fix_comment="$(mktemp)"
trap 'rm -f "$report" "$body" "$fix_body" "$fix_comment"' EXIT

# Decides whether this build is a fix round onto an existing pull request. Sets fix_round to yes or
# no; for yes also fix_pr (its number), fix_pr_base (its base branch) and the file fix_body (its
# body). Returns 1 only when the answer could not be read; the caller then pushes nothing.
fix_round=no
fix_pr=""
fix_pr_base=""
decide_round() {
  local pulls count
  [[ "$ISSUE" =~ ^[0-9]{1,9}$ ]] || return 0
  [[ "$BASE" =~ ^agent/${ISSUE}-[0-9]{1,20}$ ]] || return 0
  # The same trust rule as the review scripts (scripts/agent-review-lib.sh), narrowed to the Actions
  # bot: only a PR this workflow opened from this repository is ever pushed onto.
  # Its base is a non-agent branch, or an earlier round of this same story: stories built before one
  # PR per story (2026-12-18) are chains of PRs, each on the previous round's branch, and a round onto
  # the newest link must update that PR instead of opening yet another one. Another story's agent
  # branch is never accepted.
  if ! pulls="$(gh api "repos/${REPO}/pulls?head=${REPO%%/*}:${BASE}&state=open")" \
    || ! printf '%s' "$pulls" | jq -e 'type == "array"' > /dev/null 2>&1; then
    return 1
  fi
  count="$(printf '%s' "$pulls" | jq 'length')" || return 1
  if [ "$count" = 0 ]; then
    add_note "No open pull request on ${BASE}, so this is not a fix round onto an existing pull request: a new pull request is opened (ready only when the loop's critic approved and the precheck is clean, a draft otherwise)."
    return 0
  fi
  if [ "$count" != 1 ]; then
    add_note "${count} open pull requests are on ${BASE}, so this is not a fix round onto an existing pull request: a new pull request is opened (ready only when the loop's critic approved and the precheck is clean, a draft otherwise)."
    return 0
  fi
  if ! printf '%s' "$pulls" | jq -e --arg repo "$REPO" --arg base "$BASE" --arg issue "$ISSUE" '.[0]
      | (.state // "") == "open"
        and (.head.ref // "") == $base
        and (.head.repo.full_name // "") == $repo
        and (.user.login // "") == "github-actions[bot]"
        and ((.base.ref // "") | test("^[A-Za-z0-9._/-]{1,200}$"))
        and ((.base.ref // "") as $b
          | ($b | startswith("agent/") | not)
            or (($b | test("^agent/" + $issue + "-[0-9]{1,20}$")) and $b != $base))
        and ((.number // "") | tostring | test("^[0-9]{1,9}$"))' > /dev/null 2>&1; then
    add_note "The open pull request on ${BASE} was not opened by this workflow from this repository onto a non-agent base or an earlier round of this story, so this is not a fix round onto an existing pull request: a new pull request is opened (ready only when the loop's critic approved and the precheck is clean, a draft otherwise)."
    return 0
  fi
  fix_pr="$(printf '%s' "$pulls" | jq -r '.[0].number | tostring')" || return 1
  fix_pr_base="$(printf '%s' "$pulls" | jq -r '.[0].base.ref')" || return 1
  printf '%s' "$pulls" | jq -r '.[0].body // ""' > "$fix_body" || return 1
  fix_round=yes
}

# Whether the tip's tree equals the tree of the commit the agent started from (START_SHA; for a fix
# round that is the branch head the round started from). Falls back to origin/<BASE> when START_SHA is
# empty or not a commit here. A first round (BASE is not this issue's own agent branch) is empty too
# when the tip's tree equals the tree of the current origin/<BASE>: the base gained the identical
# change during the run. For a fix round only the branch head counts (origin/<BASE> is that branch).
# Returns 0 only when both trees are readable and equal; any read failure counts as "not equal", so
# an unreadable tree never withholds a real change. NO_CHANGE_AGAINST says which match it was: "start"
# (the commit the agent started from) or "base" (the current origin/<BASE>), for the note.
NO_CHANGE_AGAINST=""
tree_of() { git rev-parse --verify --quiet "${1}^{tree}" 2> /dev/null; }
no_net_change() { # tip
  local a b ref
  a="$(tree_of "$1")" || return 1
  [ -n "$a" ] || return 1
  ref="${START_SHA:-none}"
  git rev-parse --verify --quiet "${ref}^{commit}" > /dev/null 2>&1 || ref="origin/${BASE}"
  b="$(tree_of "$ref")" || b=""
  if [ -n "$b" ] && [ "$a" = "$b" ]; then NO_CHANGE_AGAINST=start; return 0; fi
  if [[ "$ISSUE" =~ ^[0-9]{1,9}$ ]] && [[ "$BASE" =~ ^agent/${ISSUE}-[0-9]{1,20}$ ]]; then return 1; fi
  b="$(tree_of "origin/${BASE}")" || return 1
  [ -n "$b" ] && [ "$a" = "$b" ] || return 1
  NO_CHANGE_AGAINST=base
}

if [ "${WITHHELD:-false}" = true ]; then
  status=1
  if [ "${WITHHELD_CAUSE:-found}" = found ]; then
    add_note "The key scan found the API key value in the agent output, so the output was withheld and nothing was pushed. Only the usage numbers are shown. Rotate the key."
  else
    add_note "The key scan could not finish, so the output was withheld and nothing was pushed. Only the usage numbers are shown. Check the scan step log; rotate the key unless the log shows the scan itself failed."
  fi
elif [ "${OUTPUT_MISSING:-false}" = true ]; then
  status=1
  add_note "The agent output was not uploaded (the key scan did not finish, or the agent job died before it). Nothing was pushed. See the run log."
elif [ "${SMOKE:-false}" = true ]; then
  add_note "Smoke run: nothing was pushed and no pull request was opened."
elif [ -n "${BUNDLE:-}" ] && [ -s "$BUNDLE" ]; then
  # The attribution lines come from the one script the workflow also uses (#1399). If they cannot be
  # built (a bad model id), nothing is checked as good and nothing is pushed.
  if ! expected_trailer="$("$here/agent-build-trailer.sh" commit "${PROVIDER:-anthropic}" "$MODEL")" \
    || ! model_line="$("$here/agent-build-trailer.sh" footer "${PROVIDER:-anthropic}" "$MODEL")"; then
    status=1
    add_note "The commit trailer could not be built from the provider and model, so nothing was pushed. See the run log."
  elif ! tip="$(EXPECTED_PROVIDER="${PROVIDER:-anthropic}" EXPECTED_TRAILER="$expected_trailer" "$here/agent-build-check.sh" "$BUNDLE" "origin/${BASE}" "$ISSUE" "$RUN_ID" "${START_SHA:-none}")"; then
    status=1
    add_note "The bundle was refused by the publish check, so nothing was pushed. See the run log."
  elif no_net_change "$tip"; then
    # The agent's commits add up to nothing against the commit it started from (the work was already on
    # the base, or an empty commit): there is nothing to review. Nothing is pushed, no pull request is
    # opened, no workflow is dispatched. The run ends like the "no commits" case: status stays 0 when
    # the agent exited 0 (a red run would read as a failure; a green one is not a delivered story, and
    # the usage comment below says so in plain words).
    if [ "$NO_CHANGE_AGAINST" = base ]; then
      add_note "The run ended with no file changes to publish: the agent's commits leave the same files as the current ${BASE} already has (the base gained the identical change during the run), so nothing was published (no branch pushed, no pull request opened, no workflow dispatched)."
    else
      add_note "The run ended with no file changes: the agent's commits leave the same files as the commit it started from, so nothing was published (no branch pushed, no pull request opened, no workflow dispatched). The work may already be on the base."
    fi
  elif ! decide_round; then
    status=1
    add_note "The open pull request on ${BASE} could not be read, so nothing was pushed (a fix round never falls back to opening a second pull request). Dispatch the round again."
  else
    # A fix round moves the story's own branch; a first round pushes a new one.
    [ "$fix_round" = no ] || branch="$BASE"
    # The only push: one explicit refspec, to the one computed branch name. Never forced, so a fix
    # round's branch that moved since the build started rejects it.
    if git push origin "${tip}:refs/heads/${branch}"; then
      {
        if [ -s "${SUMMARY:-/nonexistent}" ]; then
          # Cut to a safe size; the summary's own footer is dropped and re-added once at the end.
          # A Model: line of the agent's own is dropped too: publish adds the real one below the footer.
          head -c 50000 "$SUMMARY" | iconv -c -f UTF-8 -t UTF-8 | grep -vxF "$footer" | grep -v '^Model: ' | sed "s/@/@${zwsp}/g" || true
        else
          echo "The agent wrote no summary."
        fi
        echo
        if [ "${PR_READY:-false}" = true ]; then
          echo "Refs #${ISSUE}. Built by the agent-build workflow, run ${RUN_ID}. The in-job critic approved it, but that verdict is advisory and nothing here is merged by itself. It is ready for the independent review only when the precheck is clean."
        else
          echo "Refs #${ISSUE}. Built by the agent-build workflow, run ${RUN_ID}. A draft: review it, nothing here is merged by itself."
        fi
        if [ -s "${LOOP_NOTES:-/nonexistent}" ]; then
          echo
          echo "In-job critic notes (data from a model, advisory only):"
          head -c 20000 "$LOOP_NOTES" | iconv -c -f UTF-8 -t UTF-8 | sed "s/@/@${zwsp}/g" || true
        fi
        echo
        echo "$footer"
        echo "$model_line"
      } > "$body"
      # The precheck (#1416) on the pushed head, recorded as the agent-precheck commit status. Only a
      # clean run is success: hits and any error are failure, and neither blocks the push. A fix
      # round checks the whole pull request: against the pull request's own base (the merge check
      # and the removed tests then cover every round, not only this one), with the existing body
      # followed by this round's summary (the one posted on the pull request), so a test this round
      # removes and names in its summary counts as named.
      pc_body="$body"
      pc_base="origin/${BASE}"
      if [ "$fix_round" = yes ]; then
        pc_body="$fix_body.both"
        { cat "$fix_body"; echo; cat "$body"; } > "$pc_body"
        if git rev-parse --verify --quiet "origin/${fix_pr_base}^{commit}" > /dev/null; then pc_base="origin/${fix_pr_base}"; fi
      fi
      # Check 7 of a round based on an earlier agent round merges into feat, where the merge gate lands the story; any other base never inherits PRECHECK_MERGE_BASE.
      # Decided outside the command substitution: bash 3.2 (macOS, where Script tests run) reads a
      # case pattern's ")" inside "$( )" as the end of the substitution.
      pc_merge_base=""
      if [[ "$pc_base" == origin/agent/* ]]; then pc_merge_base=origin/feat/audit-report-export; fi
      pc_out="$(if [ -n "$pc_merge_base" ]; then export PRECHECK_MERGE_BASE="$pc_merge_base"; else unset PRECHECK_MERGE_BASE; fi; "${PRECHECK:-$here/agent-build-precheck.sh}" "$pc_base" "$tip" "$pc_body" 2>&1)"; pc_rc=$?
      rm -f "$fix_body.both"
      if [ "$pc_rc" -eq 0 ]; then
        pc_state=success; pc_desc="No mechanical slips found."
      elif [ "$pc_rc" -eq 3 ]; then
        # Prose and proof format only: warnings, not blocking (owner, 2026-12-18). Listed in the note.
        pc_state=success; pc_desc="$(printf '%s\n' "$pc_out" | grep -c '^check ') warnings, not blocking (prose or proof format)"
        add_note "agent-precheck warnings (not blocking; fix later as debt):"$'\n'"$(printf '%s\n' "$pc_out" | head -c 4000 | sed "s/@/@${zwsp}/g")"
      elif [ "$pc_rc" -eq 1 ]; then
        pc_state=failure; pc_desc="$(printf '%s\n' "$pc_out" | grep -c '^check ') hits, first: $(printf '%s\n' "$pc_out" | head -n 1)"
      else
        pc_state=failure; pc_desc="The precheck could not run (exit ${pc_rc}): $(printf '%s\n' "$pc_out" | head -n 1)"
      fi
      pc_desc="$(printf '%s' "$pc_desc" | iconv -c -f UTF-8 -t UTF-8 | tr '\n' ' ' | cut -c1-130)"
      if ! gh api "repos/${REPO}/statuses/${tip}" -f "state=${pc_state}" -f "context=agent-precheck" -f "description=${pc_desc}" > /dev/null; then
        add_note "The agent-precheck status could not be recorded on ${tip}."
      fi
      [ "$pc_state" = success ] || add_note "agent-precheck failed. Hits:"$'\n'"$(printf '%s\n' "$pc_out" | head -c 4000 | sed "s/@/@${zwsp}/g")"
      pr_number=""
      # A new pull request opens as a draft unless the in-job critic approved a green pass (PR_READY)
      # and the precheck found nothing. A fix round opens none.
      draft_flag="--draft"
      if [ "${PR_READY:-false}" = true ] && [ "$pc_state" = success ] && [ "$pc_rc" -eq 0 ]; then draft_flag=""; fi
      if [ "$fix_round" = yes ]; then
        # One PR per story: the round's commits are on the existing PR's branch. Its comment names the
        # run and the new head, then carries the round's summary (agent text only through the file).
        {
          echo "Fix round: the agent-build workflow, run ${RUN_ID}, pushed new commits onto \`${branch}\`. The new head is ${tip}."
          echo
          cat "$body"
        } > "$fix_comment"
        if gh pr comment "$fix_pr" --repo "$REPO" --body-file "$fix_comment" > /dev/null; then
          add_note "Fix round: ${branch} now ends at ${tip}, on pull request ${fix_pr} (${GITHUB_SERVER_URL:-https://github.com}/${REPO}/pull/${fix_pr}). No new pull request was opened."
        else
          status=1
          add_note "Fix round: ${branch} now ends at ${tip}, on pull request ${fix_pr}, but the comment on that pull request could not be posted."
        fi
        pr_number="$fix_pr"
      elif pr_url="$(gh pr create --repo "$REPO" ${draft_flag:+"$draft_flag"} --base "$BASE" --head "$branch" \
        --title "Agent build for issue #${ISSUE}" --body-file "$body")"; then
        pr_state="Draft"; [ -n "$draft_flag" ] || pr_state="Ready"
        add_note "${pr_state} pull request: ${pr_url}"
        pr_number="${pr_url##*/}"
      else
        status=1
        add_note "The branch ${branch} was pushed but the pull request could not be opened. Open it by hand from that branch."
      fi
      if [ -n "$pr_number" ]; then
        # A PR opened with GITHUB_TOKEN starts no push or pull_request run that needs no approval
        # (its pull_request runs wait for one), but a workflow_dispatch made with that token does
        # run. Each workflow is dispatched on the agent branch and must carry workflow_dispatch in
        # the base branch's copy. The PR exists already, so a failed dispatch warns and never fails
        # the run.
        #
        # ci.yml is dispatched with scope=light (#1448): an agent round gets the light set (the
        # changed crates and what reaches them) and the review gate accepts a green light run on
        # an agent head. A base whose ci.yml has no such input refuses that dispatch; the full
        # suite is dispatched instead and the step summary says so.
        # ui-checks.yml is not dispatched here (owner, 2026-12-18): the click-throughs take about 80
        # machine-minutes, so they run once per head after the DeepSeek pre-review approves it, not on
        # every round. The paid review still requires them green (scripts/agent-review-gate.sh), and the
        # gate runs the full UI suite before anything reaches feat.
        for wf in ci.yml script-tests.yml; do
          started=no
          if [ "$wf" = ci.yml ]; then
            if gh workflow run "$wf" --repo "$REPO" --ref "$branch" -f scope=light; then
              add_note "${wf} was dispatched on ${branch} as the light set (scope=light)."
              started=yes
            else
              echo "ci.yml refused scope=light on ${branch}; dispatching the full suite."
              [ -z "${GITHUB_STEP_SUMMARY:-}" ] || echo "ci.yml refused scope=light on \`${branch}\` (the base has no such input), so the full suite was dispatched." >> "$GITHUB_STEP_SUMMARY"
              if gh workflow run "$wf" --repo "$REPO" --ref "$branch"; then
                add_note "${wf} was dispatched on ${branch} as the full suite (the base's ci.yml refused scope=light)."
                started=yes
              fi
            fi
          elif gh workflow run "$wf" --repo "$REPO" --ref "$branch"; then
            add_note "${wf} was dispatched on ${branch}."
            started=yes
          fi
          if [ "$started" = no ]; then
            echo "::warning::${wf} could not be started on ${branch}; start it by hand from the Actions tab."
            add_note "${wf} could not be started on ${branch}. Start it by hand from the Actions tab."
            [ -z "${GITHUB_STEP_SUMMARY:-}" ] || echo "${wf} could not be started on \`${branch}\`." >> "$GITHUB_STEP_SUMMARY"
          fi
        done
        # Red first (#1395) runs from a trusted integration branch, never the agent branch and never
        # the build's base input (a round build's base is the previous agent branch, whose copy of
        # red-first.py would grade its own PR). A fixed rule picks it: main when the PR's base is
        # main, feat/audit-report-export otherwise (in a fix round the PR's base is the existing
        # PR's, never BASE). It takes the PR number and the head sha just pushed. That branch's copy
        # must carry workflow_dispatch; a failed dispatch warns and never fails the run.
        pr_base="$BASE"
        [ "$fix_round" = no ] || pr_base="$fix_pr_base"
        if [ "$pr_base" = main ]; then grader_ref=main; else grader_ref=feat/audit-report-export; fi
        if gh workflow run red-first.yml --repo "$REPO" --ref "$grader_ref" -f "pr=${pr_number}" -f "head=${tip}"; then
          add_note "red-first.yml was dispatched on ${grader_ref} for PR ${pr_number}."
        else
          echo "::warning::red-first.yml could not be started on ${grader_ref}; start it by hand from the Actions tab."
          add_note "red-first.yml could not be started on ${grader_ref}. Start it by hand from the Actions tab."
          [ -z "${GITHUB_STEP_SUMMARY:-}" ] || echo "red-first.yml could not be started on \`${grader_ref}\`." >> "$GITHUB_STEP_SUMMARY"
        fi
      fi
    else
      status=1
      if [ "$fix_round" = yes ]; then
        add_note "The fast-forward push onto ${branch} was rejected: the branch moved since the build started, so nothing was pushed and pull request ${fix_pr} was left as it was. Dispatch the fix round again on the new head."
      else
        add_note "The push of ${branch} was rejected, so nothing was published (a re-run of the same run id? dispatch again instead)."
      fi
    fi
  fi
else
  add_note "The agent made no commits, so there is no work and no pull request."
fi
if [ "$agent_exit" -ne 0 ]; then
  status=1
  if [ "$agent_exit" -eq 999 ]; then
    add_note "The agent process ended with an unknown exit code (none was recorded). See the run log."
  else
    add_note "The agent process ended with exit code ${agent_exit} (124 is the step time limit). Its stderr is in the agent-out artifact."
  fi
fi

{
  "$here/agent-build-report.sh" "$RESULT_JSON" "$MODEL" "${PROVIDER:-anthropic}"
  echo
  printf '%s' "$notes"
  echo
  echo "Run: ${GITHUB_SERVER_URL:-https://github.com}/${REPO}/actions/runs/${RUN_ID}"
} > "$report"
if ! gh issue comment "$ISSUE" --repo "$REPO" --body-file "$report"; then
  echo "agent-build-publish: the usage comment could not be posted" >&2
  status=1
fi

exit "$status"
