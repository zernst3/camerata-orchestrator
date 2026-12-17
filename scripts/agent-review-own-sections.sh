#!/usr/bin/env bash
# Keeps, from one reviewer session's reply, only the sections of the PRs that session was asked for.
#
#   scripts/agent-review-own-sections.sh <reply.md> <pr> [<pr> ...]   (sections on stdout)
#
# A section starts at a line that is exactly `## PR <n>` and runs to the next `## PR ` heading. The
# heading line is kept; text before the first heading and the sections of any other PR are dropped.
# With group=false each PR has its own session: without this, session A could write a `## PR B`
# section, and if B's own session died B would be published with A's words and label. Tested by
# scripts/test-agent-review.sh. Kept to bash 3.2.

set -uo pipefail
[ "$#" -ge 2 ] || { echo "usage: $0 <reply.md> <pr>..." >&2; exit 2; }
reply="$1"
shift
wanted=" "
for n in "$@"; do
  [[ "$n" =~ ^[0-9]{1,9}$ ]] || { echo "agent-review-own-sections: '$n' is not a PR number" >&2; exit 2; }
  wanted="${wanted}## PR ${n}|"
done
[ -s "$reply" ] || exit 0
tr -d '\r' < "$reply" | awk -v wanted="$wanted" '
  /^## PR / { on = (index(wanted, " " $0 "|") > 0 || index(wanted, "|" $0 "|") > 0); }
  on { print }
'
