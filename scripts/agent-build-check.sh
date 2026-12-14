#!/usr/bin/env bash
# Checks an agent bundle before anything of it is pushed.
#
#   scripts/agent-build-check.sh <bundle> <base-ref> <issue> <run-id>
#
# Run inside a clone that has <base-ref> (for example origin/feat/audit-report-export). The
# bundle must hold exactly one ref, refs/heads/agent/<issue>-<run-id> (computed here from the
# issue and run, never taken from the bundle); it may not name main, feat/* or any other ref.
# Its commits must sit on top of <base-ref> (base is an ancestor of the tip: a fast-forward,
# nothing rewritten), there must be at least one, and none may touch a protected path:
# the workflows, the agent-build scripts and prompt, or the agent's scratch folder. A change
# there could widen what the next run may do, so it needs a human PR, not an agent one.
#
# On success it fetches the tip into refs/agent-bundle/tip and prints the tip sha as the last
# line. Tested by scripts/test-agent-build-publish.sh. Kept to bash 3.2.

set -euo pipefail

[ "$#" -eq 4 ] || { echo "usage: $0 <bundle> <base-ref> <issue> <run-id>" >&2; exit 2; }
bundle="$1"
base_ref="$2"
issue="$3"
run_id="$4"

refuse() {
  echo "agent-build-check: refused: $1" >&2
  exit 1
}
case "$issue" in '' | *[!0-9]*) refuse "issue is not a number" ;; esac
case "$run_id" in '' | *[!0-9]*) refuse "run id is not a number" ;; esac
[ -f "$bundle" ] || refuse "no bundle at $bundle"

expected="refs/heads/agent/${issue}-${run_id}"

heads="$(git bundle list-heads "$bundle" | awk '{ print $2 }')"
[ -n "$heads" ] || refuse "the bundle lists no ref"
if [ "$(printf '%s\n' "$heads" | wc -l | tr -d ' ')" -ne 1 ] || [ "$heads" != "$expected" ]; then
  refuse "the bundle must hold only ${expected}; it holds: $(printf '%s' "$heads" | tr '\n' ' ')"
fi

git rev-parse --verify --quiet "${base_ref}^{commit}" > /dev/null || refuse "base ref ${base_ref} is not in this clone"
git bundle verify "$bundle" > /dev/null 2>&1 || refuse "the bundle does not verify against ${base_ref} (missing prerequisite commits)"

git update-ref -d refs/agent-bundle/tip 2> /dev/null || true
git fetch --quiet "$bundle" "${expected}:refs/agent-bundle/tip"
tip="$(git rev-parse refs/agent-bundle/tip)"

if ! git merge-base --is-ancestor "$base_ref" "$tip"; then
  refuse "not a fast-forward: the bundle's commits are not on top of ${base_ref}"
fi
count="$(git rev-list --count "${base_ref}..${tip}")"
[ "$count" -ge 1 ] || refuse "the bundle adds no commit"
[ "$count" -le 500 ] || refuse "the bundle adds ${count} commits, over the limit of 500"

bad="$(git diff --name-only "${base_ref}...${tip}" | grep -E '^(\.github/|scripts/agent-build|ci/agent-build/|\.agent-out/)' || true)"
if [ -n "$bad" ]; then
  refuse "protected path changed: $(printf '%s' "$bad" | tr '\n' ' ')"
fi

echo "agent-build-check: ok, ${count} commit(s) on top of ${base_ref}" >&2
echo "$tip"
