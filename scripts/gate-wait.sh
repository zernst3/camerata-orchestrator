#!/usr/bin/env bash
# Wait for the cloud gate runs of one commit and pass only when they all prove green.
#
#   scripts/gate-wait.sh <sha>
#
# Finds the latest runs of ci, ui-checks, script-tests and mac-checks for the full 40-hex SHA.
# It waits with a cap (GATE_WAIT_CAP_SECS, default 7200) and polls every GATE_WAIT_POLL_SECS
# (default 30). A run that is completed with a conclusion other than success fails the wait at
# once, a missing or pending run is waited for, and the cap ends the wait red. The UI run passes
# only when its Click-throughs step completed green and its Visual check step ran (not skipped).
#
# This ports the behavior of ui_find_run, ui_wait_both and ui_run_proves from
# scripts/ui_mode_lib.sh, which the Mac gate still uses. gh is the only network tool; set REPO
# to owner/name or let gh read it from the checkout. Tested by scripts/test-gate-wait.sh.
# Kept to bash 3.2.

set -u

usage() {
  echo "usage: $0 <sha>" >&2
  exit 2
}
fail() {
  echo "gate-wait: $1" >&2
  exit 1
}

[ "$#" -eq 1 ] || usage
sha="$1"
[[ "$sha" =~ ^[0-9a-f]{40}$ ]] || fail "SHA '${sha}' is not a 40-character lowercase hex commit"

cap_raw="${GATE_WAIT_CAP_SECS:-7200}"
poll_raw="${GATE_WAIT_POLL_SECS:-30}"
case "$cap_raw" in
  '' | *[!0-9]*) fail "GATE_WAIT_CAP_SECS must be a whole number of seconds, not '${cap_raw}'" ;;
esac
case "$poll_raw" in
  '' | *[!0-9]*) fail "GATE_WAIT_POLL_SECS must be a whole number of seconds, not '${poll_raw}'" ;;
esac
cap=$((10#$cap_raw))
poll=$((10#$poll_raw))

repo="${REPO:-}"
if [ -z "$repo" ]; then
  repo="$(gh repo view --json nameWithOwner --jq '.nameWithOwner' 2> /dev/null)" \
    || fail "could not read the repository from gh; set REPO to owner/name"
  [ -n "$repo" ] || fail "could not read the repository from gh; set REPO to owner/name"
fi

tmp="$(mktemp -d "${TMPDIR:-/tmp}/gate-wait.XXXXXX")" || fail "cannot make a temp folder"
trap 'rm -rf "$tmp"' EXIT
raw="$tmp/runs.raw"
selected="$tmp/runs.selected"
gh_err="$tmp/gh.err"

fetch_runs() {
  gh api --paginate "repos/${repo}/actions/runs?head_sha=${sha}&per_page=100" \
    --jq '.workflow_runs[] | [((.id // 0) | tostring), (.path // ""), (.status // ""), (.conclusion // ""), (.created_at // ""), ((.run_attempt // 1) | tostring), (.head_sha // "")] | @tsv'
}

select_runs() {
  awk -F '\t' -v want="$sha" '
    BEGIN {
      n = split("ci ui-checks script-tests mac-checks", T, " ")
      for (i = 1; i <= n; i++) { has[T[i]] = 0; id[T[i]] = ""; st[T[i]] = ""; cc[T[i]] = ""; cr[T[i]] = ""; at[T[i]] = 0; pa[T[i]] = "" }
    }
    {
      rid = $1; path = $2; status = $3; conclusion = $4; created = $5; attempt = $6 + 0; head = $7
      if (head != want) next
      lower = tolower(path)
      wf = ""
      for (i = 1; i <= n; i++) {
        if (lower == ".github/workflows/" T[i] ".yml") { wf = T[i]; break }
      }
      if (wf == "") next
      if (has[wf] == 1) {
        if (id[wf] == rid) {
          if (attempt <= at[wf]) next
        } else {
          if (created < cr[wf]) next
          if (created == cr[wf] && (rid + 0) <= (id[wf] + 0)) next
        }
      }
      has[wf] = 1; id[wf] = rid; st[wf] = status; cc[wf] = conclusion; cr[wf] = created; at[wf] = attempt; pa[wf] = path
    }
    END {
      for (i = 1; i <= n; i++) {
        w = T[i]
        if (has[w] == 0) print w "\tMISSING\t-\t-\t-"
        else print w "\t" id[w] "\t" (st[w] == "" ? "-" : st[w]) "\t" (cc[w] == "" ? "-" : cc[w]) "\t" (pa[w] == "" ? "-" : pa[w])
      }
    }
  ' "$raw" > "$selected"
}

ui_run_proves() { # run id
  local run_id="$1"
  if ! gh api --paginate "repos/${repo}/actions/runs/${run_id}/jobs?per_page=100" \
      --jq '.jobs[] | . as $j | .steps[]? | [($j.name // ""), ($j.status // ""), ($j.conclusion // ""), (.name // ""), (.status // ""), (.conclusion // "")] | @tsv' \
      > "$tmp/jobs" 2> "$gh_err"; then
    return 1
  fi
  awk -F '\t' '
    BEGIN { click_ok = 0; visual_ok = 0 }
    {
      jst = $2; jcc = $3; step = $4; sst = $5; scc = $6
      if (step == "Click-throughs" && jst == "completed" && jcc == "success" && sst == "completed" && scc == "success") click_ok = 1
      if (step ~ /^Visual check/ && jst == "completed" && jcc == "success" && sst == "completed" && scc != "" && scc != "skipped" && scc != "cancelled") visual_ok = 1
    }
    END { exit !(click_ok && visual_ok) }
  ' "$tmp/jobs"
}

start="$(date +%s)"
ui_proved=0
while :; do
  if ! fetch_runs > "$raw" 2> "$gh_err"; then
    fail "could not read the workflow runs for ${sha} through gh"
  fi
  if ! select_runs; then
    fail "could not select the workflow runs for ${sha}"
  fi

  pending=""
  red=""
  ui_id=""
  while IFS=$'\t' read -r wf id st cc pa; do
    case "$wf" in
      ci | ui-checks | script-tests | mac-checks) ;;
      *) continue ;;
    esac
    if [ "$id" = MISSING ]; then
      pending="${pending}${wf} (no run) "
      continue
    fi
    if [ "$st" != completed ]; then
      pending="${pending}${wf} (run ${id} ${st}) "
      continue
    fi
    if [ "$cc" != success ]; then
      red="${red}${wf} run ${id} ${cc}; "
      continue
    fi
    if [ "$wf" = ui-checks ]; then
      ui_id="$id"
    fi
  done < "$selected"

  if [ -n "$red" ]; then
    fail "red: ${red}for ${sha}"
  fi
  if [ -n "$ui_id" ] && [ "$ui_proved" -eq 0 ]; then
    if ! ui_run_proves "$ui_id"; then
      fail "UI run ${ui_id} has no proof that its checks ran: the Click-throughs step must be completed and green and the Visual check step must have run"
    fi
    ui_proved=1
  fi
  if [ -z "$pending" ]; then
    if [ "$ui_proved" -ne 1 ]; then
      fail "UI run has no proof that its checks ran for ${sha}"
    fi
    echo "gate-wait: pass: ci ui-checks script-tests mac-checks are green for ${sha} and the UI run proves its checks ran"
    exit 0
  fi
  now="$(date +%s)"
  if [ $((now - start)) -ge "$cap" ]; then
    fail "wait cap of ${cap}s reached for ${sha}; not green: ${pending}"
  fi
  sleep "$poll"
done
