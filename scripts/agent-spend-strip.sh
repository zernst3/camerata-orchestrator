#!/usr/bin/env bash
# Removes every cost field, at any depth, from every file of an output folder before it is uploaded.
#
#   scripts/agent-spend-strip.sh <folder>
#
# The repository is public and any signed-in user can download an artifact, so no run's cost may be in agent-out or
# review-out. Three kinds of file, by name:
#   *.json, *.jsonl and *.json.pass<N> (JSON, or one JSON value per line): every key with "cost" in its name (`total_cost_usd`, `costUSD`,
#     any letter case, any depth) is deleted and the file is rewritten compactly. Tokens stay. Only these names
#     are ever parsed and rewritten: a sha or an exit code file is never reparsed.
#   prose a reviewer or developer writes (review.md, review-*.md, reply-*.md, pr-summary.md, loop-notes.md): the file is
#     NEVER deleted and never fails the step. A cost field with a value (`total_cost_usd: 0.43`, `"costUSD": "7"`,
#     `cost_usd=3`: a name with "cost" in it, a colon or an equals sign, then a number, quoted or not) has its number
#     masked, and so has every dollar amount (`$` and a number). A plain price in a review of product code is masked too
#     (the text is kept, the figure becomes [amount removed]): the stripper cannot tell a product price from a run's
#     cost, and losing a review is worse than a masked figure. A file that merely NAMES a field (no value) is untouched.
#   any other file (stderr, notes, odd names): when it shows a cost field with a value or a dollar amount it cannot be
#     cleaned, so it is DELETED (not uploaded) and the step fails with an ::error:: that names the file, never the value.
# The folder is the artifact COPY: the in-job files the warm loop budget reads are never touched, and the spend ledger reads
# only the numbers-only files of the spend/ folder (tokens, no cost field, no dollar amount), which pass through unchanged.
# A missing folder fails. Git bundles are skipped (binary). Tested by scripts/test-agent-spend-strip.sh. Kept to bash 3.2.

set -uo pipefail
[ "$#" -eq 1 ] || { echo "usage: $0 <folder>" >&2; exit 2; }
dir="$1"
[ -d "$dir" ] || { echo "::error::agent-spend-strip: ${dir##*/} is missing, so nothing was cleaned"; exit 1; }
tmp="$(mktemp "${TMPDIR:-/tmp}/spend-strip.XXXXXX")" || exit 1
trap 'rm -f "$tmp"' EXIT

# A cost field with a value, or a dollar amount (grep -E, case-insensitive).
SHOWS_COST='cost[A-Za-z_]*["'"'"']?[[:space:]]*[:=][[:space:]]*["'"'"']?[$]?[0-9]|[$][[:space:]]?[0-9]'
bad=0
while IFS= read -r -d '' f; do
  name="${f##*/}"
  rel="${f#"$dir"/}"
  case "$name" in *.bundle) continue ;; esac
  [ -s "$f" ] || continue
  case "$name" in
    *.json | *.jsonl | *.json.pass[0-9]*)
      if jq -c 'walk(if type == "object" then with_entries(select(.key | test("cost"; "i") | not)) else . end)' "$f" > "$tmp" 2> /dev/null; then
        cat "$tmp" > "$f" || { rm -f "$f"; echo "::error::agent-spend-strip: could not rewrite ${rel}; it is not uploaded"; bad=1; }
        continue
      fi
      ;;
  esac
  grep -qiE "$SHOWS_COST" "$f" 2> /dev/null || continue
  case "$name" in
    review.md | review-*.md | reply-*.md | pr-summary.md | loop-notes.md)
      # Mask in place (bracket classes, not the I flag: BSD sed has none), then check the result.
      sed -E \
        -e 's/([Cc][Oo][Ss][Tt][A-Za-z_]*["'"'"']?[[:space:]]*[:=][[:space:]]*["'"'"']?)[$]?[0-9][0-9,]*(\.[0-9]+)?/\1[amount removed]/g' \
        -e 's/[$][[:space:]]?[0-9][0-9,]*(\.[0-9]+)?/$[amount removed]/g' "$f" > "$tmp" 2> /dev/null \
        && ! grep -qiE "$SHOWS_COST" "$tmp" 2> /dev/null \
        && cat "$tmp" > "$f" && continue
      rm -f "$f"
      echo "::error::agent-spend-strip: ${rel} shows a cost and could not be masked; it is not uploaded"
      bad=1
      ;;
    *)
      rm -f "$f"
      echo "::error::agent-spend-strip: ${rel} shows a cost field with a value or a dollar amount and is not JSON, so it could not be cleaned; it is not uploaded"
      bad=1
      ;;
  esac
done < <(find "$dir" -type f -print0)
exit "$bad"
