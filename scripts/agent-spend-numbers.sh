#!/usr/bin/env bash
# Writes the numbers-only spend file of one claude session: the token counts per model and nothing else.
#
#   scripts/agent-spend-numbers.sh <result.json> <dest>
#
# Input is a session's result JSON (untrusted, maybe truncated, maybe missing). Output is `{modelUsage, usage}` with only the four
# token counts per model: no cost field, no text, no dollar amount, so the strip leaves it alone and it may be uploaded. When the
# input is missing, empty, truncated or not an object, <dest> is left EMPTY (it is created, then truncated) and the exit status is 0:
# an empty file is how the spend job knows a session started and left nothing readable, and charges it (ruling 4). Used by
# agent-build-collect.sh (build passes and critic runs) and by the Run the reviewer step of agent-review.yml. Bash 3.2.
set -uo pipefail
[ "$#" -eq 2 ] || { echo "usage: $0 <result.json> <dest>" >&2; exit 2; }
src="$1"; dest="$2"
: > "$dest" || exit 1
[ -s "$src" ] || exit 0
jq -c '(if type == "object" then . else {} end)
  | {modelUsage: ((.modelUsage? // {}) | if type == "object" and length > 0
                   then map_values(if type == "object" then {inputTokens, outputTokens, cacheReadInputTokens, cacheCreationInputTokens} else {} end) else null end),
     usage: ((.usage? // null) | if type == "object" then {input_tokens, output_tokens, cache_read_input_tokens, cache_creation_input_tokens} else null end)}
  | with_entries(select(.value != null)) | select(length > 0)' "$src" > "$dest" 2> /dev/null || : > "$dest"
exit 0
