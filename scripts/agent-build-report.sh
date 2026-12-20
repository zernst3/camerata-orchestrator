#!/usr/bin/env bash
# Prints the token and cost comment for an agent run, from Claude Code's JSON result.
#
#   scripts/agent-build-report.sh <result.json> <model> [provider [cost.json]]
#
# The JSON is UNTRUSTED: the agent runs as root on the runner and can rewrite the file. Every
# number is coerced with tonumber (anything else becomes 0) and printed as a number; the subtype is
# allowed through only as lowercase letters and underscores; the model comes from the validated
# input, not the file. No text from the file reaches the comment.
#
# Tokens come from `modelUsage` summed over every model (the whole run, subagents included); the
# plain `usage` object leaves subagents out and is the fallback. The cost is `total_cost_usd`, a
# client-side estimate, not the bill. With provider openrouter the model is a deepseek/ slug, shown
# only when it matches the gate's pattern. With no cost file the comment says the cost may be wrong
# (Claude Code prices by its own table) and that the OpenRouter key's credit limit is the money cap.
#
# With provider openrouter and a cost file (the meter's output, scripts/agent-build-progress.sh,
# #1323) the comment leads with "Cost (OpenRouter prices at run time)" as its first bullet, says
# whether the real cost cap stopped the run (a cap that was passed with the stop not sent is said
# so, never reported as a stop) and labels Claude Code's figure as Anthropic-priced and wrong for
# this model. Its closing paragraph names the metered cost, the cap and the OpenRouter dashboard as
# the bill, in place of the credit limit text. The cost file is untrusted like the result: only
# coerced numbers and booleans are used, and the stop signal is shown only as one of three fixed
# words. A capped run with no result file still reports its cost. Tested by scripts/test-agent-build-publish.sh and
# scripts/test-agent-build-cost.sh. Bash 3.2.

set -euo pipefail

[ "$#" -ge 2 ] && [ "$#" -le 4 ] || { echo "usage: $0 <result.json> <model> [provider [cost.json]]" >&2; exit 2; }
result="$1"
model="$2"
provider="${3:-anthropic}"
cost_file="${4:-}"
if [ "$provider" = openrouter ]; then
  [[ "$model" =~ ^deepseek/[a-z0-9][a-z0-9._:-]{0,80}$ ]] || model="unknown"
  model_line="${model} (via OpenRouter)"
else
  [[ "$model" =~ ^[a-z0-9.-]{1,60}$ ]] || model="unknown"
  model_line="$model"
fi

# The meter's cost lines, only for openrouter and only from a cost file that is an object.
cost_lines=""
if [ "$provider" = openrouter ] && [ -s "$cost_file" ] && jq -e 'type == "object"' "$cost_file" > /dev/null 2>&1; then
  cost_lines="$(jq -r '
    def num: ((tonumber? // 0) | if . < 0 then 0 else . end);
    def money: (num * 100 | round) as $c | "\($c / 100 | floor).\(($c % 100) | tostring | if length < 2 then "0" + . else . end)";
    (if .stop_signal == "sent" then "sent" elif .stop_signal == "failed" then "failed" else "no_pid" end) as $sig
    | "\n- Cost (OpenRouter prices at run time): $" + (.cost_usd | money)
    + (if .capped != true then ""
       elif $sig == "sent" then "\n- Stopped by the real cost cap of $" + (.cap_usd | money) + " (passed at message " + (((.stopped_after_message // 0) | num | floor) | tostring) + ")"
       else "\n- Passed the real cost cap of $" + (.cap_usd | money) + " at message " + (((.stopped_after_message // 0) | num | floor) | tostring) + ", but the stop was not sent (" + $sig + "). The run was not stopped by the cap." end)
  ' "$cost_file" 2> /dev/null)" || cost_lines=""
fi

if [ ! -s "$result" ] || ! jq -e 'type == "object"' "$result" > /dev/null 2>&1; then
  echo "Agent run finished with no result JSON, so there is no usage to report (model: ${model})."
  if [ -n "$cost_lines" ]; then printf '%s\n' "${cost_lines#$'\n'}"; fi
  exit 0
fi

jq -r --arg model "$model_line" --arg provider "$provider" --arg costlines "$cost_lines" '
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
    + $costlines
    + "\n- Model: " + $model
    + "\n- Input tokens: " + ($in | tostring)
    + "\n- Output tokens: " + ($out | tostring)
    + "\n- Cache read tokens: " + ($cr | tostring)
    + "\n- Cache write tokens: " + ($cw | tostring)
    + "\n- Turns: " + (((.num_turns? // 0) | tok) | tostring)
    + "\n- Cost (USD, " + (if $costlines != "" then "Anthropic-priced client estimate, wrong for this model" else "client estimate" end) + "): " + (((.total_cost_usd? // 0) | num) | tostring)
    + "\n- Result: " + $sub
    + (if $provider == "openrouter" and $costlines != ""
       then "\n\nThe first cost is metered by this workflow from each message'"'"'s token counts at the OpenRouter prices in effect at run time, and the real cost cap (input `max_cost_usd`) is checked against it. Claude Code'"'"'s own figure uses an Anthropic price table and is wrong for this model. The OpenRouter dashboard is the source for what was billed."
       elif $provider == "openrouter"
       then "\n\nThe cost shown may be wrong: Claude Code prices by its own table for Anthropic models, not for this one. The money cap for this run is the OpenRouter key'"'"'s own credit limit, and the OpenRouter dashboard is the source for what was spent."
       else "\n\nThe cost is Claude Code'"'"'s own estimate from a bundled price table, not the bill." end)
' "$result"
