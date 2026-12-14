#!/usr/bin/env bash
# Scans what the agent job is about to upload for the literal API key, before any upload.
#
#   SCAN_SECRET=<key> scripts/agent-build-scan.sh <out-dir> <start-sha> <branch-ref> [repo-dir]
#
# The repository is public, so an artifact can be downloaded by any GitHub user. Every file in
# <out-dir> (the bundle's source, the summary, the result JSON, the stderr tail) and every commit
# in <start-sha>..<branch-ref> (the bundle itself is compressed, so its commits are read with git)
# is searched for the key value. The key comes from the environment only and is never printed;
# grep reads it from a file descriptor, not an argument. An empty or short key fails closed.
#
# On a match it removes everything from <out-dir> except exit-code.txt and start-sha.txt, writes
# withheld.txt and replaces result.json with a numbers-only usage file (every value coerced to a
# number, no free text), then exits 1: the run is red, nothing leaked is uploaded and publish can
# still post the usage comment, saying the output was withheld.
# Tested by scripts/test-agent-build-scan.sh. Kept to bash 3.2.

set -uo pipefail

[ "$#" -ge 3 ] || { echo "usage: $0 <out-dir> <start-sha> <branch-ref> [repo-dir]" >&2; exit 2; }
out="$1"
start="$2"
branch="$3"
repo="${4:-.}"
key="${SCAN_SECRET:-}"

if [ "${#key}" -lt 12 ]; then
  echo "agent-build-scan: no usable key to scan for, so nothing is uploaded (failing closed)" >&2
  hit=1
else
  hit=0
  keyfile="$(mktemp)"
  trap 'rm -f "$keyfile"' EXIT
  chmod 600 "$keyfile"
  printf '%s\n' "$key" > "$keyfile"
  if grep -rqF -f "$keyfile" "$out" 2> /dev/null; then hit=1; fi
  if [ "$hit" -eq 0 ] && git -C "$repo" rev-parse --verify --quiet "${branch}^{commit}" > /dev/null; then
    # No -q: grep -q exits at the first match, git log then dies of SIGPIPE and pipefail would read
    # a match as "no match". The output is discarded instead.
    if git -C "$repo" log -p --no-color -m "${start}..${branch}" 2> /dev/null | grep -F -f "$keyfile" > /dev/null; then hit=1; fi
  fi
  if [ "$hit" -eq 1 ]; then
    echo "agent-build-scan: the API key value was found in the agent output; the output is withheld" >&2
  fi
fi

[ "$hit" -eq 0 ] && exit 0

# Withhold: keep only the numbers.
sanitized="$(mktemp)"
if [ -s "$out/result.json" ] && jq -e 'type == "object"' "$out/result.json" > /dev/null 2>&1; then
  jq '
    def n: ((tonumber? // 0) | if . < 0 then 0 else . end);
    def t: (try (n | floor) catch 0);
    def msum(f): ([(.modelUsage // {}) | if type == "object" then to_entries[] | .value | if type == "object" then (f | t) else 0 end else empty end] | add // 0);
    {num_turns: ((.num_turns? // 0) | t), total_cost_usd: ((.total_cost_usd? // 0) | n),
     usage: {input_tokens: ((.usage.input_tokens? // 0) | t), output_tokens: ((.usage.output_tokens? // 0) | t),
             cache_read_input_tokens: ((.usage.cache_read_input_tokens? // 0) | t),
             cache_creation_input_tokens: ((.usage.cache_creation_input_tokens? // 0) | t)},
     modelUsage: {sum: {inputTokens: msum(.inputTokens), outputTokens: msum(.outputTokens),
                        cacheReadInputTokens: msum(.cacheReadInputTokens), cacheCreationInputTokens: msum(.cacheCreationInputTokens)}}}
  ' "$out/result.json" > "$sanitized" 2> /dev/null || echo '{}' > "$sanitized"
else
  echo '{}' > "$sanitized"
fi
find "$out" -mindepth 1 ! -name exit-code.txt ! -name start-sha.txt -delete 2> /dev/null || true
mv "$sanitized" "$out/result.json"
echo "withheld" > "$out/withheld.txt"
exit 1
