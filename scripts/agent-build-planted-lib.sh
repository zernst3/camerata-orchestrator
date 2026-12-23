#!/usr/bin/env bash
# The one rule for "a Claude Code instruction or config file" (#1531), sourced by
# agent-build-check.sh (the publish side) and agent-build-planted.sh (the warm loop, before its
# critic starts). Do not run it. Kept to bash 3.2.
#
#   agent_build_is_planted_path <path>   returns 0 when the path is one
#
# A later Claude run without --bare loads CLAUDE.md, CLAUDE.local.md and .mcp.json from its working
# folder, its parents and the folders it reads, AGENTS.md the same way when no CLAUDE.md sits beside
# it (2.1.354, shown by scripts/test-agent-build-isolation.sh) and skills from a nested .claude
# folder, so neither a commit nor a working tree may add or change one anywhere. Letter case is
# ignored (a case-insensitive disk folds it). Only the exact name counts: claude.md.txt or
# myCLAUDE.md is loaded by nothing.
agent_build_is_planted_path() {
  local lp
  lp="$(printf '%s' "$1" | tr '[:upper:]' '[:lower:]')"
  case "$lp" in
    claude.md | */claude.md | claude.local.md | */claude.local.md | agents.md | */agents.md | .mcp.json | */.mcp.json | .claude | .claude/* | */.claude | */.claude/*)
      return 0 ;;
  esac
  return 1
}
