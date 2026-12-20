#!/usr/bin/env bash
# Splits the reviewer's review.md into one file per pull request.
#
#   scripts/agent-review-split.sh <review.md> <out-dir> <pr> [<pr> ...]
#
# A section starts at a line that is exactly `## PR <n>` and runs to the next `## PR ` heading. For
# each wanted PR the body is written to <out-dir>/pr-<n>.md (the heading line itself is dropped).
# FAIL CLOSED: a wanted PR with no section, an empty section or a section that
# scripts/agent-review-verdict.sh rejects gets NO file, is named on stderr and makes the script exit
# 1; the PRs that are fine still get their files. A heading for a PR that was not asked for is
# ignored, so the model cannot add a comment on another PR. Tested by scripts/test-agent-review.sh.
# Kept to bash 3.2.

set -uo pipefail
[ "$#" -ge 3 ] || { echo "usage: $0 <review.md> <out-dir> <pr>..." >&2; exit 2; }
review="$1"
out="$2"
shift 2
here="$(cd "$(dirname "$0")" && pwd)"
mkdir -p "$out" || exit 1
status=0
for n in "$@"; do
  [[ "$n" =~ ^[0-9]{1,9}$ ]] || { echo "agent-review-split: '$n' is not a PR number" >&2; status=1; continue; }
  file="${out}/pr-${n}.md"
  rm -f "$file"
  if [ -s "$review" ]; then
    tr -d '\r' < "$review" | awk -v want="## PR ${n}" '
      /^## PR / { on = ($0 == want); next }
      on { print }
    ' > "${file}.tmp"
  else
    : > "${file}.tmp"
  fi
  if [ -s "${file}.tmp" ] && grep -q '[^[:space:]]' "${file}.tmp" && "$here/agent-review-verdict.sh" "${file}.tmp" > /dev/null 2>&1; then
    mv "${file}.tmp" "$file"
  else
    rm -f "${file}.tmp"
    echo "agent-review-split: no usable review section for PR ${n}" >&2
    status=1
  fi
done
exit "$status"
