#!/usr/bin/env bash
# Wait for the cloud gate runs of one commit and pass only when they all prove green.
#
#   scripts/gate-wait.sh <sha>
#
# Finds the newest run of each configured workflow for the full 40-hex SHA. The workflow list
# is the GATE_WAIT_WORKFLOWS setting and defaults to the workflows on feat today: ci.yml,
# ui-checks.yml and script-tests.yml. There is no mac-checks.yml yet; the story that adds a Mac
# workflow adds it to the list. It waits with a cap (GATE_WAIT_CAP_SECS, default 5400) and polls
# every GATE_WAIT_POLL_SECS (default 60). A run that is completed with a conclusion other than
# success fails the wait at once. A missing or pending run is waited for and the cap ends the
# wait red. The UI run passes only when ui_run_proves accepts it: its job shape proves the
# Click-throughs ran and the blocking Visual check ran when NEED_VISUAL is 1.
#
# The wait functions follow the gate-wait spec in issue #1259 (ui_find_run, ui_find_ui_run,
# ui_wait_both and ui_run_proves). scripts/ui_mode_lib.sh stays as it is while the Mac gate
# still uses it. gh is the only network tool; set REPO to owner/name or let gh read it from the
# checkout. Tested by scripts/test-gate-wait.sh. Kept to bash 3.2.

set -u

# Workflow files waited for by the command line. The list is a setting.
GATE_WAIT_WORKFLOWS="${GATE_WAIT_WORKFLOWS:-ci.yml ui-checks.yml script-tests.yml}"
GATE_WAIT_CAP_SECS="${GATE_WAIT_CAP_SECS:-5400}"
GATE_WAIT_POLL_SECS="${GATE_WAIT_POLL_SECS:-60}"
GATE_WAIT_NEED_VISUAL="${GATE_WAIT_NEED_VISUAL:-1}"

# Names used by the UI run proof. Change these when the workflow or its jobs change.
UI_WORKFLOW_FILE="ui-checks.yml"
UI_WORKFLOW_NAME="UI checks (Linux)"
SUMMARY_JOB_PREFIX="UI checks in the test container"
CLICK_JOB_PREFIX="Click-throughs"
CLICK_STEP_NAME="Click-throughs"
VISUAL_JOB_PREFIX="Visual check"
VISUAL_WORD="visual"
VISUAL_STEP_NAME="Visual check"
VERIFY_JOB_NAME="Every UI test and visual state ran once"
VERIFY_STEP_NAME="Every test ran exactly once"
SHARD_STAGE_STEP_NAME="Every stage passed"
REAPPROVE_JOB_NAME="Re-approve the visual baselines in the test container"
BUILD_VISUAL_JOB_NAME="Build the visual test"

# ---- The four wait functions from the #1259 spec ----

ui_find_run() { # WORKFLOW BRANCH SHA [JQ_CONDITION]
  local workflow="$1" branch="$2" sha="$3" condition="${4:-}" filter
  filter=".[] | select(.headSha == \"${sha}\""
  if [ -n "$condition" ]; then
    filter="${filter} and (${condition})"
  fi
  filter="${filter}) | .databaseId"
  gh run list --branch "$branch" --workflow "$workflow" --limit 30 \
    --json databaseId,headSha,event,createdAt --jq "$filter" 2>/dev/null | head -n 1
}

ui_find_ui_run() { # BRANCH SHA SINCE
  local branch="$1" sha="$2" since="$3"
  ui_find_run "$UI_WORKFLOW_FILE" "$branch" "$sha" \
    ".event == \"workflow_dispatch\" and .createdAt >= \"${since}\""
}

_ui_run_conclusion() { # RUN_ID; prints the conclusion when completed, else nothing
  local id="$1" line
  line="$(gh run view "$id" --json status,conclusion \
    --jq '(.status // "") + " " + (.conclusion // "")' 2>/dev/null)" || return 0
  case "$line" in
    "completed "*)
      line="${line#completed }"
      if [ -n "$line" ]; then
        printf '%s' "$line"
      fi
      ;;
  esac
  return 0
}

ui_wait_both() { # CI_RUN UI_RUN START_SECONDS CAP_MIN NEED_UI [EXTRA_MIN]
  local ci_run="$1" ui_run="$2" start="$3" cap_min="$4" need_ui="$5" extra="${6:-}"
  local value ci_done_at=""
  CONC=""
  UI_CONC=""
  while [ $((SECONDS - start)) -lt $((cap_min * 60)) ]; do
    if [ -z "$CONC" ]; then
      value="$(_ui_run_conclusion "$ci_run")"
      if [ -n "$value" ]; then
        CONC="$value"
        ci_done_at="$SECONDS"
      fi
    fi
    if [ "$need_ui" = 1 ] && [ -n "$ui_run" ] && [ -z "$UI_CONC" ]; then
      value="$(_ui_run_conclusion "$ui_run")"
      if [ -n "$value" ]; then
        UI_CONC="$value"
      fi
    fi
    if [ -n "$CONC" ]; then
      if [ "$CONC" != success ]; then
        return 0
      fi
      if [ "$need_ui" != 1 ] || [ -z "$ui_run" ] || [ -n "$UI_CONC" ]; then
        return 0
      fi
      if [ -n "$extra" ] && [ $((SECONDS - ci_done_at)) -ge $((extra * 60)) ]; then
        return 0
      fi
    fi
    sleep "${UI_POLL_SLEEP:-60}"
  done
  return 0
}

ui_run_proves() { # RUN [NEED_VISUAL, default 1]
  local run_id="$1" need_visual="${2:-1}" data rc
  data="$(gh run view "$run_id" --json jobs --jq '
    (.jobs // [])[] |
    ("JOB\t" + (.name // "") + "\t" + (.conclusion // "")),
    ((.steps // [])[] | "STEP\t" + (.name // "") + "\t" + (.conclusion // ""))
  ' 2>/dev/null)" || data=""
  printf '%s\n' "$data" | awk -F '\t' \
    -v summary_prefix="$SUMMARY_JOB_PREFIX" \
    -v click_job_prefix="$CLICK_JOB_PREFIX" \
    -v click_step="$CLICK_STEP_NAME" \
    -v visual_job_prefix="$VISUAL_JOB_PREFIX" \
    -v visual_word="$VISUAL_WORD" \
    -v visual_step="$VISUAL_STEP_NAME" \
    -v verify_job="$VERIFY_JOB_NAME" \
    -v verify_step="$VERIFY_STEP_NAME" \
    -v stage_step="$SHARD_STAGE_STEP_NAME" \
    -v reapprove_job="$REAPPROVE_JOB_NAME" \
    -v build_visual_job="$BUILD_VISUAL_JOB_NAME" \
    -v need_visual="$need_visual" '
    function is_shard(name, prefix,   base, rest) {
      base = prefix " (shard "
      if (index(name, base) != 1) return 0
      rest = substr(name, length(base) + 1)
      return rest ~ /^[0-9]+\)$/
    }
    function ok(j, step_name,   key) {
      if (jconc[j] != "success") return 0
      key = j SUBSEP step_name
      if (!(key in scount)) return 0
      if (key in sbad) return 0
      return 1
    }
    {
      if ($1 == "JOB") {
        j++
        jname[j] = $2
        jconc[j] = $3
      } else if ($1 == "STEP") {
        if (j == 0) next
        key = j SUBSEP $2
        scount[key]++
        if ($3 != "success") sbad[key] = 1
      }
    }
    END {
      summary_count = 0
      summary_idx = 0
      click_count = 0
      visual_count = 0
      verify_count = 0
      verify_idx = 0
      other_visual_count = 0
      not_green = 0
      for (i = 1; i <= j; i++) {
        name = jname[i]
        conc = jconc[i]
        is_summary = (index(name, summary_prefix) == 1)
        is_click = is_shard(name, click_job_prefix)
        is_visual = is_shard(name, visual_job_prefix)
        is_verify = (name == verify_job)
        is_reapprove = (name == reapprove_job)
        is_build_visual = (name == build_visual_job)
        if (is_summary) {
          summary_count++
          summary_idx = i
        }
        if (is_click) {
          click_count++
          click_idx[click_count] = i
        }
        if (is_visual) {
          visual_count++
          visual_idx[visual_count] = i
        }
        if (is_verify) {
          verify_count++
          verify_idx = i
        }
        if (conc != "success") {
          if (!(is_reapprove && conc == "skipped")) not_green = 1
        }
        if (!is_visual && !is_summary && !is_verify && !is_reapprove && !is_build_visual &&
            (index(name, visual_job_prefix) == 1 || index(tolower(name), tolower(visual_word)) > 0)) {
          other_visual_count++
        }
      }
      if (summary_count != 1 || not_green) exit 10
      if (click_count == 0) {
        click_ok = ok(summary_idx, click_step)
        visual_ok = ok(summary_idx, visual_step)
      } else {
        if (visual_count > 0 && other_visual_count > 0) exit 10
        if (!ok(summary_idx, stage_step) || verify_count != 1 || !ok(verify_idx, verify_step)) exit 10
        click_ok = 1
        for (i = 1; i <= click_count; i++) {
          if (!ok(click_idx[i], click_step)) click_ok = 0
        }
        visual_ok = (visual_count > 0)
        for (i = 1; i <= visual_count; i++) {
          if (!ok(visual_idx[i], visual_step)) visual_ok = 0
        }
      }
      if (!click_ok) exit 11
      if (need_visual == 1 && !visual_ok) exit 12
      exit 0
    }
  '
  rc=$?
  case "$rc" in
    0) return 0 ;;
    11)
      echo "UI run ${run_id}: the Click-throughs are not all success" >&2
      return 1
      ;;
    12)
      echo "UI run ${run_id}: the Visual check is not success or not blocking" >&2
      return 1
      ;;
    *)
      echo "UI run ${run_id} did not prove its checks job" >&2
      return 1
      ;;
  esac
}

# ---- Command line wait ----

usage() {
  echo "usage: $0 <sha>" >&2
  exit 2
}
refuse() {
  echo "gate-wait: $1" >&2
  exit 2
}
fail() {
  echo "gate-wait: $1" >&2
  exit 1
}

_gate_find_run() { # WORKFLOW SHA; prints the newest run as id, status and conclusion
  local wf="$1" sha="$2" filter out
  filter=".[] | select(.headSha == \"${sha}\") | [(.databaseId // \"\"), (.status // \"\"), (.conclusion // \"\")] | @tsv"
  out="$(gh run list --workflow "$wf" --limit 30 \
    --json databaseId,headSha,event,createdAt,status,conclusion --jq "$filter" 2>/dev/null)" || return 1
  printf '%s\n' "$out" | head -n 1
}

main() {
  [ "$#" -eq 1 ] || usage
  local sha="$1"
  if [ "${#sha}" -ne 40 ]; then
    refuse "SHA '${sha}' is not a 40-character lowercase hex commit"
  fi
  case "$sha" in
    *[!0-9a-f]*) refuse "SHA '${sha}' is not a 40-character lowercase hex commit" ;;
  esac

  local cap_raw="$GATE_WAIT_CAP_SECS" poll_raw="$GATE_WAIT_POLL_SECS"
  case "$cap_raw" in
    '' | *[!0-9]*) refuse "GATE_WAIT_CAP_SECS must be a whole number of seconds, not '${cap_raw}'" ;;
  esac
  case "$poll_raw" in
    '' | *[!0-9]*) refuse "GATE_WAIT_POLL_SECS must be a whole number of seconds, not '${poll_raw}'" ;;
  esac
  local cap_secs=$((10#$cap_raw)) poll_secs=$((10#$poll_raw))

  local workflows="$GATE_WAIT_WORKFLOWS" wf has_ui=0
  for wf in $workflows; do
    case "$wf" in
      */*) refuse "GATE_WAIT_WORKFLOWS names a workflow file with a path: '${wf}'" ;;
    esac
    if [ "$wf" = "$UI_WORKFLOW_FILE" ]; then
      has_ui=1
    fi
  done
  if [ "$has_ui" -ne 1 ]; then
    refuse "GATE_WAIT_WORKFLOWS must include the UI workflow ${UI_WORKFLOW_FILE}"
  fi
  case "$GATE_WAIT_NEED_VISUAL" in
    0 | 1) ;;
    *) refuse "GATE_WAIT_NEED_VISUAL must be 0 or 1, not '${GATE_WAIT_NEED_VISUAL}'" ;;
  esac

  local repo="${REPO:-}"
  if [ -z "$repo" ]; then
    repo="$(gh repo view --json nameWithOwner --jq '.nameWithOwner' 2> /dev/null)" \
      || fail "could not read the repository from gh; set REPO to owner/name"
    [ -n "$repo" ] || fail "could not read the repository from gh; set REPO to owner/name"
  fi

  local tmp start_sec now
  tmp="$(mktemp -d "${TMPDIR:-/tmp}/gate-wait.XXXXXX")" || fail "cannot make a temp folder"
  trap 'rm -rf "$tmp"' EXIT
  start_sec="$SECONDS"

  while :; do
    local pending="" red="" ui_id="" line id st cc
    for wf in $workflows; do
      if ! line="$(_gate_find_run "$wf" "$sha")"; then
        fail "could not read the workflow runs for ${sha} through gh"
      fi
      if [ -z "$line" ]; then
        pending="${pending}${wf} (no run) "
        continue
      fi
      IFS=$'\t' read -r id st cc <<READ_END
$line
READ_END
      if [ -z "$id" ]; then
        pending="${pending}${wf} (no run) "
        continue
      fi
      if [ "$st" != completed ]; then
        pending="${pending}${wf} (run ${id} ${st:-pending}) "
        continue
      fi
      if [ "$cc" != success ]; then
        red="${red}${wf} run ${id} ${cc:-unknown}; "
        continue
      fi
      if [ "$wf" = "$UI_WORKFLOW_FILE" ]; then
        ui_id="$id"
      fi
    done

    if [ -n "$red" ]; then
      fail "red: ${red}for ${sha}"
    fi
    if [ -z "$pending" ]; then
      if [ -z "$ui_id" ]; then
        fail "no ${UI_WORKFLOW_FILE} run found for ${sha}"
      fi
      if ! ui_run_proves "$ui_id" "$GATE_WAIT_NEED_VISUAL"; then
        fail "UI run ${ui_id} has no proof that its checks ran for ${sha}"
      fi
      echo "gate-wait: pass: ${workflows} are green for ${sha} and the ${UI_WORKFLOW_NAME} run ${ui_id} proves its checks ran"
      exit 0
    fi

    now="$SECONDS"
    if [ $((now - start_sec)) -ge "$cap_secs" ]; then
      fail "wait cap of ${cap_secs}s reached for ${sha}; not green: ${pending}"
    fi
    sleep "$poll_secs"
  done
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
  main "$@"
fi
