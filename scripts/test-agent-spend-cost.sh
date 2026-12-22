#!/usr/bin/env bash
# script-test-runner: linux
# Tests for the price table (ci/spend/prices.json) and the cost math (scripts/agent-spend-cost.sh).
# The numbers are worked by hand in the comments. Kept to bash 3.2.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
. "$here/test-agent-spend-common.sh"
COST="$here/agent-spend-cost.sh"
PRICES="$repo_root/ci/spend/prices.json"
base="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/agent-spend-cost.XXXXXX")" && pwd -P)"

# every required model id has a price row (fails if any of the nine rows is missing or has no source or read date)
[ -f "$PRICES" ] || fail "every required model id has a price row: ci/spend/prices.json does not exist"
for id in claude-fable-5-2 claude-opus-5-6 claude-opus-5-5 claude-sonnet-5-6 claude-sonnet-5-5 claude-haiku-5-5; do
  jq -e --arg id "$id" '.anthropic[$id] | (.input|type=="number") and (.cache_write_5m|type=="number") and (.cache_write_1h|type=="number") and (.cache_read|type=="number") and (.output|type=="number") and (.source|type=="string" and length>0) and (.read|test("^[0-9]{4}-[0-9]{2}-[0-9]{2}$"))' "$PRICES" > /dev/null \
    || fail "every required model id has a price row: anthropic $id is missing, incomplete or has no source or read date"
done
for id in deepseek/deepseek-v4.1-flash-1214 deepseek/deepseek-v4.1-flash deepseek/deepseek-v4.1-flash-1017; do
  jq -e --arg id "$id" '.openrouter[$id] | (.input|type=="number") and (.cache_read|type=="number") and (.output|type=="number") and (.source|type=="string" and length>0) and (.read|test("^[0-9]{4}-[0-9]{2}-[0-9]{2}$"))' "$PRICES" > /dev/null \
    || fail "every required model id has a price row: openrouter $id is missing, incomplete or has no source or read date"
done
# the Haiku row carries the higher tier (prompts over 100000 tokens)
jq -e '.anthropic["claude-haiku-5-5"] | .input == 0.5 and .cache_write_5m == 0.625 and .cache_write_1h == 1 and .cache_read == 0.05 and .output == 2.5' "$PRICES" > /dev/null \
  || fail "the Haiku row is not the over 100000 token tier"
pass "every required model id has a price row"

# price math: a DeepSeek session. 1,000,000 input at 0.034 = 0.034; 2,000,000 cache read at 0.0165 = 0.033;
# 500,000 output at 0.60 = 0.30; 100,000 cache write charged at the input price 0.034 = 0.0034.
# Total 0.3704 dollars, rounded UP to the next cent = 38.
cat > "$base/ds.json" <<'JSON'
{"subtype":"success","modelUsage":{"deepseek/deepseek-v4.1-flash-1214":{"inputTokens":1000000,"outputTokens":500000,"cacheReadInputTokens":2000000,"cacheCreationInputTokens":100000,"costUSD":99}}}
JSON
out="$("$COST" openrouter deepseek/deepseek-v4.1-flash-1214 "$base/ds.json")" || fail "price math: a DeepSeek session: the script failed"
[ "$(printf '%s' "$out" | jq -r '.cost_cents')" = 38 ] || fail "price math: a DeepSeek session: expected 38 cents, got: $out"
[ "$(printf '%s' "$out" | jq -r '.ok')" = true ] || fail "price math: a DeepSeek session: not ok: $out"
pass "price math: a DeepSeek session"

# price math: a Claude session with cache tokens (Sonnet 5.5). 1,000,000 input at 2 = 2.00; 100,000 output at 10 = 1.00;
# 3,000,000 cache read at 0.10 = 0.30; 200,000 cache write with no 5 minute and 1 hour split charged at the 1 hour price 4 = 0.80.
# Total 4.10 dollars = 410 cents. The client's own costUSD (99) is ignored.
cat > "$base/cl.json" <<'JSON'
{"subtype":"success","total_cost_usd":99,"modelUsage":{"claude-sonnet-5-5":{"inputTokens":1000000,"outputTokens":100000,"cacheReadInputTokens":3000000,"cacheCreationInputTokens":200000,"costUSD":99}}}
JSON
out="$("$COST" anthropic claude-sonnet-5-5 "$base/cl.json")" || fail "price math: a Claude session with cache tokens: the script failed"
[ "$(printf '%s' "$out" | jq -r '.cost_cents')" = 410 ] || fail "price math: a Claude session with cache tokens: expected 410 cents, got: $out"
pass "price math: a Claude session with cache tokens"

# cache writes with no 5 minute and 1 hour split are charged at the 1 hour price: Opus 5.5, 1,000,000 cache write.
# 1 hour price 8 = 8.00 dollars = 800 cents; the 5 minute price 5 would give 500.
echo '{"modelUsage":{"claude-opus-5-5":{"inputTokens":0,"outputTokens":0,"cacheReadInputTokens":0,"cacheCreationInputTokens":1000000}}}' > "$base/cw.json"
out="$("$COST" anthropic claude-opus-5-5 "$base/cw.json")" || fail "cache write split: the script failed"
[ "$(printf '%s' "$out" | jq -r '.cost_cents')" = 800 ] || fail "cache writes with no 5 minute and 1 hour split are charged at the 1 hour price: got: $out"
pass "cache writes with no 5 minute and 1 hour split are charged at the 1 hour price"

# several models in one result (a subagent on another model): each at its own price. Sonnet 1,000,000 input = 2.00,
# Opus 1,000,000 output = 20.00: 2200 cents.
echo '{"modelUsage":{"claude-sonnet-5-5":{"inputTokens":1000000},"claude-opus-5-5":{"outputTokens":1000000}}}' > "$base/multi.json"
out="$("$COST" anthropic claude-sonnet-5-5 "$base/multi.json")"
[ "$(printf '%s' "$out" | jq -r '.cost_cents')" = 2200 ] || fail "two models: got: $out"
pass "each model in modelUsage is charged at its own price"

# no modelUsage: the usage object is the fallback, charged at the run's model. 1,000,000 input at 2 = 200 cents.
echo '{"usage":{"input_tokens":1000000,"output_tokens":0}}' > "$base/usage.json"
out="$("$COST" anthropic claude-sonnet-5-5 "$base/usage.json")"
[ "$(printf '%s' "$out" | jq -r '.cost_cents')" = 200 ] || fail "usage fallback: got: $out"
pass "usage is the fallback when modelUsage is missing"

# a model with no row: ok is true but unpriced names it; the Claude table does not price a DeepSeek slug and the reverse
echo '{"modelUsage":{"claude-unknown-9":{"inputTokens":5}}}' > "$base/unk.json"
out="$("$COST" anthropic claude-sonnet-5-5 "$base/unk.json")"
[ "$(printf '%s' "$out" | jq -r '.unpriced | length')" = 1 ] || fail "an unknown model is not listed as unpriced: $out"
out="$("$COST" openrouter deepseek/deepseek-v4.1-flash-1214 "$base/cl.json")"
[ "$(printf '%s' "$out" | jq -r '.unpriced | length')" = 1 ] || fail "a Claude model was priced from the OpenRouter table: $out"
pass "a model with no row in the provider's table is unpriced"

# untrusted JSON: strings, negatives, nulls and floats become whole non-negative numbers; no text is echoed
echo '{"modelUsage":{"claude-sonnet-5-5":{"inputTokens":"@evil","outputTokens":-5,"cacheReadInputTokens":null,"cacheCreationInputTokens":1.9}}}' > "$base/bad.json"
out="$("$COST" anthropic claude-sonnet-5-5 "$base/bad.json")" || fail "untrusted numbers: the script failed"
printf '%s' "$out" | grep -q evil && fail "untrusted text was echoed: $out"
[ "$(printf '%s' "$out" | jq -r '.tokens.input, .tokens.output, .tokens.cache_write' | tr '\n' ' ')" = "0 0 1 " ] || fail "untrusted numbers were not coerced: $out"
pass "untrusted numbers are coerced"

# unreadable results: ok is false (the caller charges the largest run)
: > "$base/empty.json"; echo 'not json' > "$base/garbage.json"
for f in "$base/empty.json" "$base/garbage.json" "$base/nonexistent.json"; do
  out="$("$COST" anthropic claude-sonnet-5-5 "$f")" || fail "unreadable result: the script failed"
  [ "$(printf '%s' "$out" | jq -r '.ok')" = false ] || fail "an unreadable result is ok: $out"
done
pass "an unreadable result is not ok"
echo "agent-spend-cost tests: all passed"
