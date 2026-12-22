#!/usr/bin/env bash
# Removes every cost field, at any depth, from every file of an output folder before it is uploaded.
#
#   scripts/agent-spend-strip.sh <folder>
#
# The repository is public and any signed-in user can download an artifact, so no dollar amount may be in agent-out or
# review-out: `total_cost_usd`, `costUSD` and any other JSON key with "cost" in its name (any letter case) are deleted, in
# plain JSON files and in files of one JSON value per line (stream-json). Tokens stay. The folder is the artifact COPY: the
# in-job files the warm loop budget and the ledger read are never touched.
# Fails closed: a file that is not JSON but names a cost key cannot be cleaned, so it is DELETED (it is not uploaded) and the
# step fails with an ::error:: that names the file, never the value. A missing folder fails. Git bundles are skipped (binary,
# no JSON). Tested by scripts/test-agent-spend-strip.sh. Kept to bash 3.2.

set -uo pipefail
[ "$#" -eq 1 ] || { echo "usage: $0 <folder>" >&2; exit 2; }
dir="$1"
[ -d "$dir" ] || { echo "::error::agent-spend-strip: ${dir##*/} is missing, so nothing was cleaned"; exit 1; }
tmp="$(mktemp "${TMPDIR:-/tmp}/spend-strip.XXXXXX")" || exit 1
trap 'rm -f "$tmp"' EXIT
bad=0
while IFS= read -r -d '' f; do
  case "$f" in *.bundle) continue ;; esac
  [ -s "$f" ] || continue
  if jq -c 'walk(if type == "object" then with_entries(select(.key | test("cost"; "i") | not)) else . end)' "$f" > "$tmp" 2> /dev/null; then
    cat "$tmp" > "$f" || { rm -f "$f"; echo "::error::agent-spend-strip: could not rewrite ${f#"$dir"/}; it is not uploaded"; bad=1; }
  elif grep -qiE 'total_cost_usd|costUSD|cost_usd|"[A-Za-z_]*cost[A-Za-z_]*"[[:space:]]*:' "$f" 2> /dev/null; then
    rm -f "$f"
    echo "::error::agent-spend-strip: ${f#"$dir"/} names a cost field and is not JSON, so it could not be cleaned; it is not uploaded"
    bad=1
  fi
done < <(find "$dir" -type f -print0)
exit "$bad"
