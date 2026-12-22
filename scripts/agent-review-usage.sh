#!/usr/bin/env bash
# Prints the token comment for a review run (no dollar amount: the repository is public): sums every result-*.json in a folder (one per
# agent session) and the result.json the key scan leaves when it withholds a run, and hands the sum
# to agent-build-report.sh.
#
#   scripts/agent-review-usage.sh <results-dir> <model-id>
#
# The JSON is UNTRUSTED (see agent-build-report.sh): every number is coerced, nothing else is used.
# The subtype is `success` only when every session says so, else the first odd one, else unknown.
# Tested by scripts/test-agent-review.sh. Kept to bash 3.2.

set -uo pipefail
[ "$#" -eq 2 ] || { echo "usage: $0 <results-dir> <model-id>" >&2; exit 2; }
dir="$1"
model="$2"
here="$(cd "$(dirname "$0")" && pwd)"
merged="$(mktemp)"
trap 'rm -f "$merged"' EXIT

files="$(find "$dir" -maxdepth 1 -type f \( -name 'result-*.json' -o -name 'result.json' \) 2> /dev/null | sort)"
if [ -n "$files" ]; then
  # shellcheck disable=SC2086
  echo "$files" | tr '\n' '\0' | xargs -0 cat | jq -s '
    def n: ((tonumber? // 0) | if . < 0 then 0 else . end);
    def t: (try (n | floor) catch 0);
    def msum(f): ([(.modelUsage // {}) | if type == "object" then to_entries[] | .value | if type == "object" then (f | t) else 0 end else empty end] | add // 0);
    [.[] | select(type == "object")] as $all
    | def pick(f; g): ([$all[] | if ((.modelUsage // {}) | type == "object" and length > 0) then msum(f) else ((g // 0) | t) end] | add // 0);
    {modelUsage: {sum: {
        inputTokens: pick(.inputTokens; .usage.input_tokens?),
        outputTokens: pick(.outputTokens; .usage.output_tokens?),
        cacheReadInputTokens: pick(.cacheReadInputTokens; .usage.cache_read_input_tokens?),
        cacheCreationInputTokens: pick(.cacheCreationInputTokens; .usage.cache_creation_input_tokens?)}},
     num_turns: ([$all[] | ((.num_turns? // 0) | t)] | add // 0),
     total_cost_usd: ([$all[] | ((.total_cost_usd? // 0) | n)] | add // 0),
     subtype: (([$all[] | ((.subtype? // "") | if type == "string" and test("^[a-z_]{1,40}$") then . else "unknown" end)]) as $s
               | if ($s | length) > 0 and ($s | all(. == "success")) then "success"
                 else ([$s[] | select(. != "success")] | first // "unknown") end)}
  ' > "$merged" 2> /dev/null || : > "$merged"
fi
"$here/agent-build-report.sh" "$merged" "$model" | sed '1s/^Agent build usage$/Agent review usage/'
