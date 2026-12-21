#!/usr/bin/env bash
# script-test-runner: linux
# Text test for the triggers of .github/workflows/ci.yml: a head commit gets ONE CI run. A branch
# that matches the push list is gated by its push run, so a pull_request trigger would run the whole
# suite a second time at the same sha (queued for over an hour on the 20-job account limit,
# 2026-12-21). The trigger block must keep the push list (the drift reason), the manual dispatch
# (the agent-build publish job) and no pull_request trigger. The docs must say the same.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
W="$here/../.github/workflows/ci.yml"
D="$here/../docs/AGENT_BUILDS.md"
fail() { echo "FAIL: $1" >&2; exit 1; }

# The `on:` block: from the `on:` line to the next top-level key.
on_block="$(awk '/^on:/{f=1;next} f&&/^[a-z]/{exit} f' "$W")"
[ -n "$on_block" ] || fail "no on: block in ci.yml"
body="$(printf '%s\n' "$on_block" | grep -v '^[[:space:]]*#')"

printf '%s\n' "$body" | grep -q '^  push:' || fail "ci.yml has no push trigger"
printf '%s\n' "$body" | grep -q '^  workflow_dispatch:' || fail "ci.yml has no workflow_dispatch trigger (the publish job needs it)"
if printf '%s\n' "$body" | grep -q '^  pull_request'; then
  fail "ci.yml still triggers on pull_request: a head on a pushed branch gets two runs"
fi
flat="$(printf '%s' "$body" | tr '\n' ' ')"
for b in 'main' 'feat/\*\*' 'fix/\*\*' 'test/\*\*' 'chore/\*\*' 'docs/\*\*' 'integrate/\*\*' 'claude/\*\*'; do
  printf '%s\n' "$flat" | grep -Eq "branches:.*(\[| |\")${b}(\"|,|\])" || fail "the push list lost ${b}"
done

# The paragraph, joined onto one line so a phrase may wrap in the docs.
para="$(awk '/^\*\*One CI run per head/{f=1} f&&/^$/{exit} f' "$D" | tr '\n' ' ')"
grep -q 'One CI run per head' "$D" || fail "docs do not describe the one-run-per-head rule"
printf '%s' "$para" | grep -q 'does not trigger on `pull_request`' || fail "docs do not say ci.yml does not trigger on pull_request"
printf '%s' "$para" | grep -q '`cloud/\*\*` is no longer used' || fail "docs do not say cloud/** is no longer used"
printf '%s' "$para" | grep -q 'no pull request run' || fail "docs do not say a pull request into main has no run of its own"
if grep -q 'every push and pull request' "$W"; then
  fail "the ci.yml header still says it runs on every push and pull request"
fi
echo "ok: ci.yml gives each head one run"
