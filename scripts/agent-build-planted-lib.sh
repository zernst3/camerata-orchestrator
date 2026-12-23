#!/usr/bin/env bash
# The one rule for "a Claude Code instruction or config file" (#1531), sourced by
# agent-build-check.sh (the publish side) and agent-build-planted.sh (the warm loop, before its
# critic starts). Do not run it. Kept to bash 3.2.
#
#   agent_build_is_planted_path <path>   returns 0 when the path is one
#
# A later Claude run without --bare loads CLAUDE.md, CLAUDE.local.md and .mcp.json from its working
# folder, its parents and the folders it reads, AGENTS.md the same way when no CLAUDE.md sits beside
# it (2.1.345, shown by scripts/test-agent-build-isolation.sh) and skills from a nested .claude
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

# The pipeline never changes itself (owner rule, 2026-12-21): a pipeline change is built outside the
# pipeline, reviewed by Fable and merged to main. So no agent commit may touch a file the pipeline is
# made of: a workflow, a script, config or prompt that a workflow runs or reads, what those scripts
# call, their tests, and the planned names (gate-*, story-check, spend-*). Sourced by
# agent-build-check.sh; scripts/test-agent-pipeline-paths.sh proves every script a workflow runs is
# covered, so a new pipeline script cannot slip past this list.
#
#   agent_build_is_pipeline_path <path>   returns 0 when the path is one
#
# Letter case is ignored. Ordinary product work stays allowed: crates/, docs, and the owner's Mac tools
# (disk guard, sweep, scan build, visual and click-through helpers). Scripts used by both the pipeline
# and ordinary work are NOT listed here; they are named, with the reason, in
# scripts/test-agent-pipeline-paths.sh and in docs/AGENT_BUILDS.md.
agent_build_is_pipeline_path() {
  local lp
  lp="$(printf '%s' "$1" | tr '[:upper:]' '[:lower:]')"
  case "$lp" in
    .github/* | codeowners | docs/codeowners | .agent-out/*) return 0 ;;
    # the owner's own local tool, named like a gate script but run by no workflow
    scripts/gate-nextest-local.sh) return 1 ;;
    scripts/agent-* | scripts/test-agent-*) return 0 ;;
    scripts/ci-* | scripts/test-ci-*) return 0 ;;
    scripts/red-first* | scripts/test-red-first*) return 0 ;;
    scripts/in-test-image.sh | scripts/test-in-test-image* | scripts/test-test-image-pins* | scripts/test-python-bytecode* | scripts/test-workflow-*) return 0 ;;
    scripts/check-personal-paths.sh | scripts/compare-test-lists.sh) return 0 ;;
    scripts/gate-* | scripts/story-check.sh | scripts/test-story-check* | scripts/spend-* | scripts/test-spend-*) return 0 ;;
    ci/agent-* | ci/test-image/* | ci/spend/*) return 0 ;;
    # which tests a build may skip: an agent must not add its own #[ignore] to the allowlist or edit the scanner
    .config/test-ignore-allowlist.txt | crates/test-env/tests/ignore_allowlist/*) return 0 ;;
  esac
  return 1
}
