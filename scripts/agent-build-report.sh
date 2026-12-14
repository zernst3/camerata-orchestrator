#!/usr/bin/env bash
# Prints the token and cost comment for an agent run, from Claude Code's JSON result.
#
#   scripts/agent-build-report.sh <result.json> <model>
#
# Tokens come from `modelUsage` summed over every model (the whole run, subagents included);
# the plain `usage` object leaves subagents out and is the fallback when modelUsage is absent.
# The cost is `total_cost_usd`, which Claude Code computes on the client: an estimate, not the
# bill. Tested by scripts/test-agent-build-publish.sh. Kept to bash 3.2.

set -euo pipefail

[ "$#" -eq 2 ] || { echo "usage: $0 <result.json> <model>" >&2; exit 2; }
result="$1"
model="$2"

if [ ! -s "$result" ] || ! jq -e . "$result" > /dev/null 2>&1; then
  echo "Agent run finished with no result JSON, so there is no usage to report (model: ${model})."
  exit 0
fi

jq -r --arg model "$model" '
  def sum(f): ([.modelUsage // {} | to_entries[] | .value | f // 0] | add);
  (if (.modelUsage // {}) == {} then null else true end) as $mu
  | (if $mu then sum(.inputTokens) else (.usage.input_tokens // 0) end) as $in
  | (if $mu then sum(.outputTokens) else (.usage.output_tokens // 0) end) as $out
  | (if $mu then sum(.cacheReadInputTokens) else (.usage.cache_read_input_tokens // 0) end) as $cr
  | (if $mu then sum(.cacheCreationInputTokens) else (.usage.cache_creation_input_tokens // 0) end) as $cw
  | "Agent build usage\n"
    + "\n- Model: " + $model
    + "\n- Input tokens: " + ($in | tostring)
    + "\n- Output tokens: " + ($out | tostring)
    + "\n- Cache read tokens: " + ($cr | tostring)
    + "\n- Cache write tokens: " + ($cw | tostring)
    + "\n- Turns: " + ((.num_turns // 0) | tostring)
    + "\n- Cost (USD, client estimate): " + ((.total_cost_usd // 0) | tostring)
    + "\n- Result: " + (.subtype // "unknown") + (if .is_error then " (error)" else "" end)
    + "\n\nThe cost is Claude Code'"'"'s own estimate from a bundled price table, not the bill."
' "$result"
