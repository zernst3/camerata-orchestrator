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
grep -q 'base prompt' "$base/pout" || fail "the log does not say these are the base prices: $(cat "$base/pout")"
grep -q 'highest in a window: prompt \$0.3/M, completion \$1.2/M' "$base/pout" || fail "the log does not show the price a time window can reach: $(cat "$base/pout")"
pass "prices: read live from the list with the time windows, and logged"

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
# an override with a window bound or a price that is present but not a number at or above 0 is an odd
# list: the fallback applies, never a window read as "all day" or a price read as the base price
odd_override() { # label override-json
  printf '{"data":[{"id":"deepseek/test-model","pricing":{"prompt":"0.00000015","completion":"0.0000006","input_cache_read":"0.000000003","overrides":[%s]}}]}\n' "$2" > "$base/odd-$1.json"
  run_prices "$base/odd-$1.json" deepseek/test-model "$base/p-odd-$1.json" || fail "$1: an odd override stopped the run: $(cat "$base/pout")"
  check_fallback "$base/p-odd-$1.json" "$1"
}
odd_override textstart '{"utc_days":["monday"],"utc_start":"01:00","utc_end":400,"prompt":"0.0000003","completion":"0.0000012"}'
odd_override textend '{"utc_days":["monday"],"utc_start":100,"utc_end":"late","prompt":"0.0000003","completion":"0.0000012"}'
odd_override negstart '{"utc_days":["monday"],"utc_start":-100,"utc_end":400,"prompt":"0.0000003","completion":"0.0000012"}'
odd_override pastmidnight '{"utc_days":["monday"],"utc_start":100,"utc_end":2500,"prompt":"0.0000003","completion":"0.0000012"}'
odd_override textprice '{"utc_days":["monday"],"utc_start":100,"utc_end":400,"prompt":"free","completion":"0.0000012"}'
odd_override textcompletion '{"utc_days":["monday"],"utc_start":100,"utc_end":400,"prompt":"0.0000003","completion":"n/a"}'
odd_override negprice '{"utc_days":["monday"],"utc_start":100,"utc_end":400,"prompt":"0.0000003","completion":"-0.0000012"}'
odd_override negcache '{"utc_days":["monday"],"utc_start":100,"utc_end":400,"prompt":"0.0000003","input_cache_read":"-1"}'
odd_override nodays '{"utc_start":100,"utc_end":400,"prompt":"0.0000003","completion":"0.0000012"}'
odd_override textdays '{"utc_days":"monday","utc_start":100,"utc_end":400,"prompt":"0.0000003","completion":"0.0000012"}'
odd_override numdays '{"utc_days":["monday",3],"utc_start":100,"utc_end":400,"prompt":"0.0000003","completion":"0.0000012"}'
# a good override that leaves a price or a bound out is still live (an absent field is not an odd one)
printf '{"data":[{"id":"deepseek/test-model","pricing":{"prompt":"0.00000015","completion":"0.0000006","overrides":[{"utc_days":["saturday"],"prompt":"0.0000003"}]}}]}\n' > "$base/okpartial.json"
run_prices "$base/okpartial.json" deepseek/test-model "$base/p-okpartial.json" || fail "a partial override stopped the run"
[ "$(jq -r .source "$base/p-okpartial.json")" = live ] || fail "a partial override was refused"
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
pass "meter: the #1104-sized run prices at its off-peak amount"

meter "$WED2" "$base/s1104.jsonl" 2
[ "$(jq -r '.cost_usd' "$base/m.cost")" = 0.3474 ] || fail "the #1104 run at peak costs $(jq -r '.cost_usd' "$base/m.cost"), want 0.3474"
grep -q 'turn 10, cost \$0\.35$' "$base/m.out" || fail "the peak turn line is wrong: $(cat "$base/m.out")"
meter "$WED5" "$base/s1104.jsonl" 2
[ "$(jq -r '.cost_usd' "$base/m.cost")" = 0.1737 ] || fail "a weekday window after the peak is not priced at the base price"
pass "meter: the doubled weekday window prices at twice that, and ends on time"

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

# no pid file: the cap is still recorded, the script does not fail and the log does not claim a stop
rm -f "$base/nopid"
AGENT_STOP_PID_FILE="$base/nopid" meter "$SAT" "$base/s1104.jsonl" 0.04
[ "$(jq -r '.stop_signal' "$base/m.cost")" = no_pid ] || fail "a missing pid is not recorded: $(jq -c . "$base/m.cost")"
tail -n 1 "$base/m.out" | grep -q -E 'done: passed the real cost cap \(\$0\.05 of \$0\.04\), the stop was not sent \(no_pid\)$' || fail "the last line of a run whose stop was not sent is wrong: $(tail -n 1 "$base/m.out")"
grep -q 'stopped at the real cost cap' "$base/m.out" && fail "a run whose stop was not sent says it was stopped"
pass "cap: a missing process id is recorded and not fatal, and the last line says the stop was not sent"

# a process id that no longer exists: the signal fails, and the log says so
sleep 60 &
gone=$!
kill "$gone" 2> /dev/null; wait "$gone" 2> /dev/null || true
echo "$gone" > "$base/gonepid"
AGENT_STOP_PID_FILE="$base/gonepid" meter "$SAT" "$base/s1104.jsonl" 0.04
[ "$(jq -r '.stop_signal' "$base/m.cost")" = failed ] || fail "a stale process id is not recorded as failed: $(jq -c . "$base/m.cost")"
tail -n 1 "$base/m.out" | grep -q -E 'the stop was not sent \(failed\)$' || fail "the last line of a failed stop is wrong: $(tail -n 1 "$base/m.out")"
# the run went on to its result event: its done line is kept, and comes before the cap line
{ stream_1104; echo '{"type":"result","subtype":"success","num_turns":10,"duration_ms":60000,"total_cost_usd":15.23}'; } > "$base/scapres.jsonl"
AGENT_STOP_PID_FILE="$base/nopid" meter "$SAT" "$base/scapres.jsonl" 0.04
grep -q -E 'done: success, 10 turns, 01:00, cost \$0\.17 \(OpenRouter prices\)$' "$base/m.out" || fail "the result's done line was dropped when the stop was not sent: $(cat "$base/m.out")"
tail -n 1 "$base/m.out" | grep -q 'the stop was not sent (no_pid)$' || fail "the cap line is not last: $(tail -n 1 "$base/m.out")"
# the stop was sent: the cap line replaces the result's done line (one done line)
sleep 60 &
victim=$!
echo "$victim" > "$base/pid"
AGENT_STOP_PID_FILE="$base/pid" meter "$SAT" "$base/scapres.jsonl" 0.04
wait "$victim" 2> /dev/null || true
grep -c 'done:' "$base/m.out" | grep -qx 1 || fail "a stopped run has more than one done line: $(cat "$base/m.out")"
pass "cap: a stop that failed or was not sent is said so, and the result's done line is kept"

# the meter ignores an override price below 0 (the base price applies) and a bad cap says so
jq '.overrides = [{"utc_days":["saturday","sunday","monday","tuesday","wednesday","thursday","friday"],"utc_start":null,"utc_end":null,"prompt":-1,"completion":-1,"cache_read":-1,"cache_write":-1}]' "$base/p-live.json" > "$base/p-neg.json"
env AGENT_COST_NOW="$SAT" AGENT_PRICES_FILE="$base/p-neg.json" AGENT_COST_FILE="$base/neg.cost" "$PROGRESS" < "$base/s1104.jsonl" > /dev/null 2>&1
[ "$(jq -r '.cost_usd' "$base/neg.cost")" = 0.1737 ] || fail "a negative override price lowered the cost: $(jq -r '.cost_usd' "$base/neg.cost")"
env AGENT_COST_CAP_USD=abc AGENT_PRICES_FILE="$base/p-live.json" "$PROGRESS" < "$base/s1104.jsonl" 2>&1 > /dev/null | grep -q 'cost cap' || fail "a cap that is not a number turned the cap off without a word"
pass "meter: a negative override price is ignored and a bad cap value is said on stderr"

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
printf '%s\n' "$r" | grep -q -F -- '- Cost: metered at OpenRouter prices at run time' || fail "the report does not say the cost was metered: $r"
printf '%s\n' "$r" | grep -q -F -- 'client estimate' && fail "the wrong client estimate is posted for a metered run: $r"
old="$("$REPORT" "$base/res.json" deepseek/test-model openrouter)"
printf '%s\n' "$old" | grep -q -F -- 'metered at OpenRouter prices' && fail "a report with no cost file says the cost was metered"
# the real cost is the first line of the list, before the model
printf '%s\n' "$r" | sed -n '3p' | grep -q -F -- '- Cost: metered at OpenRouter prices' || fail "the metered cost is not the first bullet: $r"
# the closing paragraph of a metered run names the metered cost, the cap and the dashboard as the
# bill, and keeps the old "credit limit" and "may be wrong" text out
printf '%s\n' "$r" | grep -q -F -- 'metered by this workflow' || fail "a metered run has no closing paragraph naming the meter: $r"
printf '%s\n' "$r" | grep -q -F -- 'dashboard' || fail "a metered run does not name the dashboard as the bill: $r"
printf '%s\n' "$r" | grep -q -F -- 'credit limit' && fail "a metered run still says the credit limit is the money cap: $r"
printf '%s\n' "$r" | grep -q -F -- 'may be wrong' && fail "a metered run still says the cost may be wrong: $r"
printf '%s\n' "$old" | grep -q -F -- 'credit limit' || fail "a run with no cost file lost the credit limit text: $old"
# a capped run with no result event still reports its cost; the stop was sent in this one
sleep 60 &
victim=$!
echo "$victim" > "$base/pid"
AGENT_STOP_PID_FILE="$base/pid" meter "$SAT" "$base/s1104.jsonl" 0.04
wait "$victim" 2> /dev/null || true
rc="$("$REPORT" "$base/nonexistent.json" deepseek/test-model openrouter "$base/m.cost")"
printf '%s\n' "$rc" | grep -q -F -- 'metered at OpenRouter prices' || fail "a run with no result file lost its metered cost line: $rc"
printf '%s\n' "$rc" | grep -q -F -- 'Stopped by the real cost cap' || fail "a capped run does not say it was stopped by the cap: $rc"
# a capped run whose stop was not sent does not say it was stopped
AGENT_STOP_PID_FILE="$base/nopid" meter "$SAT" "$base/s1104.jsonl" 0.04
rn="$("$REPORT" "$base/res.json" deepseek/test-model openrouter "$base/m.cost")"
printf '%s\n' "$rn" | grep -q -F -- 'Stopped by the real cost cap' && fail "a run whose stop was not sent is reported as stopped: $rn"
printf '%s\n' "$rn" | grep -q -F -- 'the stop was not sent (no_pid)' || fail "a run whose stop was not sent does not say so: $rn"
printf '%s\n' "$rn" | grep -q -F -- 'The run was not stopped by the cap' || fail "the report does not warn the run kept going: $rn"
AGENT_STOP_PID_FILE="$base/gonepid" meter "$SAT" "$base/s1104.jsonl" 0.04
rf="$("$REPORT" "$base/res.json" deepseek/test-model openrouter "$base/m.cost")"
printf '%s\n' "$rf" | grep -q -F -- 'the stop was not sent (failed)' || fail "a failed stop is not reported: $rf"
# a tampered cost file cannot put text in the comment
echo '{"cost_usd":"$(rm -rf /) <b>","capped":true,"cap_usd":"x","input_tokens":"y"}' > "$base/evil.cost"
re="$("$REPORT" "$base/res.json" deepseek/test-model openrouter "$base/evil.cost")"
printf '%s\n' "$re" | grep -q -F -- 'rm -rf' && fail "text from the cost file reached the comment"
pass "report: the metered cost line first, no client estimate, a capped run reported, the file untrusted"

# ---- owner ruling: nothing the meter posts to GitHub carries a dollar or other currency figure. The
# cost is still computed, still drives the cap and still goes to the job log (checked above); only the
# usage comment is held to this. Every comment shape the meter can produce is scanned.
currency_free() { # label text
  if printf '%s\n' "$2" | grep -q -E '[$€£¥]|USD|[Dd]ollar|[Cc]ents?([^a-z]|$)|[0-9]\.[0-9]'; then
    fail "$1: the posted text has a currency figure: $(printf '%s\n' "$2" | grep -E '[$€£¥]|USD|[Dd]ollar|[Cc]ents?([^a-z]|$)|[0-9]\.[0-9]' | head -3)"
  fi
  printf '%s\n' "$2" | grep -q -F -- 'Input tokens: 430000' || [ "$3" = notokens ] || fail "$1: the token counts were dropped with the cost: $2"
}
meter "$SAT" "$base/s1104.jsonl" 2
currency_free "under the cap" "$("$REPORT" "$base/res.json" deepseek/test-model openrouter "$base/m.cost")"
printf '%s\n' "$("$REPORT" "$base/res.json" deepseek/test-model openrouter "$base/m.cost")" | grep -q -E '^- Cost: metered at OpenRouter prices' || fail "the comment does not say where the metered cost is"
sleep 60 &
victim=$!
echo "$victim" > "$base/pid"
AGENT_STOP_PID_FILE="$base/pid" meter "$SAT" "$base/s1104.jsonl" 0.04
wait "$victim" 2> /dev/null || true
currency_free "capped and stopped" "$("$REPORT" "$base/res.json" deepseek/test-model openrouter "$base/m.cost")"
currency_free "capped, no result file" "$("$REPORT" "$base/nonexistent.json" deepseek/test-model openrouter "$base/m.cost")" notokens
printf '%s\n' "$("$REPORT" "$base/res.json" deepseek/test-model openrouter "$base/m.cost")" | grep -q -F -- 'Stopped by the real cost cap (passed at message 3)' || fail "a stopped run does not say which message passed the cap"
AGENT_STOP_PID_FILE="$base/nopid" meter "$SAT" "$base/s1104.jsonl" 0.04
currency_free "capped, stop not sent" "$("$REPORT" "$base/res.json" deepseek/test-model openrouter "$base/m.cost")"
AGENT_STOP_PID_FILE="$base/gonepid" meter "$SAT" "$base/s1104.jsonl" 0.04
currency_free "capped, stop failed" "$("$REPORT" "$base/res.json" deepseek/test-model openrouter "$base/m.cost")"
echo '{"cost_usd":"$(rm -rf /) <b>","capped":true,"cap_usd":"x","input_tokens":"y","stop_signal":"sent"}' > "$base/evil2.cost"
currency_free "a tampered cost file" "$("$REPORT" "$base/res.json" deepseek/test-model openrouter "$base/evil2.cost")"
# the figures still exist where they belong: the cost file (numbers for the cap) and the job log
[ "$(jq -r '.cost_usd' "$base/m.cost")" = 0.1737 ] || fail "the cost file lost the metered cost"
grep -q -E 'turn 10, cost \$' "$base/m.out" || fail "the job log lost the cost on its turn line"
pass "posted text: no currency figure in any usage comment the meter can produce; the cost stays in the cost file and the log"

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

# ---- the docs agree with the code: the key's credit limit is the last ceiling, never the money cap
DOC="$here/../docs/AGENT_BUILDS.md"
grep -q 'That limit is the money cap' "$DOC" && fail "the docs still say the key's credit limit is the money cap"
grep -q 'the money cap for an openrouter run is the' "$DOC" && fail "the OpenRouter cost paragraph still names the credit limit as the money cap"
grep -q 'the last ceiling' "$DOC" || fail "the docs do not call the credit limit the last ceiling"
grep -q 'Cost and caps' "$DOC" || fail "the docs have no Cost and caps section"
pass "docs: the credit limit is the last ceiling and max_cost_usd is the money cap"

echo "all agent-build-cost tests passed ($base)"
