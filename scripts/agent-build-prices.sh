#!/usr/bin/env bash
# The prices an openrouter agent build is metered with (#1323).
#
#   scripts/agent-build-prices.sh <models.json> <model-slug> <fallback.json> <out.json>
#
# <models.json> is OpenRouter's public models list (https://openrouter.ai/api/v1/models, no key),
# fetched by the workflow before this runs; it may be missing, empty or not JSON. The model's
# `pricing` gives USD per token for prompt, completion and input_cache_read (the cache write price
# is the prompt price: the list has no separate field), and `pricing.overrides` the weekday UTC
# windows with their own prices. Written to <out.json> (numbers only):
#   {source: live|fallback, model, prompt, completion, cache_read, cache_write, overrides: [...]}
# When the list cannot be read, the model is not in it or a price is not a number, the pinned
# fallback is used instead: ci/agent-build/openrouter-prices.json, the HIGHEST known price of each
# kind, with no time windows. The log line says which. A run never has no price: with neither a
# live price nor a usable fallback this exits 1 and writes nothing. Tested by
# scripts/test-agent-build-cost.sh. Needs jq. Bash 3.2.

set -uo pipefail
[ "$#" -eq 4 ] || { echo "usage: $0 <models.json> <model-slug> <fallback.json> <out.json>" >&2; exit 2; }
models="$1"
slug="$2"
fallback="$3"
out="$4"
[[ "$slug" =~ ^deepseek/[a-z0-9][a-z0-9._:-]{0,80}$ ]] || { echo "agent-build-prices: bad model slug" >&2; exit 2; }
tmp="$(mktemp)"
trap 'rm -f "$tmp" "$tmp.err"' EXIT

live() {
  [ -s "$models" ] || { echo "the models list is missing or empty"; return 1; }
  jq -e --arg model "$slug" '
    def num: if type == "number" then . elif type == "string" then (tonumber? // null) else null end;
    def okn: . != null and . >= 0;
    (first(.data[]? | select(.id == $model)) // null) as $m
    | if $m == null then error("the model is not in the list") else . end
    | ($m.pricing // {}) as $p
    | ($p.prompt | num) as $pp
    | ($p.completion | num) as $pc
    | (($p.input_cache_read | num) // $pp) as $pr
    | (($p.input_cache_write | num) // $pp) as $pw
    | if ($pp | okn) and ($pc | okn) and ($pr | okn) and ($pw | okn) then
        {source: "live", model: $model, prompt: $pp, completion: $pc, cache_read: $pr, cache_write: $pw,
         overrides: [($p.overrides // [])[] | objects
           | ((.prompt | num) // $pp) as $op
           | {utc_days: [.utc_days[]? | strings | ascii_downcase],
              utc_start: (.utc_start | num), utc_end: (.utc_end | num),
              prompt: $op, completion: ((.completion | num) // $pc),
              cache_read: ((.input_cache_read | num) // $pr),
              cache_write: ((.input_cache_write | num) // $op)}]}
      else error("a price is not a number") end
  ' "$models" > "$tmp" 2> "$tmp.err" || { echo "$(head -c 200 "$tmp.err" | tr '\n' ' ')"; return 1; }
}

if reason="$(live)"; then
  :
else
  if jq -e --arg model "$slug" '
       if ([.prompt, .completion, .cache_read, .cache_write] | all(type == "number" and . > 0))
       then {source: "fallback", model: $model, prompt: .prompt, completion: .completion,
             cache_read: .cache_read, cache_write: .cache_write, overrides: []}
       else error("the fallback has no usable price") end
     ' "$fallback" > "$tmp" 2> /dev/null; then
    echo "prices: FALLBACK for ${slug} (${reason:-no reason}): the highest known price is used, no time windows"
  else
    echo "agent-build-prices: no live price (${reason:-no reason}) and no usable fallback ${fallback}; refusing to run unmetered" >&2
    exit 1
  fi
fi
mv "$tmp" "$out"
jq -r '"prices: \(.source) for \(.model): prompt $\(.prompt * 1e6 * 1000 | round / 1000)/M, completion $\(.completion * 1e6 * 1000 | round / 1000)/M, cache read $\(.cache_read * 1e6 * 1000 | round / 1000)/M, cache write $\(.cache_write * 1e6 * 1000 | round / 1000)/M, \(.overrides | length) time windows"' "$out"
