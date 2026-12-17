#!/usr/bin/env bash
# script-test-runner: linux
# Shell test for the DeepSeek cost meter and cap (#1323): scripts/agent-build-prices.sh (the model's
# prices from OpenRouter's list, or the pinned fallback), the meter and the cap in
# scripts/agent-build-progress.sh, and the cost lines in scripts/agent-build-report.sh.
# Everything is MADE-UP data written by hand in the shapes the real list and stream have. The
# network is never used: the models list is a fixture file. Needs jq. Bash 3.2. Leaves the temp
# folder.
set -eu
export LC_ALL=C
here="$(cd "$(dirname "$0")" && pwd)"
PRICES="$here/agent-build-prices.sh"
PROGRESS="$here/agent-build-progress.sh"
REPORT="$here/agent-build-report.sh"
FALLBACK="$here/../ci/agent-build/openrouter-prices.json"
base="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/agent-cost-test.XXXXXX")" && pwd -P)"
fail() { echo "FAIL: $1" >&2; exit 1; }
pass() { echo "ok: $1"; }
for s in "$PRICES" "$PROGRESS" "$REPORT"; do [ -x "$s" ] || fail "missing script $s"; done
[ -s "$FALLBACK" ] || fail "missing the pinned fallback prices $FALLBACK"

# ---- a stub of OpenRouter's public models list: the real shape (prices are strings per token;
# `overrides` are weekday windows, utc_start and utc_end as HHMM numbers, end 0 meaning midnight)
cat > "$base/models.json" <<'J'
{"data":[
 {"id":"deepseek/other-model","pricing":{"prompt":"0.0001","completion":"0.0002","input_cache_read":"0.00005"}},
 {"id":"deepseek/test-model","pricing":{"prompt":"0.00000015","completion":"0.0000006","input_cache_read":"0.000000003",
  "overrides":[
   {"utc_days":["saturday","sunday"],"prompt":"0.00000015","completion":"0.0000006","input_cache_read":"0.000000003"},
   {"utc_days":["monday","tuesday","wednesday","thursday","friday"],"utc_start":0,"utc_end":100,"prompt":"0.00000015","completion":"0.0000006","input_cache_read":"0.000000003"},
   {"utc_days":["monday","tuesday","wednesday","thursday","friday"],"utc_start":100,"utc_end":400,"prompt":"0.0000003","completion":"0.0000012","input_cache_read":"0.000000006"},
   {"utc_days":["monday","tuesday","wednesday","thursday","friday"],"utc_start":400,"utc_end":600,"prompt":"0.00000015","completion":"0.0000006","input_cache_read":"0.000000003"},
   {"utc_days":["monday","tuesday","wednesday","thursday","friday"],"utc_start":600,"utc_end":1000,"prompt":"0.0000003","completion":"0.0000012","input_cache_read":"0.000000006"},
   {"utc_days":["monday","tuesday","wednesday","thursday","friday"],"utc_start":1000,"utc_end":0,"prompt":"0.00000015","completion":"0.0000006","input_cache_read":"0.000000003"}]}}
]}
J

# ---- prices: live, and the fallback in every way a live read can fail
run_prices() { # models-file slug out ; output in $base/pout
  "$PRICES" "$1" "$2" "$FALLBACK" "$3" > "$base/pout" 2>&1
}
run_prices "$base/models.json" deepseek/test-model "$base/p-live.json" || fail "live prices failed: $(cat "$base/pout")"
[ "$(jq -r .source "$base/p-live.json")" = live ] || fail "the prices are not marked live"
[ "$(jq -r '.prompt * 1e9 | round' "$base/p-live.json")" = 150 ] || fail "the prompt price is not 0.15 per million"
[ "$(jq -r '.cache_read * 1e9 | round' "$base/p-live.json")" = 3 ] || fail "the cache read price is wrong"
[ "$(jq -r '.cache_write * 1e9 | round' "$base/p-live.json")" = 150 ] || fail "the cache write price is not the prompt price when the list has none"
[ "$(jq -r '.overrides | length' "$base/p-live.json")" = 6 ] || fail "the time windows were not kept"
grep -q 'live' "$base/pout" || fail "the log does not say the prices are live"
grep -q 'deepseek/test-model' "$base/pout" || fail "the log does not name the model"
pass "prices: read live from the list, with the time windows, and logged"

HIGH_P="$(jq -r '.prompt' "$FALLBACK")"
check_fallback() { # prices-file label
  [ "$(jq -r .source "$1")" = fallback ] || fail "$2: the prices are not marked fallback"
  [ "$(jq -r .prompt "$1")" = "$HIGH_P" ] || fail "$2: the fallback's highest prompt price was not used"
  [ "$(jq -r '.overrides | length' "$1")" = 0 ] || fail "$2: a fallback has time windows"
  grep -q -i 'fallback' "$base/pout" || fail "$2: the log does not say the fallback was used"
}
run_prices "$base/missing.json" deepseek/test-model "$base/p-f1.json" || fail "a failed fetch stopped the run: $(cat "$base/pout")"
check_fallback "$base/p-f1.json" "no list"
echo 'not json <html>' > "$base/garbage.json"
run_prices "$base/garbage.json" deepseek/test-model "$base/p-f2.json" || fail "a garbage list stopped the run"
check_fallback "$base/p-f2.json" "garbage list"
run_prices "$base/models.json" deepseek/not-in-the-list "$base/p-f3.json" || fail "a missing model stopped the run"
check_fallback "$base/p-f3.json" "model missing"
echo '{"data":[{"id":"deepseek/test-model","pricing":{"prompt":"free","completion":"0.1"}}]}' > "$base/oddlist.json"
run_prices "$base/oddlist.json" deepseek/test-model "$base/p-f4.json" || fail "a non-numeric price stopped the run"
check_fallback "$base/p-f4.json" "odd price"
[ "$(jq -r '.prompt >= 0.00000132' "$base/p-f1.json")" = true ] || fail "the fallback is not the highest known prompt price"
echo '{}' > "$base/badfallback.json"
if "$PRICES" "$base/missing.json" deepseek/test-model "$base/badfallback.json" "$base/p-none.json" > /dev/null 2>&1; then
  fail "a run with no live price and no usable fallback was allowed"
fi
[ ! -e "$base/p-none.json" ] || fail "a prices file was written with no price"
pass "prices: a failed fetch, a bad list, a missing model and an odd price use the highest fallback; never no price"

# ---- streams: one assistant message per id, with usage; a result event ends it
# msg <n> <input> <output> <cache-read> <cache-write>
msg() {
  printf '{"type":"assistant","message":{"id":"msg_%s","role":"assistant","content":[{"type":"text","text":"x"}],"usage":{"input_tokens":%s,"output_tokens":%s,"cache_read_input_tokens":%s,"cache_creation_input_tokens":%s}}}\n' "$1" "$2" "$3" "$4" "$5"
}
# the #1104-sized run, in 10 equal messages: 430k input, 68k output, 22.8M cache read
stream_1104() { n=1; while [ "$n" -le 10 ]; do msg "$n" 43000 6800 2280000 0; n=$((n + 1)); done; }
SAT=1797681600   # Saturday 2026-12-19 12:00 UTC: off-peak
WED2=1797386400  # Wednesday 2026-12-16 02:00 UTC: inside the doubled window 01:00 to 04:00
WED5=1797397200  # Wednesday 2026-12-16 05:00 UTC: back to the base price (04:00 to 06:00)
meter() { # now stream-file [cap]; env for the script; outputs: $base/m.out, $base/m.cost
  rm -f "$base/m.cost" "$base/m.result"
  env AGENT_COST_NOW="$1" AGENT_PRICES_FILE="$base/p-live.json" AGENT_COST_FILE="$base/m.cost" \
    ${3:+AGENT_COST_CAP_USD="$3"} ${AGENT_STOP_PID_FILE:+AGENT_STOP_PID_FILE="$AGENT_STOP_PID_FILE"} \
    "$PROGRESS" "$base/m.result" < "$2" > "$base/m.out" 2> "$base/m.err" || fail "the progress script failed: $(cat "$base/m.err")"
}
stream_1104 > "$base/s1104.jsonl"

meter "$SAT" "$base/s1104.jsonl" 2
c="$(jq -r '.cost_usd' "$base/m.cost")"
[ "$c" = 0.1737 ] || fail "the #1104 run off-peak costs $c, want 0.1737"
grep -q -E '^\[[0-9]{2,}:[0-9]{2}\] turn 10, cost \$0\.17$' "$base/m.out" || fail "the every 10 turns line has no cost: $(cat "$base/m.out")"
[ "$(jq -r '.input_tokens' "$base/m.cost")" = 430000 ] || fail "input tokens not summed"
[ "$(jq -r '.cache_read_tokens' "$base/m.cost")" = 22800000 ] || fail "cache read tokens not summed"
[ "$(jq -r '.price_source' "$base/m.cost")" = live ] || fail "the cost file does not name the price source"
pass "meter: the #1104 run prices at about \$0.17 off-peak"

meter "$WED2" "$base/s1104.jsonl" 2
[ "$(jq -r '.cost_usd' "$base/m.cost")" = 0.3474 ] || fail "the #1104 run at peak costs $(jq -r '.cost_usd' "$base/m.cost"), want 0.3474"
grep -q 'turn 10, cost \$0\.35$' "$base/m.out" || fail "the peak turn line is wrong: $(cat "$base/m.out")"
meter "$WED5" "$base/s1104.jsonl" 2
[ "$(jq -r '.cost_usd' "$base/m.cost")" = 0.1737 ] || fail "a weekday window after the peak is not priced at the base price"
pass "meter: the doubled weekday window prices at about \$0.35, and ends on time"

# a message id seen again counts once; a later event for the same id adds only what grew
{ n=1; while [ "$n" -le 10 ]; do msg "$n" 43000 6800 2280000 0; msg "$n" 43000 6800 2280000 0; n=$((n + 1)); done; } > "$base/sdup.jsonl"
meter "$SAT" "$base/sdup.jsonl" 2
[ "$(jq -r '.cost_usd' "$base/m.cost")" = 0.1737 ] || fail "a duplicated message id was counted twice: $(jq -r '.cost_usd' "$base/m.cost")"
{ msg 1 43000 100 2280000 0; msg 1 43000 6800 2280000 0; } > "$base/sgrow.jsonl"
meter "$SAT" "$base/sgrow.jsonl" 2
[ "$(jq -r '.output_tokens' "$base/m.cost")" = 6800 ] || fail "a message id that grew is not counted at its final size"
pass "meter: a duplicated message id is counted once"

# the cap trips at the right message and sends the stop
sleep 60 &
victim=$!
echo "$victim" > "$base/pid"
AGENT_STOP_PID_FILE="$base/pid" meter "$SAT" "$base/s1104.jsonl" 0.04
kill -0 "$victim" 2> /dev/null && { kill "$victim" 2> /dev/null; fail "the stop was not sent when the cap was passed"; }
wait "$victim" 2> /dev/null || true
[ "$(jq -r '.capped' "$base/m.cost")" = true ] || fail "the cost file does not say capped"
[ "$(jq -r '.stopped_after_message' "$base/m.cost")" = 3 ] || fail "the cap tripped at message $(jq -r '.stopped_after_message' "$base/m.cost"), want 3 (0.0521 passes 0.04, 0.0347 does not)"
[ "$(jq -r '.stop_signal' "$base/m.cost")" = sent ] || fail "the stop signal is not recorded"
[ "$(jq -r '.cap_usd' "$base/m.cost")" = 0.04 ] || fail "the cap is not recorded"
tail -n 1 "$base/m.out" | grep -q -E '^\[[0-9]{2,}:[0-9]{2}\] done: stopped at the real cost cap \(\$0\.05 of \$0\.04\)$' || fail "the final line is wrong: $(tail -n 1 "$base/m.out")"
grep -c 'done:' "$base/m.out" | grep -qx 1 || fail "more than one done line"
pass "cap: trips at the message that passes it, sends SIGTERM and says so on the last line"

# under the cap: nothing is stopped
sleep 60 &
victim=$!
echo "$victim" > "$base/pid"
AGENT_STOP_PID_FILE="$base/pid" meter "$SAT" "$base/s1104.jsonl" 2
if kill -0 "$victim" 2> /dev/null; then kill "$victim" 2> /dev/null; wait "$victim" 2> /dev/null || true; else fail "a run under the cap was stopped"; fi
[ "$(jq -r '.capped' "$base/m.cost")" = false ] || fail "a run under the cap is marked capped"
pass "cap: a run under the cap is left alone"

# no pid file: the cap is still recorded, and the script does not fail
rm -f "$base/nopid"
AGENT_STOP_PID_FILE="$base/nopid" meter "$SAT" "$base/s1104.jsonl" 0.04
[ "$(jq -r '.stop_signal' "$base/m.cost")" = no_pid ] || fail "a missing pid is not recorded: $(jq -c . "$base/m.cost")"
pass "cap: a missing process id is recorded, not fatal"

# the result file and the usage still work with the meter on, and a result event prints the metered cost
{ stream_1104; echo '{"type":"result","subtype":"success","num_turns":10,"duration_ms":60000,"total_cost_usd":15.23,"usage":{"input_tokens":1,"output_tokens":2}}'; } > "$base/sres.jsonl"
meter "$SAT" "$base/sres.jsonl" 2
grep -q -E 'done: success, 10 turns, 01:00, cost \$0\.17 \(OpenRouter prices\)$' "$base/m.out" || fail "the done line does not show the metered cost: $(tail -n 1 "$base/m.out")"
grep -q '15.23' "$base/m.out" && fail "the wrong client estimate reached the log"
[ -s "$base/m.result" ] || fail "the result file was not written with the meter on"
pass "meter: the done line shows the metered cost, not the client estimate"

# an anthropic run (no prices file) is untouched: no cost on the turn line, no cost file
rm -f "$base/a.cost"
env AGENT_COST_FILE="$base/a.cost" "$PROGRESS" "$base/a.result" < "$base/sres.jsonl" > "$base/a.out" 2>&1
grep -q -E '\] turn 10$' "$base/a.out" || fail "an anthropic run's turn line changed: $(cat "$base/a.out")"
grep -q -E 'done: success, 10 turns, 01:00, cost \$15\.23 \(client estimate\)$' "$base/a.out" || fail "an anthropic run's done line changed: $(tail -n 1 "$base/a.out")"
[ ! -e "$base/a.cost" ] || fail "an anthropic run wrote a cost file"
pass "an anthropic run is untouched"

# ---- the usage comment
meter "$SAT" "$base/s1104.jsonl" 2
echo '{"type":"result","subtype":"success","num_turns":218,"total_cost_usd":15.23,"modelUsage":{"m":{"inputTokens":430000,"outputTokens":68000,"cacheReadInputTokens":22800000,"cacheCreationInputTokens":0}}}' > "$base/res.json"
r="$("$REPORT" "$base/res.json" deepseek/test-model openrouter "$base/m.cost")"
printf '%s\n' "$r" | grep -q -F -- '- Cost (OpenRouter prices at run time): $0.17' || fail "the report lacks the real cost: $r"
printf '%s\n' "$r" | grep -q -F -- 'Anthropic-priced' || fail "the client estimate is not labeled as Anthropic-priced: $r"
first="$(printf '%s\n' "$r" | grep -n -F -- 'OpenRouter prices at run time' | cut -d: -f1)"
est="$(printf '%s\n' "$r" | grep -n -F -- 'client estimate' | head -1 | cut -d: -f1)"
[ "$first" -lt "$est" ] || fail "the real cost is not shown before the client estimate"
old="$("$REPORT" "$base/res.json" deepseek/test-model openrouter)"
printf '%s\n' "$old" | grep -q -F -- 'OpenRouter prices at run time' && fail "a report with no cost file shows a real cost"
# a capped run with no result event still reports its cost
AGENT_STOP_PID_FILE="$base/nopid" meter "$SAT" "$base/s1104.jsonl" 0.04
rc="$("$REPORT" "$base/nonexistent.json" deepseek/test-model openrouter "$base/m.cost")"
printf '%s\n' "$rc" | grep -q -F -- 'OpenRouter prices at run time' || fail "a run with no result file lost its metered cost: $rc"
printf '%s\n' "$rc" | grep -q -i 'cost cap' || fail "a capped run does not say it was stopped by the cap: $rc"
# a tampered cost file cannot put text in the comment
echo '{"cost_usd":"$(rm -rf /) <b>","capped":true,"cap_usd":"x","input_tokens":"y"}' > "$base/evil.cost"
re="$("$REPORT" "$base/res.json" deepseek/test-model openrouter "$base/evil.cost")"
printf '%s\n' "$re" | grep -q -F -- 'rm -rf' && fail "text from the cost file reached the comment"
pass "report: the real cost first, the client estimate labeled, a capped run reported, the file untrusted"

# ---- the workflow wires the meter: prices before the agent, the stop pid, claude's own cap at 50
WF="$here/../.github/workflows/agent-build.yml"
grep -E '^[[:space:]]+max_cost_usd:' "$WF" > /dev/null || fail "the workflow has no max_cost_usd input"
grep -A3 -E '^      max_cost_usd:' "$WF" | grep -q 'default: 2' || fail "max_cost_usd does not default to 2"
grep -q 'agent-build-prices.sh' "$WF" || fail "the workflow never reads the prices"
grep -q 'AGENT_PRICES_FILE' "$WF" && grep -q 'AGENT_COST_CAP_USD' "$WF" && grep -q 'AGENT_STOP_PID_FILE' "$WF" || fail "the meter's environment is not set"
grep -q 'echo "\$\$" > "\$0"; exec' "$WF" || fail "the process id of the claude run is not recorded"
grep -q 'MAX_BUDGET_USD=50' "$WF" || fail "claude's own cap is not lifted for an openrouter run"
grep -q 'MAX_COST_USD' "$here/agent-build-gate.sh" || fail "the gate does not validate max_cost_usd"
pass "workflow: prices, cap, stop id and claude's own cap are wired"

echo "all agent-build-cost tests passed ($base)"
