#!/usr/bin/env bash
# Scans what the agent job is about to upload for the literal API key, before any upload.
#
#   SCAN_SECRET=<key> scripts/agent-build-scan.sh <out-dir> <start-sha> <branch-ref> [repo-dir]
#
# The repository is public, so an artifact can be downloaded by any GitHub user. Every file in
# <out-dir> and every git object in <start-sha>..<branch-ref> is searched for the key value. The
# objects are read RAW (rev-list --objects into cat-file --batch, searched with grep -a), so binary
# files, files with a diff attribute, tree entries and author and committer names are covered and no
# agent-set textconv or diff driver runs. The key comes from the environment only and is never
# printed; grep reads it from a file, not an argument. One trailing newline or carriage return on
# the secret is stripped. With SCAN_ENCODED=true (agent-review) the encoded forms are searched too.
# The scan catches accidents (a key pasted into a log, a file or a commit
# message), not a deliberate leak: an agent with Bash and network could send the key out another way.
#
# FAIL CLOSED: only a clean "no match" (grep exit 1) counts as clean. A grep error, a git failure, a
# failed mktemp, an empty or short key all count as a hit.
#
# On a hit it removes everything from <out-dir> except exit-code.txt and start-sha.txt (rewritten to
# validated values), writes withheld.txt and replaces result.json with a numbers-only usage file,
# then exits 1. Explicit outputs for the workflow (to $GITHUB_OUTPUT when set): clean=true on a
# clean scan, withheld=true once the withhold is done. A scan that dies writes neither, and the
# upload step is gated on them.
# Tested by scripts/test-agent-build-scan.sh. Kept to bash 3.2.

set -uo pipefail

# A refs/replace ref makes cat-file read a different object than the bundle carries.
export GIT_NO_REPLACE_OBJECTS=1

[ "$#" -ge 3 ] || { echo "usage: $0 <out-dir> <start-sha> <branch-ref> [repo-dir]" >&2; exit 2; }
out="$1"
start="$2"
branch="$3"
repo="${4:-.}"
key="${SCAN_SECRET:-}"
# One trailing newline or carriage return pair must not defeat the search.
while [ -n "$key" ]; do
  case "$key" in
    *$'\n') key="${key%$'\n'}" ;;
    *$'\r') key="${key%$'\r'}" ;;
    *) break ;;
  esac
done

emit() { [ -z "${GITHUB_OUTPUT:-}" ] || echo "$1" >> "$GITHUB_OUTPUT"; }

cause=unfinished   # found (the key matched) or unfinished (the scan could not complete)
hit=1          # fail closed: a hit until a clean "no match" proves otherwise
tmpdir=""
scan_all() {
  [ "${#key}" -ge 12 ] || { echo "agent-build-scan: no usable key to scan for (failing closed)" >&2; return 1; }
  tmpdir="$(mktemp -d)" || return 1
  local keyfile="$tmpdir/key" rc
  ( umask 077; printf '%s\n' "$key" > "$keyfile" ) || return 1

  # Symlinks inside the folder are followed (find -L; upload-artifact may follow them too), and the
  # files are read as one stream, so no grep flag differs between macOS and Linux. A find error (a
  # symlink loop) is a hit.
  find -L "$out" -type f -exec cat {} + > "$tmpdir/files" 2> /dev/null || return 1
  grep -aF -f "$keyfile" "$tmpdir/files" > /dev/null 2>&1
  rc=$?
  if [ "$rc" -eq 0 ]; then cause=found; return 1; fi
  [ "$rc" -eq 1 ] || return 1                       # anything else is an error: a hit
  # agent-review sets SCAN_ENCODED=true: also look for the key reversed, in base64 or hex, or with
  # characters between (scripts/agent-review-scan-encoded.sh; it prints one fixed line, never the key).
  if [ "${SCAN_ENCODED:-}" = true ]; then
    SCAN_SECRET="$key" "$(dirname "$0")/agent-review-scan-encoded.sh" "$out" 2> /dev/null
    rc=$?
    if [ "$rc" -eq 1 ]; then cause=found; return 1; fi
    [ "$rc" -eq 0 ] || return 1
  fi

  git -C "$repo" rev-parse --verify --quiet "${branch}^{commit}" > /dev/null 2>&1
  rc=$?
  if [ "$rc" -eq 1 ]; then return 0; fi             # no agent branch: no commits to scan
  [ "$rc" -eq 0 ] || return 1
  git -C "$repo" rev-list --objects "${start}..${branch}" > "$tmpdir/objs" 2> /dev/null || return 1
  cut -d' ' -f1 < "$tmpdir/objs" > "$tmpdir/shas" || return 1
  git -C "$repo" cat-file --batch < "$tmpdir/shas" > "$tmpdir/dump" 2> /dev/null || return 1
  grep -aF -f "$keyfile" "$tmpdir/dump" > /dev/null 2>&1
  rc=$?
  if [ "$rc" -eq 0 ]; then cause=found; return 1; fi
  [ "$rc" -eq 1 ] || return 1
  return 0
}
if scan_all; then hit=0; fi
unset SCAN_SECRET
key=""
[ -z "$tmpdir" ] || rm -rf "$tmpdir"

if [ "$hit" -eq 0 ]; then
  emit "clean=true"
  exit 0
fi
echo "agent-build-scan: the key was found or the scan could not finish; the output is withheld" >&2

# Withhold: keep only validated numbers.
code="$(head -c 8 "$out/exit-code.txt" 2> /dev/null | tr -d '\n\r')"
[[ "$code" =~ ^[0-9]{1,3}$ ]] || code=999
sha="$(head -c 64 "$out/start-sha.txt" 2> /dev/null | tr -d '\n\r')"
[[ "$sha" =~ ^[0-9a-f]{40}$ ]] || sha=""
sanitized="$(mktemp)" || sanitized="$out.sanitized"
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
find "$out" -mindepth 1 -delete 2> /dev/null || true
# Only a really empty folder may be reported as withheld; otherwise emit nothing (upload stays blocked).
if [ -n "$(find "$out" -mindepth 1 2> /dev/null | head -n 1)" ]; then
  echo "agent-build-scan: the output folder could not be emptied; nothing is uploaded" >&2
  exit 1
fi
mkdir -p "$out" || exit 1
mv "$sanitized" "$out/result.json" || exit 1
printf '%s' "$code" > "$out/exit-code.txt" || exit 1
printf '%s' "$sha" > "$out/start-sha.txt" || exit 1
printf '%s\n' "$cause" > "$out/withheld.txt" || exit 1
emit "withheld=true"
exit 1
