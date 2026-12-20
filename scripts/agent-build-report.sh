#!/usr/bin/env bash
# Prints the token usage comment for an agent run, from Claude Code's JSON result. The comment
# carries token counts only: no cost, no currency figure (the comment is public). The cost estimate is
# still computed and goes to stderr, which is the job log, one line starting "agent-build-report: cost".
#
#   scripts/agent-build-report.sh <result.json> <model> [provider]
#
# The JSON is UNTRUSTED: the agent runs as root on the runner and can rewrite the file. Every
# number is coerced with tonumber (anything else becomes 0) and printed as a number; the subtype is
# allowed through only as lowercase letters and underscores; the model comes from the validated
# input, not the file. No text from the file reaches the comment.
#
# Tokens come from `modelUsage` summed over every model (the whole run, subagents included); the
# plain `usage` object leaves subagents out and is the fallback. The log line reads `total_cost_usd`,
# a client-side estimate, not the bill. With provider openrouter the model is a deepseek/ slug, shown
# only when it matches the gate's pattern. Tested by scripts/test-agent-build-publish.sh. Bash 3.2.

set -euo pipefail

[ "$#" -eq 2 ] || [ "$#" -eq 3 ] || { echo "usage: $0 <result.json> <model> [provider]" >&2; exit 2; }
result="$1"
model="$2"
provider="${3:-anthropic}"
if [ "$provider" = openrouter ]; then
  [[ "$model" =~ ^deepseek/[a-z0-9][a-z0-9._:-]{0,80}$ ]] || model="unknown"
  model_line="${model} (via OpenRouter)"
else
  [[ "$model" =~ ^[a-z0-9.-]{1,60}$ ]] || model="unknown"
  model_line="$model"
fi

if [ ! -s "$result" ] || ! jq -e 'type == "object"' "$result" > /dev/null 2>&1; then
  echo "Agent run finished with no result JSON, so there is no usage to report (model: ${model})."
  exit 0
fi

# The estimate, for the job log only (a number, coerced like every other field).
jq -r '"agent-build-report: cost " + (((.total_cost_usd? // 0) | (tonumber? // 0) | if . < 0 then 0 else . end) | tostring) + " (client estimate, job log only)"' "$result" >&2 || true

jq -r --arg model "$model_line" --arg provider "$provider" '
  def num: ((tonumber? // 0) | if . < 0 then 0 else . end);
  def tok: (try (. | num | floor) catch 0);
  def sum(f): ([(.modelUsage // {}) | if type == "object" then to_entries[] | .value | if type == "object" then (f | tok) else 0 end else empty end] | add // 0);
  ((.modelUsage // {}) | type == "object" and length > 0) as $mu
  | (if $mu then sum(.inputTokens) else ((.usage.input_tokens? // 0) | tok) end) as $in
  | (if $mu then sum(.outputTokens) else ((.usage.output_tokens? // 0) | tok) end) as $out
  | (if $mu then sum(.cacheReadInputTokens) else ((.usage.cache_read_input_tokens? // 0) | tok) end) as $cr
  | (if $mu then sum(.cacheCreationInputTokens) else ((.usage.cache_creation_input_tokens? // 0) | tok) end) as $cw
  | ((.subtype? // "") | if type == "string" and test("^[a-z_]{1,40}$") then . else "unknown" end) as $sub
  | "Agent build usage\n"
    + "\n- Model: " + $model
    + "\n- Input tokens: " + ($in | tostring)
    + "\n- Output tokens: " + ($out | tostring)
    + "\n- Cache read tokens: " + ($cr | tostring)
    + "\n- Cache write tokens: " + ($cw | tostring)
    + "\n- Turns: " + (((.num_turns? // 0) | tok) | tostring)
    + "\n- Result: " + $sub
    + (if $provider == "openrouter"
       then "\n\nThis run used an OpenRouter model. The money cap for this run is the OpenRouter key'"'"'s own credit limit, and the OpenRouter dashboard is the source for what was spent."
       else "" end)
' "$result"
