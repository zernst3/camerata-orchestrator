#!/usr/bin/env bash
# Checks an agent bundle before anything of it is pushed.
#
#   scripts/agent-build-check.sh <bundle> <base-ref> <issue> <run-id> <start-sha>
#
# Run inside a clone that has <base-ref> (for example origin/feat/audit-report-export).
# <start-sha> is the base commit the agent started from, recorded by the agent job. The bundle
# must hold exactly one ref, refs/heads/agent/<issue>-<run-id> (computed here from the issue and
# run, never taken from the bundle). The start commit must be in the base's history and an
# ancestor of the bundle's tip, and the bundle may only add commits after it: the base branch is
# allowed to have moved on during the run (it often does), nothing is rewritten. There must be at
# least one commit and none, in any commit, may touch a protected path: the workflows, the
# agent-build scripts and their tests, the prompt, the test image and the two scripts the agent job runs,
# CODEOWNERS, .claude or the agent's scratch folder. Nor may one touch CLAUDE.md, CLAUDE.local.md,
# AGENTS.md, .mcp.json or a .claude folder in any folder (#1531). Matching ignores letter case, and a bundle with any
# path outside printable ASCII is refused. Paths are read NUL separated with rename detection off, so a
# rename or any file name (quotes, tabs, newlines, non-ASCII) cannot hide one.
#
# On success it fetches the tip into refs/agent-bundle/tip and prints the tip sha as the last
# line. Tested by scripts/test-agent-build-publish.sh. Kept to bash 3.2.
#
# The bundle's ref name is the agent's local branch, in every round. In a fix round (one PR per story)
# publish pushes the tip onto <base-ref>'s branch instead of a new one; that push is a plain
# fast-forward, so it also refuses a base that moved past <start-sha> during the build.

set -euo pipefail
export LC_ALL=C

[ "$#" -eq 5 ] || { echo "usage: $0 <bundle> <base-ref> <issue> <run-id> <start-sha>" >&2; exit 2; }
bundle="$1"
base_ref="$2"
issue="$3"
run_id="$4"
start="$5"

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
tip="$(git rev-parse --verify --quiet "refs/agent-bundle/tip^{commit}")" || refuse "the bundle's ref is not a commit"

[[ "$start" =~ ^[0-9a-f]{40}$ ]] || refuse "the start commit is not a full sha"
git rev-parse --verify --quiet "${start}^{commit}" > /dev/null || refuse "the start commit is not in this clone"
if ! git merge-base --is-ancestor "$start" "$base_ref"; then
  refuse "the start commit is not in the history of ${base_ref}"
fi
if ! git merge-base --is-ancestor "$start" "$tip"; then
  refuse "the bundle's history does not sit on top of the start commit"
fi
count="$(git rev-list --count "${start}..${tip}")"
[ "$count" -ge 1 ] || refuse "the bundle adds no commit"
[ "$count" -le 500 ] || refuse "the bundle adds ${count} commits, over the limit of 500"

# Every commit, and the whole range: a path added in one commit and removed in a later one still counts.
# NUL separated (-z): git then prints every name raw, with no quoting of quotes, tabs, newlines or
# backslashes. Read with a NUL-safe loop; a name with a newline stays one name.
bad=""
nonascii=""
n=0
names="$(mktemp)"
trap 'rm -f "$names"' EXIT
# A failing git here aborts the script (set -e) instead of reading as "no protected path".
{ git -c core.quotePath=false log -z --no-renames -m --name-only --format= "${start}..${tip}"
  git -c core.quotePath=false diff -z --no-renames --name-only "${start}" "${tip}"; } > "$names"
while IFS= read -r -d '' p; do
  # Matched in lower case: GitHub is case sensitive but a checkout on a case-insensitive disk is not,
  # so .GitHub/ would overwrite .github/. The report keeps the original name.
  n=$((n + 1))
  # Fail closed on anything but printable ASCII (0x20 to 0x7E, tested on bytes): a case-insensitive
  # disk also folds non-ASCII letters (long s, the Kelvin sign), which no lowercase match can see.
  case "$p" in *[!\ -~]*) nonascii="${nonascii}${n} " ;; esac
  lp="$(printf '%s' "$p" | tr '[:upper:]' '[:lower:]')"
  case "$lp" in
    .github/* | .claude | .claude/* | codeowners | docs/codeowners | scripts/agent-build* | scripts/test-agent-build* | scripts/agent-review* | scripts/test-agent-review* | scripts/red-first* | scripts/agent-autopilot* | scripts/test-agent-autopilot* | scripts/in-test-image.sh | scripts/ci-free-disk.sh | ci/agent-build/* | ci/agent-review/* | ci/test-image/* | .agent-out/*)
      bad="${bad}${p} " ;;
  esac
  # Claude Code instruction and config files, at any depth (#1531): a later Claude run without --bare
  # loads CLAUDE.md, CLAUDE.local.md and .mcp.json from its working folder, its parents and the
  # folders it reads, AGENTS.md the same way when no CLAUDE.md sits beside it (2.1.345, shown by
  # scripts/test-agent-build-isolation.sh) and skills from a nested .claude folder, so a commit may
  # not add or change one anywhere. Only the exact name counts: claude.md.txt or myCLAUDE.md is
  # loaded by nothing.
  case "$lp" in
    claude.md | */claude.md | claude.local.md | */claude.local.md | agents.md | */agents.md | .mcp.json | */.mcp.json | */.claude | */.claude/*)
      bad="${bad}${p} " ;;
  esac
done < "$names"
if [ -n "$bad" ]; then
  refuse "protected path changed: $(printf '%s' "$bad" | tr -c '\040-\176' '?')"
fi

if [ -n "$nonascii" ]; then
  refuse "a path name has a character outside plain ASCII (changed path number(s): ${nonascii% })"
fi

# Attribution (#1399). The publish script sets EXPECTED_PROVIDER and EXPECTED_TRAILER (the line from
# scripts/agent-build-trailer.sh). Every commit must END with exactly that line, and on a run that is
# not Anthropic no commit message may carry the Anthropic address. Both unset skips this check (the
# plain path check); only one set refuses.
if [ -n "${EXPECTED_PROVIDER:-}" ] || [ -n "${EXPECTED_TRAILER:-}" ]; then
  [ -n "${EXPECTED_PROVIDER:-}" ] || refuse "EXPECTED_PROVIDER is missing, so the commit trailer cannot be checked"
  [ -n "${EXPECTED_TRAILER:-}" ] || refuse "EXPECTED_TRAILER is missing, so the commit trailer cannot be checked"
  want_email=""
  if [ "$EXPECTED_PROVIDER" != anthropic ]; then
    here="$(cd "$(dirname "$0")" && pwd)"
    want_email="$("$here/agent-build-trailer.sh" author-email "$EXPECTED_PROVIDER" placeholder-model)" \
      || refuse "the expected author address for provider ${EXPECTED_PROVIDER} could not be built"
    [ -n "$want_email" ] || refuse "the expected author address is empty"
  fi
  for c in $(git rev-list "${start}..${tip}"); do
    msg="$(git log -1 --format=%B "$c")"
    if [ "$EXPECTED_PROVIDER" != anthropic ]; then
      # No pipe here: under pipefail a `printf | grep -q` of a large message reads as no match.
      lmsg="$(printf '%s' "$msg" | tr '[:upper:]' '[:lower:]')"
      case "$lmsg" in *noreply@anthropic.com*) refuse "commit ${c} carries noreply@anthropic.com on a run that is not Anthropic" ;; esac
      # No Co-Authored-By at all on a run that is not Anthropic (#1431): any address, any place in
      # the message. The expected last line is a Model: line, never a Co-Authored-By one.
      case "$lmsg" in *co-authored-by*) refuse "commit ${c} carries a Co-Authored-By trailer on a run that is not Anthropic" ;; esac
      ae="$(git log -1 --format=%ae "$c")"
      ce="$(git log -1 --format=%ce "$c")"
      case "$(printf '%s' "$ae" | tr '[:upper:]' '[:lower:]')" in *anthropic.com*) refuse "commit ${c} has an Anthropic author email on a run that is not Anthropic" ;; esac
      case "$(printf '%s' "$ce" | tr '[:upper:]' '[:lower:]')" in *anthropic.com*) refuse "commit ${c} has an Anthropic committer email on a run that is not Anthropic" ;; esac
      # Any other address is refused too (#1399 ruling 6): author and committer must be exactly the
      # one value the trailer script holds. The model id is only a placeholder for that lookup.
      [ "$ae" = "$want_email" ] || refuse "commit ${c} has an author email that is not ${want_email} on a run that is not Anthropic"
      [ "$ce" = "$want_email" ] || refuse "commit ${c} has a committer email that is not ${want_email} on a run that is not Anthropic"
    fi
    last="${msg##*$'\n'}"
    [ "$last" = "$EXPECTED_TRAILER" ] || refuse "commit ${c} does not end with the expected trailer line"
  done
fi

echo "agent-build-check: ok, ${count} commit(s) after ${start}" >&2
echo "$tip"
