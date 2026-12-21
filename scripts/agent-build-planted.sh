#!/usr/bin/env bash
# Refuses a work tree that holds a planted Claude instruction or config file (#1531).
#
#   scripts/agent-build-planted.sh <start-sha>      (run inside the work checkout)
#
# The warm loop runs this before its critic reads the tree: a CLAUDE.md, CLAUDE.local.md,
# AGENTS.md, .mcp.json or any .claude path, at any depth and in any letter case, that the builder
# added or changed would be a prompt injection into the critic. The names come from every commit
# after <start-sha> (a file added and removed again still counts), the uncommitted changes and the
# untracked files, read NUL separated with rename detection off, so no file name can hide one. The
# rule itself is agent-build-planted-lib.sh, the same one agent-build-check.sh applies at publish.
#
# Exit 0: none. Exit 1: at least one (each printed as "agent-build-planted: planted file: <path>").
# Exit 2: the check could not run; a caller treats that as a refusal too. Tested by
# scripts/test-agent-build-loop.sh. Kept to bash 3.2.

set -uo pipefail
export LC_ALL=C
here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=agent-build-planted-lib.sh
. "$here/agent-build-planted-lib.sh"

[ "$#" -eq 1 ] || { echo "usage: $0 <start-sha>" >&2; exit 2; }
start="$1"
[[ "$start" =~ ^[0-9a-f]{40}$ ]] || { echo "agent-build-planted: the start commit is not a full sha" >&2; exit 2; }
git rev-parse --verify --quiet "${start}^{commit}" > /dev/null || { echo "agent-build-planted: the start commit is not in this clone" >&2; exit 2; }

names="$(mktemp)" || exit 2
trap 'rm -f "$names"' EXIT
# A failing git here is a failed check, never "no planted file". The git config of a work tree the
# builder wrote to is not trusted: no hooks, no external diff, no text conversion, no filters.
# Ignored untracked files are listed too (--others --ignored --exclude-standard lists only those; the
# plain --others call lists the rest), so a planted file hidden by .gitignore cannot pass.
g() { GIT_CONFIG_NOSYSTEM=1 git -c core.hooksPath=/dev/null -c core.fsmonitor=false -c core.quotePath=false "$@"; }
{
  g log -z --no-renames -m --no-ext-diff --no-textconv --name-only --format= "${start}..HEAD" || exit 2
  g diff -z --no-renames --no-ext-diff --no-textconv --name-only "${start}" || exit 2
  g ls-files -z --others --exclude-standard || exit 2
  g ls-files -z --others --ignored --exclude-standard || exit 2
} > "$names" || { echo "agent-build-planted: git could not list the changed paths" >&2; exit 2; }

found=0
while IFS= read -r -d '' p; do
  if agent_build_is_planted_path "$p"; then
    printf 'agent-build-planted: planted file: %s\n' "$(printf '%s' "$p" | tr -c '\040-\176' '?')" >&2
    found=1
  fi
done < "$names"
exit "$found"
