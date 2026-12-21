#!/usr/bin/env bash
# Refuses a work tree that holds a planted Claude instruction or config file (#1531).
#
#   scripts/agent-build-planted.sh --record <baseline-file>   (before builder pass 1)
#   scripts/agent-build-planted.sh <start-sha> <baseline-file>  (at each check; inside the work checkout)
#
# The warm loop runs this before its critic reads the tree: a CLAUDE.md, CLAUDE.local.md,
# AGENTS.md, .mcp.json or any .claude path, at any depth and in any letter case, that the builder
# added or changed would be a prompt injection into the critic. The names come from every commit
# after <start-sha> (a file added and removed again still counts) and the uncommitted changes always
# count. Untracked files, ignored ones included, count only when they are NOT in the baseline: the
# NUL list of rule-matching untracked and ignored paths that --record wrote before builder pass 1.
# The ignored files include the trusted compile cache (work/target/test-image), whose dependencies
# may ship an AGENTS.md or a .claude folder the builder never touched; those are in the baseline, a
# file the builder creates later is not. A baseline entry the builder rewrites in place is not seen;
# it was there before the builder ran, so it is not the builder's plant. Everything is read NUL
# separated with rename detection off, so no file name can hide one. Names are matched by one bash
# `case` per path before any fork, so a gigabyte cache costs one pass, not one fork per file. The rule itself is agent-build-planted-lib.sh, the same one agent-build-check.sh applies at
# publish.
#
# Exit 0: none. Exit 1: at least one (each printed as "agent-build-planted: planted file: <path>").
# Exit 2: the check could not run; a caller treats that as a refusal too. Tested by
# scripts/test-agent-build-loop.sh. Kept to bash 3.2.

set -uo pipefail
export LC_ALL=C
here="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=agent-build-planted-lib.sh
. "$here/agent-build-planted-lib.sh"

start=""; mode=check; baseline=""
if [ "$#" -eq 2 ] && [ "$1" = "--record" ]; then
  mode=record; baseline="$2"
elif [ "$#" -eq 2 ]; then
  start="$1"; baseline="$2"
else
  echo "usage: $0 --record <baseline-file> | $0 <start-sha> <baseline-file>" >&2; exit 2
fi

# A failing git here is a failed check, never "no planted file". The git config of a work tree the
# builder wrote to is not trusted: no hooks, no external diff, no text conversion, no filters.
g() { GIT_CONFIG_NOSYSTEM=1 git -c core.hooksPath=/dev/null -c core.fsmonitor=false -c core.quotePath=false "$@"; }

# Reads a NUL list on stdin, prints (NUL separated) the paths whose name could match the rule. One
# bash `case` per path with nocasematch, no fork per path (a grep -z would be shorter, but busybox
# grep has no -z). It is a pre-filter only; agent_build_is_planted_path decides.
candidates() {
  local p
  shopt -s nocasematch
  while IFS= read -r -d '' p; do
    case "$p" in
      claude.md | */claude.md | claude.local.md | */claude.local.md | agents.md | */agents.md | .mcp.json | */.mcp.json | .claude | .claude/* | */.claude | */.claude/*)
        printf '%s\0' "$p" ;;
    esac
  done
}
# The rule-matching paths of untracked files, ignored ones included, NUL separated.
others() {
  # Both listings go to a file first: in a pipeline a failing git would be swallowed by the status
  # of `candidates`, and an empty list would read as "no planted file".
  local tmp
  tmp="$(mktemp)" || return 1
  if ! { g ls-files -z --others --exclude-standard && g ls-files -z --others --ignored --exclude-standard; } > "$tmp"; then
    rm -f "$tmp"; return 1
  fi
  candidates < "$tmp"
  rm -f "$tmp"
}
printable() { printf '%s' "$1" | tr -c '\040-\176' '?'; }

work="$(mktemp -d)" || exit 2
trap 'rm -rf "$work"' EXIT

if [ "$mode" = record ]; then
  others > "$work/b" || { echo "agent-build-planted: could not record the baseline" >&2; exit 2; }
  # Only paths the rule agrees with are kept, so the baseline holds names, never a free-form list.
  : > "$work/out"
  while IFS= read -r -d '' p; do
    agent_build_is_planted_path "$p" && printf '%s\0' "$p" >> "$work/out"
  done < "$work/b"
  mv "$work/out" "$baseline" || exit 2
  exit 0
fi

[ -f "$baseline" ] || { echo "agent-build-planted: the baseline file is missing" >&2; exit 2; }
[[ "$start" =~ ^[0-9a-f]{40}$ ]] || { echo "agent-build-planted: the start commit is not a full sha" >&2; exit 2; }
git rev-parse --verify --quiet "${start}^{commit}" > /dev/null || { echo "agent-build-planted: the start commit is not in this clone" >&2; exit 2; }

{
  g log -z --no-renames -m --no-ext-diff --no-textconv --name-only --format= "${start}..HEAD" || exit 2
  g diff -z --no-renames --no-ext-diff --no-textconv --name-only "${start}" || exit 2
} > "$work/tracked" || { echo "agent-build-planted: git could not list the changed paths" >&2; exit 2; }
others > "$work/others" || { echo "agent-build-planted: git could not list the untracked paths" >&2; exit 2; }

found=0
# Tracked changes: every one counts.
while IFS= read -r -d '' p; do
  if agent_build_is_planted_path "$p"; then
    printf 'agent-build-planted: planted file: %s\n' "$(printable "$p")" >&2
    found=1
  fi
done < <(candidates < "$work/tracked")
# Untracked and ignored files: only those not in the baseline.
while IFS= read -r -d '' p; do
  agent_build_is_planted_path "$p" || continue
  known=0
  while IFS= read -r -d '' b; do
    [ "$b" = "$p" ] && { known=1; break; }
  done < "$baseline"
  if [ "$known" -eq 0 ]; then
    printf 'agent-build-planted: planted file: %s\n' "$(printable "$p")" >&2
    found=1
  fi
done < "$work/others"
exit "$found"
