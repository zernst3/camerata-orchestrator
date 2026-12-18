#!/usr/bin/env bash
# Publishes an agent run: checks the bundle, pushes ONLY agent/<issue>-<run>, opens a DRAFT pull
# request against BASE, then comments the usage on the issue. Runs in the publish job, which has
# the write token and never runs agent code.
#
# Environment: REPO ISSUE RUN_ID BASE MODEL START_SHA RESULT_JSON, and optionally PROVIDER
# (anthropic or openrouter; with openrouter MODEL is the deepseek/ slug), BUNDLE, SUMMARY,
# AGENT_EXIT (claude's exit code; default 0), SMOKE (true: a smoke run, usage comment only),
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
trap 'rm -f "$report" "$body"' EXIT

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
  elif tip="$(EXPECTED_PROVIDER="${PROVIDER:-anthropic}" EXPECTED_TRAILER="$expected_trailer" "$here/agent-build-check.sh" "$BUNDLE" "origin/${BASE}" "$ISSUE" "$RUN_ID" "${START_SHA:-none}")"; then
    # The only push: one explicit refspec, to the one computed branch name.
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
        echo "Refs #${ISSUE}. Built by the agent-build workflow, run ${RUN_ID}. A draft: review it, nothing here is merged by itself."
        echo
        echo "$footer"
        echo "$model_line"
      } > "$body"
      # The precheck (#1416) on the pushed head, recorded as the agent-precheck commit status. Only a
      # clean run is success: hits and any error are failure, and neither blocks the push.
      pc_out="$("${PRECHECK:-$here/agent-build-precheck.sh}" "origin/${BASE}" "$tip" "$body" 2>&1)"; pc_rc=$?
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
      if pr_url="$(gh pr create --repo "$REPO" --draft --base "$BASE" --head "$branch" \
        --title "Agent build for issue #${ISSUE}" --body-file "$body")"; then
        add_note "Draft pull request: ${pr_url}"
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
        # main, feat/audit-report-export otherwise. It takes the PR number and the head sha just
        # pushed. That branch's copy must carry workflow_dispatch; a failed dispatch warns and
        # never fails the run.
        if [ "$BASE" = main ]; then grader_ref=main; else grader_ref=feat/audit-report-export; fi
        pr_number="${pr_url##*/}"
        if gh workflow run red-first.yml --repo "$REPO" --ref "$grader_ref" -f "pr=${pr_number}" -f "head=${tip}"; then
          add_note "red-first.yml was dispatched on ${grader_ref} for PR ${pr_number}."
        else
          echo "::warning::red-first.yml could not be started on ${grader_ref}; start it by hand from the Actions tab."
          add_note "red-first.yml could not be started on ${grader_ref}. Start it by hand from the Actions tab."
          [ -z "${GITHUB_STEP_SUMMARY:-}" ] || echo "red-first.yml could not be started on \`${grader_ref}\`." >> "$GITHUB_STEP_SUMMARY"
        fi
      else
        status=1
        add_note "The branch ${branch} was pushed but the pull request could not be opened. Open it by hand from that branch."
      fi
    else
      status=1
      add_note "The push of ${branch} was rejected, so nothing was published (a re-run of the same run id? dispatch again instead)."
    fi
  else
    status=1
    add_note "The bundle was refused by the publish check, so nothing was pushed. See the run log."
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
