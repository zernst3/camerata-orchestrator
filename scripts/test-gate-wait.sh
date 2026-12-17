#!/usr/bin/env bash
# Shell test for scripts/gate-wait.sh. A stub gh on PATH serves JSON fixtures and applies the
# script's own --jq expression with jq, so the filters are exercised. Follows the gate-wait spec
# in issue #1259 and covers its 47 numbered scenarios (scenario 46 has 18 assertions) and adds the
# command line wait checks: the newest UI run on the passing poll must prove its checks, a
# missing proof fails and the wait cap ends red. Also checks the workflow setting, the exit
# codes and the gh failure paths.
#
#   scripts/test-gate-wait.sh [script]
#
# Leaves nothing behind. Kept to bash 3.2 (macOS).
set -u
SCRIPT="${1:-$(cd "$(dirname "$0")" && pwd)/gate-wait.sh}"
T="$(mktemp -d "${TMPDIR:-/tmp}/gate-wait-test.XXXXXX")"
trap 'rm -rf "$T"' EXIT
failures=0
scenario=""
test_fail() {
  echo "FAIL [$scenario]: $1" >&2
  echo "--- output ---" >&2
  cat "$T/out" >&2 2>/dev/null
  echo "--- stderr ---" >&2
  cat "$T/err" >&2 2>/dev/null
  echo "--------------" >&2
  failures=$((failures + 1))
}

mkdir -p "$T/bin" "$T/runs" "$T/views" "$T/calls" "$T/work"
cat > "$T/bin/gh" <<'STUB'
#!/usr/bin/env bash
{ printf 'gh'; for a in "$@"; do printf ' [%s]' "$a"; done; echo; } >> "$STUB_GH_LOG"
cmd="$1"
shift
case "$cmd" in
  repo)
    jq_expr=""
    while [ "$#" -gt 0 ]; do
      case "$1" in
        --jq) jq_expr="$2"; shift 2 ;;
        *) shift ;;
      esac
    done
    if [ -n "$jq_expr" ]; then
      printf '%s\n' '{"nameWithOwner":"o/r"}' | jq -r "$jq_expr"
    else
      printf '%s\n' '{"nameWithOwner":"o/r"}'
    fi ;;
  run)
    sub="$1"
    shift
    case "$sub" in
      list)
        workflow=""
        jq_expr=""
        while [ "$#" -gt 0 ]; do
          case "$1" in
            --workflow) workflow="$2"; shift 2 ;;
            --jq) jq_expr="$2"; shift 2 ;;
            --branch|--limit|--json) shift 2 ;;
            *) echo "stub gh: unexpected run list arg: $1" >&2; exit 9 ;;
          esac
        done
        [ -z "${STUB_FAIL_RUNS:-}" ] || { echo "stub gh: run list failed" >&2; exit 1; }
        clean="$(printf '%s' "$workflow" | tr '/ ' '__')"
        counter="$STUB_CALLS_DIR/${clean}.n"
        n=0
        [ -f "$counter" ] && n="$(cat "$counter")"
        n=$((n + 1))
        printf '%s\n' "$n" > "$counter"
        fixture="$STUB_RUNS_DIR/${clean}.${n}.json"
        [ -f "$fixture" ] || fixture="$STUB_RUNS_DIR/${clean}.json"
        [ -f "$fixture" ] || { echo "stub gh: no run list fixture for $workflow" >&2; exit 1; }
        if [ -n "$jq_expr" ]; then
          jq -r "$jq_expr" "$fixture"
        else
          cat "$fixture"
        fi ;;
      view)
        id=""
        jq_expr=""
        while [ "$#" -gt 0 ]; do
          case "$1" in
            --json) shift 2 ;;
            --jq) jq_expr="$2"; shift 2 ;;
            -*) shift ;;
            *) id="$1"; shift ;;
          esac
        done
        [ -z "${STUB_FAIL_VIEW:-}" ] || { echo "stub gh: run view failed" >&2; exit 1; }
        fixture="$STUB_VIEW_DIR/$id.json"
        [ -f "$fixture" ] || { echo "stub gh: no view fixture for run $id" >&2; exit 1; }
        if [ -n "$jq_expr" ]; then
          jq -r "$jq_expr" "$fixture"
        else
          cat "$fixture"
        fi ;;
      *)
        echo "stub gh: unexpected run subcommand $sub" >&2
        exit 9 ;;
    esac ;;
  *)
    echo "stub gh: unexpected command: $cmd $*" >&2
    exit 9 ;;
esac
STUB
chmod +x "$T/bin/gh"
export PATH="$T/bin:$PATH"
export STUB_RUNS_DIR="$T/runs"
export STUB_VIEW_DIR="$T/views"
export STUB_CALLS_DIR="$T/calls"
export STUB_GH_LOG="$T/gh.log"
: > "$STUB_GH_LOG"

DEFAULT_WORKFLOWS="ci.yml ui-checks.yml script-tests.yml"
SHA="0123456789abcdef0123456789abcdef01234567"
OTHER_SHA="fedcba9876543210fedcba9876543210fedcba98"

reset_all() {
  rm -rf "$STUB_RUNS_DIR" "$STUB_VIEW_DIR" "$STUB_CALLS_DIR"
  mkdir -p "$STUB_RUNS_DIR" "$STUB_VIEW_DIR" "$STUB_CALLS_DIR" "$T/work"
  : > "$STUB_GH_LOG"
  unset STUB_FAIL_RUNS STUB_FAIL_VIEW CAP POLL WORKFLOWS
  GATE_WAIT_WORKFLOWS="$DEFAULT_WORKFLOWS"
  GATE_WAIT_CAP_SECS="5400"
  GATE_WAIT_POLL_SECS="60"
  UI_POLL_SLEEP=0
}

if ! . "$SCRIPT"; then
  echo "FAIL: could not source $SCRIPT" >&2
  exit 1
fi

json_list() {
  local out="[]"
  while [ "$#" -ge 1 ]; do
    out="$(jq -cn --argjson a "$out" --argjson j "$1" '$a + [$j]')"
    shift
  done
  printf '%s' "$out"
}

jobj() { # name conclusion [steps json]
  jq -cn --arg n "$1" --arg c "$2" --argjson s "${3:-[]}" \
    '{name: $n, conclusion: $c, steps: $s}'
}

stepsj() { # pairs of step name and conclusion
  local out="[]"
  while [ "$#" -ge 2 ]; do
    out="$(jq -cn --argjson a "$out" --arg n "$1" --arg c "$2" \
      '$a + [{name: $n, conclusion: $c}]')"
    shift 2
  done
  printf '%s' "$out"
}

shape_a_jobs() {
  local steps
  steps="$(stepsj "Click-throughs" success "Visual check (report only)" success)"
  json_list "$(jobj "UI checks in the test container (click-throughs and visual check)" success "$steps")"
}

shape_b_jobs() {
  local steps
  steps="$(stepsj "Click-throughs" success "Visual check" success)"
  json_list \
    "$(jobj "UI checks in the test container (click-throughs and visual check)" success "$steps")" \
    "$(jobj "Re-approve the visual baselines in the test container" skipped '[]')"
}

shape_single_blocking_jobs() {
  local steps
  steps="$(stepsj "Click-throughs" success "Visual check" success)"
  json_list "$(jobj "UI checks in the test container (click-throughs and visual check)" success "$steps")"
}

shape_c_jobs() {
  local jobs="[]" steps i job
  steps="$(stepsj "Every stage passed" success "Upload results" success)"
  job="$(jobj "UI checks in the test container (sharded)" success "$steps")"
  jobs="$(jq -cn --argjson a "$jobs" --argjson j "$job" '$a + [$j]')"
  i=1
  while [ "$i" -le 6 ]; do
    steps="$(stepsj "Click-throughs" success)"
    job="$(jobj "Click-throughs (shard $i)" success "$steps")"
    jobs="$(jq -cn --argjson a "$jobs" --argjson j "$job" '$a + [$j]')"
    i=$((i + 1))
  done
  i=1
  while [ "$i" -le 2 ]; do
    steps="$(stepsj "Visual check (report only)" success)"
    job="$(jobj "Visual check, report only (shard $i)" success "$steps")"
    jobs="$(jq -cn --argjson a "$jobs" --argjson j "$job" '$a + [$j]')"
    i=$((i + 1))
  done
  steps="$(stepsj "Every test ran exactly once" success)"
  job="$(jobj "Every UI test and visual state ran once" success "$steps")"
  jq -cn --argjson a "$jobs" --argjson j "$job" '$a + [$j]'
}

shape_d_jobs() {
  local jobs="[]" steps i job
  steps="$(stepsj "Every stage passed" success "Upload results" success)"
  job="$(jobj "UI checks in the test container (sharded)" success "$steps")"
  jobs="$(jq -cn --argjson a "$jobs" --argjson j "$job" '$a + [$j]')"
  i=1
  while [ "$i" -le 6 ]; do
    steps="$(stepsj "Click-throughs" success)"
    job="$(jobj "Click-throughs (shard $i)" success "$steps")"
    jobs="$(jq -cn --argjson a "$jobs" --argjson j "$job" '$a + [$j]')"
    i=$((i + 1))
  done
  i=1
  while [ "$i" -le 2 ]; do
    steps="$(stepsj "Visual check" success)"
    job="$(jobj "Visual check (shard $i)" success "$steps")"
    jobs="$(jq -cn --argjson a "$jobs" --argjson j "$job" '$a + [$j]')"
    i=$((i + 1))
  done
  steps="$(stepsj "Every test ran exactly once" success)"
  job="$(jobj "Every UI test and visual state ran once" success "$steps")"
  jq -cn --argjson a "$jobs" --argjson j "$job" '$a + [$j]'
}

write_view_jobs() { # run id jobs json
  printf '{"headSha":"%s","status":"completed","conclusion":"success","workflowName":"UI checks (Linux)","event":"workflow_dispatch","headBranch":"feat/audit-report-export","jobs":%s}\n' \
    "$SHA" "$2" > "$STUB_VIEW_DIR/$1.json"
}

write_shape() { # run id shape function
  write_view_jobs "$1" "$("$2")"
}

write_shape_tweak() { # run id shape function jq filter [jq args...]
  local id="$1" shape="$2" filter="$3"
  shift 3
  local jobs
  jobs="$("$shape" | jq -c "$@" "$filter")"
  write_view_jobs "$id" "$jobs"
}

write_status_run() { # run id status conclusion
  local cc_json
  if [ -n "$3" ]; then cc_json="\"$3\""; else cc_json="null"; fi
  printf '{"headSha":"%s","status":"%s","conclusion":%s,"workflowName":"CI","event":"workflow_dispatch","headBranch":"feat/audit-report-export"}\n' \
    "$SHA" "$2" "$cc_json" > "$STUB_VIEW_DIR/$1.json"
}

write_list_file() { # workflow json
  printf '%s\n' "$2" > "$STUB_RUNS_DIR/$1.json"
}

write_list_poll() { # workflow poll json
  printf '%s\n' "$3" > "$STUB_RUNS_DIR/$1.$2.json"
}

run_find_ui() { # branch sha since
  ui_find_ui_run "$1" "$2" "$3" > "$T/out" 2> "$T/err"
  status=$?
}

run_wait_both() {
  CONC="stale"
  UI_CONC="stale"
  ui_wait_both "$@" > "$T/out" 2> "$T/err"
  status=$?
}

run_proves() {
  ui_run_proves "$@" > "$T/out" 2> "$T/err"
  status=$?
}

run_obj() { # databaseId status conclusion [sha]
  local cc_json
  if [ -n "$3" ]; then cc_json="\"$3\""; else cc_json="null"; fi
  jq -cn --argjson id "$1" --arg st "$2" --argjson cc "$cc_json" \
    --arg sha "${4:-$SHA}" \
    '{databaseId: $id, headSha: $sha, event: "workflow_dispatch", createdAt: "2026-12-16T00:00:00Z", status: $st, conclusion: $cc, headBranch: "feat/audit-report-export"}'
}

write_all_green() {
  write_list_file "ci.yml" "$(json_list "$(run_obj 101 completed success)")"
  write_list_file "ui-checks.yml" "$(json_list "$(run_obj 202 completed success)")"
  write_list_file "script-tests.yml" "$(json_list "$(run_obj 303 completed success)")"
}

run_cli() {
  rm -f "$STUB_CALLS_DIR"/*.n
  if [ -n "${WORKFLOWS:-}" ]; then
    ( cd "$T/work" && env REPO=o/r GATE_WAIT_CAP_SECS="${CAP:-30}" GATE_WAIT_POLL_SECS="${POLL:-0}" \
        GATE_WAIT_WORKFLOWS="$WORKFLOWS" "$SCRIPT" "$@" ) > "$T/out" 2>&1
    status=$?
  else
    ( cd "$T/work" && env REPO=o/r GATE_WAIT_CAP_SECS="${CAP:-30}" GATE_WAIT_POLL_SECS="${POLL:-0}" \
        "$SCRIPT" "$@" ) > "$T/out" 2>&1
    status=$?
  fi
}

# ---- Ported scenarios from the #1259 spec: ui_find_run (through ui_find_ui_run) ----

scenario_01_find_by_sha() {
  write_list_file "ui-checks.yml" "$(json_list \
    "$(jq -cn --arg s "$OTHER_SHA" '{databaseId:5,headSha:$s,event:"workflow_dispatch",createdAt:"2026-12-16T10:00:00Z"}')" \
    "$(jq -cn --arg s "$SHA" '{databaseId:9,headSha:$s,event:"workflow_dispatch",createdAt:"2026-12-16T10:00:00Z"}')")"
  run_find_ui "feat/audit-report-export" "$SHA" "2026-12-16T09:00:00Z"
  [ "$status" -eq 0 ] || test_fail "exit $status, want 0"
  [ "$(cat "$T/out")" = "9" ] || test_fail "printed '$(cat "$T/out")', want 9"
}

scenario_02_created_before_since() {
  write_list_file "ui-checks.yml" "$(json_list \
    "$(jq -cn --arg s "$OTHER_SHA" '{databaseId:5,headSha:$s,event:"workflow_dispatch",createdAt:"2026-12-16T10:00:00Z"}')" \
    "$(jq -cn --arg s "$SHA" '{databaseId:9,headSha:$s,event:"workflow_dispatch",createdAt:"2026-12-16T10:00:00Z"}')")"
  run_find_ui "feat/audit-report-export" "$SHA" "2026-12-16T11:00:00Z"
  [ "$status" -eq 0 ] || test_fail "exit $status, want 0"
  [ -z "$(cat "$T/out")" ] || test_fail "printed '$(cat "$T/out")', want nothing"
}

scenario_03_pull_request_event_ignored() {
  write_list_file "ui-checks.yml" "$(json_list \
    "$(jq -cn --arg s "$SHA" '{databaseId:9,headSha:$s,event:"pull_request",createdAt:"2026-12-16T10:00:00Z"}')")"
  run_find_ui "feat/audit-report-export" "$SHA" "2026-12-16T09:00:00Z"
  [ "$status" -eq 0 ] || test_fail "exit $status, want 0"
  [ -z "$(cat "$T/out")" ] || test_fail "printed '$(cat "$T/out")', want nothing"
}

scenario_04_no_list_and_recorded_call() {
  STUB_FAIL_RUNS=1
  export STUB_FAIL_RUNS
  run_find_ui "feat/audit-report-export" "$SHA" "2026-12-16T09:00:00Z"
  [ "$status" -eq 0 ] || test_fail "exit $status, want 0"
  [ -z "$(cat "$T/out")" ] || test_fail "printed '$(cat "$T/out")', want nothing"
  grep -qF '[--branch] [feat/audit-report-export]' "$STUB_GH_LOG" || test_fail "call lacks --branch"
  grep -qF '[--workflow] [ui-checks.yml]' "$STUB_GH_LOG" || test_fail "call lacks --workflow ui-checks.yml"
  grep -qF '[--limit] [30]' "$STUB_GH_LOG" || test_fail "call lacks --limit 30"
}

# ---- Ported scenarios: ui_wait_both ----

scenario_05_wait_both_green_ci_red_ui() {
  write_status_run 101 completed success
  write_status_run 202 completed failure
  run_wait_both 101 202 "$SECONDS" 90 1
  [ "$CONC" = "success" ] || test_fail "CONC='$CONC', want success"
  [ "$UI_CONC" = "failure" ] || test_fail "UI_CONC='$UI_CONC', want failure"
}

scenario_06_wait_both_red_ci_does_not_wait_for_ui() {
  write_status_run 101 completed failure
  write_status_run 202 in_progress ""
  run_wait_both 101 202 "$SECONDS" 90 1
  [ "$CONC" = "failure" ] || test_fail "CONC='$CONC', want failure"
  [ -z "$UI_CONC" ] || test_fail "UI_CONC='$UI_CONC', want empty"
}

scenario_07_wait_both_cap_zero() {
  write_status_run 101 in_progress ""
  write_status_run 202 completed success
  run_wait_both 101 202 "$SECONDS" 0 1
  [ -z "$CONC" ] || test_fail "CONC='$CONC', want empty"
  [ -z "$UI_CONC" ] || test_fail "UI_CONC='$UI_CONC', want empty"
}

scenario_08_wait_both_extra_min_zero() {
  write_status_run 101 completed success
  write_status_run 202 in_progress ""
  run_wait_both 101 202 "$SECONDS" 90 1 0
  [ "$CONC" = "success" ] || test_fail "CONC='$CONC', want success"
  [ -z "$UI_CONC" ] || test_fail "UI_CONC='$UI_CONC', want empty"
}

# ---- Ported scenarios: ui_run_proves ----

scenario_09_single_job_success_needs_visual() {
  write_view_jobs 1 "$(shape_single_blocking_jobs)"
  run_proves 1 1
  [ "$status" -eq 0 ] || test_fail "exit $status, want 0"
}

scenario_10_skipped_summary_fails_job_proof() {
  local steps
  steps="$(stepsj "Click-throughs" success "Visual check" success)"
  write_view_jobs 1 "$(json_list \
    "$(jobj "UI checks in the test container (click-throughs and visual check)" skipped "$steps")" \
    "$(jobj "Re-approve the visual baselines in the test container" success '[]')")"
  run_proves 1 0
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
  grep -qF "did not prove its checks job" "$T/err" || test_fail "stderr lacks the job proof phrase"
}

scenario_11_skipped_click_step_fails_click() {
  local steps
  steps="$(stepsj "Click-throughs" skipped "Visual check" success)"
  write_view_jobs 1 "$(json_list \
    "$(jobj "UI checks in the test container (click-throughs and visual check)" success "$steps")")"
  run_proves 1 0
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
  grep -qF "Click-throughs are not all success" "$T/err" || test_fail "stderr lacks the click phrase"
}

scenario_12_report_only_visual_needs_visual_fails() {
  write_shape 1 shape_a_jobs
  run_proves 1 1
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
}

scenario_13_report_only_visual_without_visual_need_passes() {
  write_shape 1 shape_a_jobs
  run_proves 1 0
  [ "$status" -eq 0 ] || test_fail "exit $status, want 0"
}

scenario_14_skipped_visual_step_fails() {
  local steps
  steps="$(stepsj "Click-throughs" success "Visual check" skipped)"
  write_view_jobs 1 "$(json_list \
    "$(jobj "UI checks in the test container (click-throughs and visual check)" success "$steps")")"
  run_proves 1 1
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
  grep -qF "Visual check is not success or not blocking" "$T/err" || test_fail "stderr lacks the visual phrase"
}

scenario_15_missing_jobs_key_fails() {
  printf '{"headSha":"%s","status":"completed","conclusion":"success"}\n' "$SHA" > "$STUB_VIEW_DIR/1.json"
  run_proves 1 0
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
}

scenario_16_empty_jobs_list_fails() {
  write_view_jobs 1 "[]"
  run_proves 1 0
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
}

scenario_17_run_with_no_data_fails() {
  run_proves 1 0
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
}

scenario_18_shape_a_without_visual_need_passes() {
  write_shape 1 shape_a_jobs
  run_proves 1 0
  [ "$status" -eq 0 ] || test_fail "exit $status, want 0"
}

scenario_19_shape_a_with_visual_need_fails() {
  write_shape 1 shape_a_jobs
  run_proves 1 1
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
}

scenario_20_shape_b_without_visual_need_passes() {
  write_shape 1 shape_b_jobs
  run_proves 1 0
  [ "$status" -eq 0 ] || test_fail "exit $status, want 0"
}

scenario_21_shape_b_with_visual_need_passes() {
  write_shape 1 shape_b_jobs
  run_proves 1 1
  [ "$status" -eq 0 ] || test_fail "exit $status, want 0"
}

scenario_22_shape_c_without_visual_need_passes() {
  write_shape 1 shape_c_jobs
  run_proves 1 0
  [ "$status" -eq 0 ] || test_fail "exit $status, want 0"
}

scenario_23_shape_c_with_visual_need_fails() {
  write_shape 1 shape_c_jobs
  run_proves 1 1
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
}

scenario_24_shape_d_without_visual_need_passes() {
  write_shape 1 shape_d_jobs
  run_proves 1 0
  [ "$status" -eq 0 ] || test_fail "exit $status, want 0"
}

scenario_25_shape_d_with_visual_need_passes() {
  write_shape 1 shape_d_jobs
  run_proves 1 1
  [ "$status" -eq 0 ] || test_fail "exit $status, want 0"
}

scenario_26_d_click_shard_job_skipped_fails() {
  write_shape_tweak 1 shape_d_jobs \
    'map(if .name == "Click-throughs (shard 3)" then .conclusion = "skipped" else . end)'
  run_proves 1 0
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
}

scenario_27_d_click_shard_job_failed_fails() {
  write_shape_tweak 1 shape_d_jobs \
    'map(if .name == "Click-throughs (shard 3)" then .conclusion = "failure" else . end)'
  run_proves 1 0
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
}

scenario_28_d_click_shard_step_skipped_fails() {
  write_shape_tweak 1 shape_d_jobs \
    'map(if .name == "Click-throughs (shard 2)" then .steps[0].conclusion = "skipped" else . end)'
  run_proves 1 0
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
}

scenario_29_d_visual_shard_job_failed_fails() {
  write_shape_tweak 1 shape_d_jobs \
    'map(if .name == "Visual check (shard 2)" then .conclusion = "failure" else . end)'
  run_proves 1 1
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
}

scenario_30_d_visual_shard_step_skipped_fails() {
  write_shape_tweak 1 shape_d_jobs \
    'map(if .name == "Visual check (shard 1)" then .steps[0].conclusion = "skipped" else . end)'
  run_proves 1 1
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
}

scenario_31_d_without_verify_job_fails() {
  write_shape_tweak 1 shape_d_jobs \
    'map(select(.name != "Every UI test and visual state ran once"))'
  run_proves 1 0
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
}

scenario_32_d_verify_job_step_skipped_fails() {
  write_shape_tweak 1 shape_d_jobs \
    'map(if .name == "Every UI test and visual state ran once" then .steps[0].conclusion = "skipped" else . end)'
  run_proves 1 0
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
}

scenario_33_d_summary_stage_step_skipped_fails() {
  write_shape_tweak 1 shape_d_jobs \
    'map(if (.name | startswith("UI checks in the test container")) then .steps[0].conclusion = "skipped" else . end)'
  run_proves 1 0
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
}

scenario_34_d_test_image_job_failed_fails() {
  write_shape_tweak 1 shape_d_jobs \
    '. + [{"name":"Test image","conclusion":"failure","steps":[]}]'
  run_proves 1 0
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
}

scenario_35_d_no_visual_shards_with_visual_need_fails() {
  write_shape_tweak 1 shape_d_jobs \
    'map(select((.name | startswith("Visual check")) | not))'
  run_proves 1 1
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
}

scenario_36_d_no_visual_shards_without_visual_need_passes() {
  write_shape_tweak 1 shape_d_jobs \
    'map(select((.name | startswith("Visual check")) | not))'
  run_proves 1 0
  [ "$status" -eq 0 ] || test_fail "exit $status, want 0"
}

scenario_37_d_no_click_shards_falls_to_single_shape_fails() {
  write_shape_tweak 1 shape_d_jobs \
    'map(select((.name | startswith("Click-throughs")) | not))'
  run_proves 1 0
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
}

scenario_38_d_skipped_reapprove_job_is_allowed() {
  write_shape_tweak 1 shape_d_jobs \
    '. + [{"name":"Re-approve the visual baselines in the test container","conclusion":"skipped","steps":[]}]'
  run_proves 1 1
  [ "$status" -eq 0 ] || test_fail "exit $status, want 0"
}

scenario_39_d_skipped_other_job_fails() {
  write_shape_tweak 1 shape_d_jobs \
    '. + [{"name":"Some other job","conclusion":"skipped","steps":[]}]'
  run_proves 1 0
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
}

scenario_40_d_second_summary_job_fails() {
  write_shape_tweak 1 shape_d_jobs \
    '. + [{"name":"UI checks in the test container (again)","conclusion":"success","steps":[{"name":"Click-throughs","conclusion":"success"}]}]'
  run_proves 1 0
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
}

scenario_41_b_red_repeat_click_step_fails() {
  write_shape_tweak 1 shape_b_jobs \
    'map(if (.name | startswith("UI checks in the test container")) then .steps += [{"name":"Click-throughs","conclusion":"failure"}] else . end)'
  run_proves 1 0
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
}

scenario_42_d_report_only_shard_with_title_fails() {
  write_shape_tweak 1 shape_d_jobs \
    'map(if .name == "Visual check (shard 2)" then .name = "Visual check, report only (shard 2)" | .steps[0].name = "Visual check (report only)" else . end)'
  run_proves 1 1
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
}

scenario_43_d_report_only_shard_with_visual_need_0_fails() {
  write_shape_tweak 1 shape_d_jobs \
    'map(if .name == "Visual check (shard 2)" then .name = "Visual check, report only (shard 2)" | .steps[0].name = "Visual check (report only)" else . end)'
  run_proves 1 0
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
}

scenario_44_d_lowercase_report_only_shard_fails() {
  write_shape_tweak 1 shape_d_jobs \
    'map(if .name == "Visual check (shard 2)" then .name = "visual check, report only (shard 2)" else . end)'
  run_proves 1 0
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
}

scenario_45_d_report_only_visual_word_shard_fails() {
  write_shape_tweak 1 shape_d_jobs \
    'map(if .name == "Visual check (shard 2)" then .name = "Report only visual (shard 2)" else . end)'
  run_proves 1 0
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
}

scenario_46_d_odd_visual_shard_names_all_fail() {
  local name need before
  before=$failures
  local names=(
    "Visual check, report only (Shard 2)"
    "Visual check, report only 2/2"
    "Visual check, report only (shard 2 of 2)"
    "Visual check, report only (shard 2) "
    "Visual check (Shard 2)"
    "Visual check 2/2"
    "Visual check (shard 2 of 2)"
    "Visual check (shard 2) "
    "VISUAL (shard 2)"
  )
  for name in "${names[@]}"; do
    write_shape_tweak 1 shape_d_jobs \
      'map(if .name == "Visual check (shard 2)" then .name = $n else . end)' --arg n "$name"
    for need in 0 1; do
      run_proves 1 "$need"
      [ "$status" -eq 1 ] || test_fail "name '$name' need $need exit $status, want 1"
    done
  done
  if [ "$failures" -ne "$before" ]; then
    test_fail "one or more of the 18 odd visual shard name assertions failed"
  fi
}

scenario_47_d_build_visual_job_is_not_mixed() {
  write_shape_tweak 1 shape_d_jobs \
    '. + [{"name":"Build the visual test","conclusion":"success","steps":[]}]'
  run_proves 1 1
  [ "$status" -eq 0 ] || test_fail "exit $status, want 0"
}

# ---- Command line wait checks ----

cli_all_green_and_ui_proof_passes() {
  write_all_green
  write_shape 202 shape_d_jobs
  run_cli "$SHA"
  [ "$status" -eq 0 ] || test_fail "exit $status, want 0"
  grep -qF '[run] [view] [202]' "$STUB_GH_LOG" || test_fail "the UI run jobs were not read"
  grep -qi 'pass' "$T/out" || test_fail "no pass message"
}

cli_waits_for_pending_runs_until_green() {
  write_list_poll "ci.yml" 1 "$(json_list "$(run_obj 101 in_progress '')")"
  write_list_poll "ui-checks.yml" 1 "$(json_list "$(run_obj 202 in_progress '')")"
  write_list_poll "script-tests.yml" 1 "$(json_list "$(run_obj 303 completed success)")"
  write_list_poll "ci.yml" 2 "$(json_list "$(run_obj 101 completed success)")"
  write_list_poll "ui-checks.yml" 2 "$(json_list "$(run_obj 202 completed success)")"
  write_list_poll "script-tests.yml" 2 "$(json_list "$(run_obj 303 completed success)")"
  write_shape 202 shape_d_jobs
  run_cli "$SHA"
  [ "$status" -eq 0 ] || test_fail "exit $status, want 0 after the runs turned green"
  [ "$(cat "$STUB_CALLS_DIR/ci.yml.n")" -ge 2 ] || test_fail "did not poll while the runs were pending"
}

cli_red_run_fails_and_names_workflow() {
  write_list_file "ci.yml" "$(json_list "$(run_obj 101 completed failure)")"
  write_list_file "ui-checks.yml" "$(json_list "$(run_obj 202 completed success)")"
  write_list_file "script-tests.yml" "$(json_list "$(run_obj 303 completed success)")"
  write_shape 202 shape_d_jobs
  run_cli "$SHA"
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
  grep -q 'ci' "$T/out" || test_fail "failure does not name ci"
  grep -q 'failure' "$T/out" || test_fail "failure does not name the conclusion"
  if grep -qF '[run] [view] [202]' "$STUB_GH_LOG"; then test_fail "jobs read for a red run"; fi
}

cli_cancelled_and_skipped_runs_fail() {
  local conclusion
  for conclusion in cancelled skipped; do
    reset_all
    write_list_file "ci.yml" "$(json_list "$(run_obj 101 completed success)")"
    write_list_file "ui-checks.yml" "$(json_list "$(run_obj 202 completed success)")"
    write_list_file "script-tests.yml" "$(json_list "$(run_obj 303 completed "$conclusion")")"
    write_shape 202 shape_d_jobs
    run_cli "$SHA"
    [ "$status" -eq 1 ] || test_fail "conclusion $conclusion exit $status, want 1"
    grep -q 'script-tests' "$T/out" || test_fail "conclusion $conclusion: script-tests not named"
  done
}

cli_missing_ui_proof_fails_the_wait() {
  write_all_green
  write_shape_tweak 202 shape_d_jobs \
    'map(if .name == "Click-throughs (shard 1)" then .conclusion = "skipped" else . end)'
  run_cli "$SHA"
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
  grep -qi 'proof' "$T/out" || test_fail "failure does not say the proof is missing"
  grep -qF 'did not prove its checks job' "$T/out" || test_fail "failure lacks the job proof phrase"
}

cli_skipped_visual_step_is_not_proof() {
  local steps
  steps="$(stepsj "Click-throughs" success "Visual check" skipped)"
  write_all_green
  write_view_jobs 202 "$(json_list \
    "$(jobj "UI checks in the test container (click-throughs and visual check)" success "$steps")")"
  run_cli "$SHA"
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
  grep -qi 'proof' "$T/out" || test_fail "failure does not say the proof is missing"
  grep -qF 'Visual check is not success or not blocking' "$T/out" || test_fail "failure lacks the visual phrase"
}

cli_failed_ui_run_fails_without_jobs_read() {
  write_list_file "ci.yml" "$(json_list "$(run_obj 101 completed success)")"
  write_list_file "ui-checks.yml" "$(json_list "$(run_obj 202 completed failure)")"
  write_list_file "script-tests.yml" "$(json_list "$(run_obj 303 completed success)")"
  run_cli "$SHA"
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
  grep -q 'ui-checks' "$T/out" || test_fail "failure does not name ui-checks"
  if grep -qF '[run] [view] [202]' "$STUB_GH_LOG"; then test_fail "jobs read for a failed UI run"; fi
}

cli_wait_cap_ends_red_not_green() {
  write_list_file "ci.yml" "$(json_list "$(run_obj 101 in_progress '')")"
  write_list_file "ui-checks.yml" "$(json_list "$(run_obj 202 in_progress '')")"
  write_list_file "script-tests.yml" "$(json_list "$(run_obj 303 completed success)")"
  write_shape 202 shape_d_jobs
  CAP=1 POLL=1 run_cli "$SHA"
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
  grep -qi 'cap' "$T/out" || test_fail "the cap is not named in the failure"
  grep -q 'ci' "$T/out" || test_fail "the pending workflow is not named"
  [ "$(cat "$STUB_CALLS_DIR/ci.yml.n")" -ge 2 ] || test_fail "the wait did not poll before the cap"
}

cli_missing_run_fails_at_the_cap() {
  write_list_file "ci.yml" "$(json_list "$(run_obj 101 completed success)")"
  write_list_file "ui-checks.yml" "$(json_list "$(run_obj 202 completed success)")"
  write_list_file "script-tests.yml" "[]"
  write_shape 202 shape_d_jobs
  CAP=1 POLL=1 run_cli "$SHA"
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1"
  grep -q 'script-tests' "$T/out" || test_fail "missing workflow not named"
  grep -qi 'missing\|no run' "$T/out" || test_fail "failure does not say the run is missing"
}

cli_newest_run_for_sha_wins() {
  write_list_file "ci.yml" "$(json_list \
    "$(run_obj 101 completed failure)" \
    "$(run_obj 100 completed success)")"
  write_list_file "ui-checks.yml" "$(json_list "$(run_obj 202 completed success)")"
  write_list_file "script-tests.yml" "$(json_list "$(run_obj 303 completed success)")"
  write_shape 202 shape_d_jobs
  run_cli "$SHA"
  [ "$status" -eq 1 ] || test_fail "an older green run masked the newest red run"
  grep -q 'ci' "$T/out" || test_fail "newest red run does not name ci"
  reset_all
  write_list_file "ci.yml" "$(json_list \
    "$(run_obj 101 completed success)" \
    "$(run_obj 100 completed failure)")"
  write_list_file "ui-checks.yml" "$(json_list "$(run_obj 202 completed success)")"
  write_list_file "script-tests.yml" "$(json_list "$(run_obj 303 completed success)")"
  write_shape 202 shape_d_jobs
  run_cli "$SHA"
  [ "$status" -eq 0 ] || test_fail "the newest green run did not pass"
}

cli_latest_ui_run_after_earlier_proof_is_proven_on_pass_poll() {
  write_list_poll "ci.yml" 1 "$(json_list "$(run_obj 101 in_progress '')")"
  write_list_poll "ci.yml" 2 "$(json_list "$(run_obj 101 completed success)")"
  write_list_poll "ui-checks.yml" 1 "$(json_list "$(run_obj 202 completed success)")"
  write_list_poll "ui-checks.yml" 2 "$(json_list "$(run_obj 203 completed success)")"
  write_list_file "script-tests.yml" "$(json_list "$(run_obj 303 completed success)")"
  write_shape 202 shape_d_jobs
  write_shape_tweak 203 shape_d_jobs \
    'map(if .name == "Click-throughs (shard 1)" then .steps[0].conclusion = "skipped" else . end)'
  run_cli "$SHA"
  [ "$status" -eq 1 ] || test_fail "exit $status, want 1 for the latest UI run without proof"
  grep -qF '[run] [view] [203]' "$STUB_GH_LOG" || test_fail "the latest UI run 203 was not proved on the passing poll"
  grep -qi 'proof' "$T/out" || test_fail "failure does not say the proof is missing"
}

cli_run_for_another_sha_does_not_count() {
  write_list_file "ci.yml" "$(json_list "$(run_obj 101 completed success "$OTHER_SHA")")"
  write_list_file "ui-checks.yml" "$(json_list "$(run_obj 202 completed success)")"
  write_list_file "script-tests.yml" "$(json_list "$(run_obj 303 completed success)")"
  write_shape 202 shape_d_jobs
  CAP=0 POLL=0 run_cli "$SHA"
  [ "$status" -eq 1 ] || test_fail "a run for another SHA counted as ci"
  grep -q 'ci' "$T/out" || test_fail "missing ci run not named"
}

cli_default_workflows_are_ci_ui_script_tests() {
  write_all_green
  write_shape 202 shape_d_jobs
  run_cli "$SHA"
  [ "$status" -eq 0 ] || test_fail "exit $status, want 0"
  grep -qF '[--workflow] [ci.yml]' "$STUB_GH_LOG" || test_fail "ci.yml not requested"
  grep -qF '[--workflow] [ui-checks.yml]' "$STUB_GH_LOG" || test_fail "ui-checks.yml not requested"
  grep -qF '[--workflow] [script-tests.yml]' "$STUB_GH_LOG" || test_fail "script-tests.yml not requested"
  if grep -q 'mac-checks' "$STUB_GH_LOG"; then test_fail "mac-checks was requested"; fi
}

cli_workflows_setting_overrides_default_list() {
  write_list_file "ci.yml" "$(json_list "$(run_obj 101 completed success)")"
  write_list_file "ui-checks.yml" "$(json_list "$(run_obj 202 completed success)")"
  write_shape 202 shape_d_jobs
  WORKFLOWS="ci.yml ui-checks.yml" run_cli "$SHA"
  [ "$status" -eq 0 ] || test_fail "exit $status, want 0"
  if grep -qF '[--workflow] [script-tests.yml]' "$STUB_GH_LOG"; then test_fail "script-tests was requested despite the setting"; fi
}

cli_workflows_setting_without_ui_is_refused() {
  WORKFLOWS="ci.yml script-tests.yml" run_cli "$SHA"
  [ "$status" -eq 2 ] || test_fail "missing ui: exit $status, want 2"
  WORKFLOWS=" " run_cli "$SHA"
  [ "$status" -eq 2 ] || test_fail "blank list: exit $status, want 2"
  if grep -q 'run list' "$STUB_GH_LOG"; then test_fail "gh run list was called for an invalid workflow setting"; fi
}

cli_gh_failures_fail_closed() {
  write_all_green
  write_shape 202 shape_d_jobs
  [ -f "$STUB_RUNS_DIR/ci.yml.json" ] || test_fail "run list fixture missing before the flag test"
  [ -f "$STUB_VIEW_DIR/202.json" ] || test_fail "view fixture missing before the flag test"
  STUB_FAIL_RUNS=1
  export STUB_FAIL_RUNS
  CAP=0 POLL=0 run_cli "$SHA"
  [ "$status" -eq 1 ] || test_fail "gh run list failure exit $status, want 1"
  grep -qi 'gh\|runs' "$T/out" || test_fail "gh run list failure not named"
  reset_all
  write_all_green
  write_shape 202 shape_d_jobs
  [ -f "$STUB_VIEW_DIR/202.json" ] || test_fail "view fixture missing before the view flag test"
  STUB_FAIL_VIEW=1
  export STUB_FAIL_VIEW
  run_cli "$SHA"
  [ "$status" -eq 1 ] || test_fail "gh run view failure exit $status, want 1"
  grep -qi 'proof\|did not prove' "$T/out" || test_fail "gh run view failure not named as a proof failure"
}

cli_invalid_inputs_are_refused_with_exit_2() {
  run_cli
  [ "$status" -eq 2 ] || test_fail "no SHA exit $status, want 2"
  run_cli ""
  [ "$status" -eq 2 ] || test_fail "empty SHA exit $status, want 2"
  run_cli abc
  [ "$status" -eq 2 ] || test_fail "non-hex SHA exit $status, want 2"
  run_cli 1234
  [ "$status" -eq 2 ] || test_fail "short SHA exit $status, want 2"
  CAP=abc run_cli "$SHA"
  [ "$status" -eq 2 ] || test_fail "non-numeric cap exit $status, want 2"
  CAP=-1 run_cli "$SHA"
  [ "$status" -eq 2 ] || test_fail "negative cap exit $status, want 2"
  POLL=abc run_cli "$SHA"
  [ "$status" -eq 2 ] || test_fail "non-numeric poll exit $status, want 2"
  if grep -q 'run list' "$STUB_GH_LOG"; then test_fail "gh was called for invalid inputs"; fi
}

scenarios=(
  scenario_01_find_by_sha
  scenario_02_created_before_since
  scenario_03_pull_request_event_ignored
  scenario_04_no_list_and_recorded_call
  scenario_05_wait_both_green_ci_red_ui
  scenario_06_wait_both_red_ci_does_not_wait_for_ui
  scenario_07_wait_both_cap_zero
  scenario_08_wait_both_extra_min_zero
  scenario_09_single_job_success_needs_visual
  scenario_10_skipped_summary_fails_job_proof
  scenario_11_skipped_click_step_fails_click
  scenario_12_report_only_visual_needs_visual_fails
  scenario_13_report_only_visual_without_visual_need_passes
  scenario_14_skipped_visual_step_fails
  scenario_15_missing_jobs_key_fails
  scenario_16_empty_jobs_list_fails
  scenario_17_run_with_no_data_fails
  scenario_18_shape_a_without_visual_need_passes
  scenario_19_shape_a_with_visual_need_fails
  scenario_20_shape_b_without_visual_need_passes
  scenario_21_shape_b_with_visual_need_passes
  scenario_22_shape_c_without_visual_need_passes
  scenario_23_shape_c_with_visual_need_fails
  scenario_24_shape_d_without_visual_need_passes
  scenario_25_shape_d_with_visual_need_passes
  scenario_26_d_click_shard_job_skipped_fails
  scenario_27_d_click_shard_job_failed_fails
  scenario_28_d_click_shard_step_skipped_fails
  scenario_29_d_visual_shard_job_failed_fails
  scenario_30_d_visual_shard_step_skipped_fails
  scenario_31_d_without_verify_job_fails
  scenario_32_d_verify_job_step_skipped_fails
  scenario_33_d_summary_stage_step_skipped_fails
  scenario_34_d_test_image_job_failed_fails
  scenario_35_d_no_visual_shards_with_visual_need_fails
  scenario_36_d_no_visual_shards_without_visual_need_passes
  scenario_37_d_no_click_shards_falls_to_single_shape_fails
  scenario_38_d_skipped_reapprove_job_is_allowed
  scenario_39_d_skipped_other_job_fails
  scenario_40_d_second_summary_job_fails
  scenario_41_b_red_repeat_click_step_fails
  scenario_42_d_report_only_shard_with_title_fails
  scenario_43_d_report_only_shard_with_visual_need_0_fails
  scenario_44_d_lowercase_report_only_shard_fails
  scenario_45_d_report_only_visual_word_shard_fails
  scenario_46_d_odd_visual_shard_names_all_fail
  scenario_47_d_build_visual_job_is_not_mixed
  cli_all_green_and_ui_proof_passes
  cli_waits_for_pending_runs_until_green
  cli_red_run_fails_and_names_workflow
  cli_cancelled_and_skipped_runs_fail
  cli_missing_ui_proof_fails_the_wait
  cli_skipped_visual_step_is_not_proof
  cli_failed_ui_run_fails_without_jobs_read
  cli_wait_cap_ends_red_not_green
  cli_missing_run_fails_at_the_cap
  cli_newest_run_for_sha_wins
  cli_latest_ui_run_after_earlier_proof_is_proven_on_pass_poll
  cli_run_for_another_sha_does_not_count
  cli_default_workflows_are_ci_ui_script_tests
  cli_workflows_setting_overrides_default_list
  cli_workflows_setting_without_ui_is_refused
  cli_gh_failures_fail_closed
  cli_invalid_inputs_are_refused_with_exit_2
)

total=0
for fn in "${scenarios[@]}"; do
  scenario="$fn"
  before=$failures
  reset_all
  "$fn"
  total=$((total + 1))
  if [ "$failures" -eq "$before" ]; then
    echo "PASS $fn"
  else
    echo "FAIL $fn"
  fi
done

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s) in $total scenario(s)" >&2
  exit 1
fi
echo "test-gate-wait: all $total scenarios passed"
