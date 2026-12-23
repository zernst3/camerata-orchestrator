#!/usr/bin/env bash
# script-test-runner: linux
# Text tests for the spend cap wiring in .github/workflows/agent-build.yml and agent-review.yml, and the proof that no
# public output carries a dollar amount. Kept to bash 3.2.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
. "$here/test-agent-spend-common.sh"
WB="$repo_root/.github/workflows/agent-build.yml"
WR="$repo_root/.github/workflows/agent-review.yml"
base="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/agent-spend-wf.XXXXXX")" && pwd -P)"

# job_text <file> <job>: the lines of one job (from `  <job>:` to the next two-space key)
job_text() { awk -v j="$2" '$0 ~ "^  " j ":" {f=1; print; next} f && /^  [a-z][a-z-]*:/ {exit} f' "$1"; }
# step_texts: every step of a job, one per line group, split on the step markers
step_text_with() { # file job needle: the text of the steps of that job whose text contains needle
  job_text "$1" "$2" | awk -v n="$3" 'function flush() { if (buf != "" && index(buf, n) > 0) printf "%s", buf; buf = "" }
    /^      - / { flush() } { buf = buf $0 "\n" } END { flush() }'
}

for pair in "$WB:agent" "$WR:agent"; do
  f="${pair%%:*}"; j="${pair##*:}"
  [ -n "$(job_text "$f" "$j")" ] || fail "no $j job in $f"
  # the deploy key is not in the environment of the Claude step; nor is any cap, nor the whole agent job
  claude_steps="$(step_text_with "$f" "$j" 'claude --bare')"
  [ -n "$claude_steps" ] || fail "no step runs claude in the $j job of $f"
  printf '%s' "$claude_steps" | grep -q 'SPEND_LEDGER_DEPLOY_KEY' && fail "the deploy key is not in the environment of the Claude step: found in $f"
  printf '%s' "$claude_steps" | grep -q 'AGENT_SPEND_CAP' && fail "a cap is in the environment of the Claude step in $f"
  job_text "$f" "$j" | grep -q 'SPEND_LEDGER_DEPLOY_KEY\|AGENT_SPEND_CAP\|SPEND_LEDGER_REMOTE' && fail "the agent job of $f mentions the ledger key, a cap or the remote"
done
# the builder's code and the loop run in the agent job: the sourced loop is there too
step_text_with "$WB" agent 'agent_build_loop' | grep -q 'SPEND_LEDGER_DEPLOY_KEY' && fail "the deploy key reaches the step that sources the warm loop"
pass "the deploy key is not in the environment of the Claude step"

# where the key and the caps do appear: the gate and the spend job only, never publish, report, label-stuck or the alert job
for pair in "$WB:publish" "$WB:report" "$WR:publish" "$WR:label-stuck"; do
  f="${pair%%:*}"; j="${pair##*:}"
  job_text "$f" "$j" | grep -q 'SPEND_LEDGER_DEPLOY_KEY\|AGENT_SPEND_CAP' && fail "the $j job of $f holds the ledger key or a cap"
done
for f in "$WB" "$WR"; do
  job_text "$f" gate | grep -q 'secrets.SPEND_LEDGER_DEPLOY_KEY' || fail "the gate of $f does not hand the check the deploy key"
  for c in ANTHROPIC_DAY ANTHROPIC_WEEK OPENROUTER_DAY OPENROUTER_WEEK; do
    job_text "$f" gate | grep -q "AGENT_SPEND_CAP_${c}: \${{ secrets.AGENT_SPEND_CAP_${c} }}" || fail "the gate of $f does not read the cap secret $c"
  done
  job_text "$f" gate | grep -q 'AGENT_SUBSCRIPTION_REVIEW_CAP: ${{ vars.AGENT_SUBSCRIPTION_REVIEW_CAP }}' || fail "the gate of $f does not read the count cap as a variable"
  job_text "$f" spend | grep -q 'secrets.SPEND_LEDGER_DEPLOY_KEY' || fail "$f has no spend job holding the deploy key"
  job_text "$f" spend | grep -q "if: \${{ always() && needs.gate.result == 'success' && needs.agent.result != 'skipped' }}" || fail "the spend job of $f does not run after a failed or timed out agent"
  job_text "$f" spend | grep -q 'agent-spend-append.sh' || fail "the spend job of $f does not append"
  job_text "$f" spend | grep -q 'environment:' && fail "the spend job of $f has an environment"
  job_text "$f" spend-alert | grep -q 'agent-spend-alert.sh' || fail "$f has no alert job"
  job_text "$f" spend-alert | grep -q 'issues: write' || fail "the alert job of $f cannot open an issue"
  job_text "$f" spend-alert | grep -q 'SPEND_LEDGER_DEPLOY_KEY' && fail "the alert job of $f holds the deploy key"
  # no test hook is ever set by a workflow
  grep -q 'SPEND_LEDGER_REMOTE\|SPEND_NOW_EPOCH\|SPEND_PUSH_\|SPEND_PRICES' "$f" && fail "$f sets a test hook of the spend scripts"
done
pass "the key and the caps are only in the gate and the spend job"

# the review job lists each session and creates its numbers-only spend file BEFORE claude starts, and fills it after the session
rs="$(step_text_with "$WR" agent 'claude --bare')"
l_list="$(printf '%s\n' "$rs" | grep -n 'echo "review ${i}" >> "$OUT/spend/sessions.txt"' | head -n 1 | cut -d: -f1)"
l_file="$(printf '%s\n' "$rs" | grep -n ': > "$OUT/spend/review-${i}.json"' | head -n 1 | cut -d: -f1)"
l_run="$(printf '%s\n' "$rs" | grep -n 'claude --bare' | head -n 1 | cut -d: -f1)"
l_fill="$(printf '%s\n' "$rs" | grep -n 'agent-spend-numbers.sh" "$OUT/result-${i}.json" "$OUT/spend/review-${i}.json"' | head -n 1 | cut -d: -f1)"
[ -n "$l_list" ] && [ -n "$l_file" ] && [ -n "$l_run" ] && [ -n "$l_fill" ] || fail "the review job does not write a spend file per session ($l_list $l_file $l_run $l_fill)"
[ "$l_list" -lt "$l_run" ] && [ "$l_file" -lt "$l_run" ] && [ "$l_run" -lt "$l_fill" ] || fail "the review spend file is not created before the session and filled after it ($l_list $l_file $l_run $l_fill)"
job_text "$WR" spend | grep -q 'PRS: ' || fail "the review spend job does not pass the PRs to count the sessions of a missing artifact"
pass "the review job writes a numbers-only spend file per session before the session starts"

# the subscription path is built and tested but no run uses it yet: the workflows say so and pass false
for f in "$WB" "$WR"; do
  grep -q 'SUBSCRIPTION_AUTH_PRESENT: "false"' "$f" || fail "$f does not pass SUBSCRIPTION_AUTH_PRESENT explicitly"
  grep -q 'SUBSCRIPTION_AUTH_PRESENT: .*secrets' "$f" && fail "$f derives the subscription mode from a secret before a run uses it"
done

# the gates call the check, with the models of the run
grep -q 'agent-spend-check.sh' "$here/agent-build-gate.sh" || fail "the build gate does not call the check"
grep -q 'agent-spend-check.sh' "$here/agent-review-gate.sh" || fail "the review gate does not call the check"

# no public output carries a dollar amount: the progress line, the build report and the review usage comment, from fixtures with non-zero cost
RESULT='{"type":"result","subtype":"success","is_error":false,"duration_ms":754000,"num_turns":12,"result":"All done.","total_cost_usd":0.4321,"usage":{"input_tokens":11,"output_tokens":22,"cache_read_input_tokens":33,"cache_creation_input_tokens":44},"modelUsage":{"claude-sonnet-5-5":{"inputTokens":1000,"outputTokens":2000,"cacheReadInputTokens":3000,"cacheCreationInputTokens":4000,"costUSD":7.8912}}}'
printf '%s\n' "$RESULT" | "$here/agent-build-progress.sh" "$base/r.json" > "$base/progress.txt"
[ -s "$base/progress.txt" ] || fail "the progress script printed nothing"
grep -q 'done: success, 12 turns' "$base/progress.txt" || fail "the done line lost its turns: $(cat "$base/progress.txt")"
printf '%s\n' "$RESULT" > "$base/res.json"
"$here/agent-build-report.sh" "$base/res.json" claude-sonnet-5-5 > "$base/report.txt"
grep -q 'Input tokens: 1000' "$base/report.txt" || fail "the report lost its tokens: $(cat "$base/report.txt")"
mkdir "$base/rev"; echo "$RESULT" > "$base/rev/result-1.json"; echo "$RESULT" > "$base/rev/result-2.json"
"$here/agent-review-usage.sh" "$base/rev" claude-opus-5-5 > "$base/usage.txt"
grep -q 'Input tokens: 2000' "$base/usage.txt" || fail "the review usage lost its tokens: $(cat "$base/usage.txt")"
for f in progress report usage; do
  grep -Eqi '\$|usd|cost|0\.4321|0\.8642|7\.8912|15\.78' "$base/$f.txt" && fail "no public output carries a dollar amount: $f has: $(cat "$base/$f.txt")"
done
"$here/agent-build-report.sh" "$base/res.json" deepseek/deepseek-v4.1-flash-1214 openrouter > "$base/report-or.txt"
grep -Eqi '\$|usd|cost|0\.4321|7\.8912' "$base/report-or.txt" && fail "no public output carries a dollar amount: the openrouter report has: $(cat "$base/report-or.txt")"
pass "no public output carries a dollar amount"
echo "agent-spend-workflow tests: all passed"
