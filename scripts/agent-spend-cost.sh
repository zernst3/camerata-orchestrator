#!/usr/bin/env bash
# The cost of one paid session, from its result JSON and the price table in the repository.
#
#   scripts/agent-spend-cost.sh <provider> <model> <result.json>
#
# Prints ONE line of JSON: {"ok":bool,"cost_cents":N,"tokens":{input,output,cache_read,cache_write},"unpriced":[models]}.
# Claude Code's own cost figure misprices DeepSeek runs through OpenRouter by a wide margin, so it is never used:
# the cost is tokens times ci/spend/prices.json (USD per million tokens, each row with its source and read date).
#
# Tokens come from `modelUsage` per model (subagents included); `usage` is the fallback, charged at <model>, the
# model the run used. Cache writes are charged at the 1 hour price (the result JSON does not split them) for
# Claude models and at the input price for OpenRouter models (no cache write price is listed). The total is
# worked in whole units of a hundred-thousandth of a dollar per million tokens, so there is no float error, and
# is rounded UP to the next cent: an undercount fails open, an overcount only refuses a little early.
# "ok" is false when the file is missing, is not a JSON object or has no usage at all; the caller then charges the
# largest recent run (see agent-spend-append.sh). "unpriced" lists the models with no row in the provider's table.
#
# The JSON is UNTRUSTED (the agent runs as root on the runner): every number is coerced to a whole non-negative
# number and no text from the file is printed except a model name that matches a plain pattern. Bash 3.2.

set -uo pipefail
[ "$#" -eq 3 ] || { echo "usage: $0 <provider> <model> <result.json>" >&2; exit 2; }
provider="$1"; model="$2"; result="$3"
here="$(cd "$(dirname "$0")" && pwd)"
prices="${here}/../ci/spend/prices.json"
case "$provider" in anthropic | openrouter) ;; *) echo "agent-spend-cost: provider must be anthropic or openrouter" >&2; exit 2 ;; esac
[ -s "$prices" ] || { echo "agent-spend-cost: the price table is missing" >&2; exit 2; }

not_ok='{"ok":false,"cost_cents":0,"tokens":{"input":0,"output":0,"cache_read":0,"cache_write":0},"unpriced":[]}'
if [ ! -s "$result" ]; then echo "$not_ok"; exit 0; fi

jq -c --arg provider "$provider" --arg model "$model" --slurpfile prices "$prices" '
  def tok: (try ((tonumber? // 0) | if . < 0 then 0 elif . > 1e12 then 1e12 else . end | floor) catch 0);
  def p5: (. * 100000 | round);
  def name: if type == "string" and test("^[A-Za-z0-9._/:-]{1,80}$") then . else "other" end;
  if type != "object" then {ok: false, cost_cents: 0, tokens: {input: 0, output: 0, cache_read: 0, cache_write: 0}, unpriced: []}
  else
    ($prices[0][$provider] // {}) as $table
    | ((.modelUsage? // null) | if type == "object" and length > 0 then . else null end) as $mu
    | ((.usage? // null) | if type == "object" then . else null end) as $us
    | (if $mu != null then
         [$mu | to_entries[] | {model: .key, u: (.value | if type == "object" then . else {} end)}
           | {model, i: (.u.inputTokens | tok), o: (.u.outputTokens | tok), r: (.u.cacheReadInputTokens | tok), w: (.u.cacheCreationInputTokens | tok)}]
       elif $us != null then
         [{model: $model, i: ($us.input_tokens | tok), o: ($us.output_tokens | tok), r: ($us.cache_read_input_tokens | tok), w: ($us.cache_creation_input_tokens | tok)}]
       else [] end) as $rows
    | [$rows[] | . + {row: ($table[.model] // null)}] as $priced
    | ([$priced[] | select(.row == null) | .model | name] | unique) as $unpriced
    | ([$priced[] | select(.row != null)
         | (.row) as $r
         | (if $provider == "anthropic" then ($r.cache_write_1h | p5) else ($r.input | p5) end) as $wp
         | .i * ($r.input | p5) + .o * ($r.output | p5) + .r * ($r.cache_read | p5) + .w * $wp] | add // 0) as $sum
    | {ok: ($mu != null or $us != null),
       cost_cents: (($sum + 999999999) / 1000000000 | floor),
       tokens: {input: ([$rows[].i] | add // 0), output: ([$rows[].o] | add // 0),
                cache_read: ([$rows[].r] | add // 0), cache_write: ([$rows[].w] | add // 0)},
       unpriced: $unpriced}
  end' "$result" 2> /dev/null || echo "$not_ok"
