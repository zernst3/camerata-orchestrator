#!/usr/bin/env bash
# Check a `check:script` story's pull request against the PO's check-spec (#1266, epic #1265).
#
#   scripts/story-check.sh <issue> <pr>
#
# Runs in a checkout that holds the PR's head commit and its base commit. Every check prints one
# line, `PASS <name>` or `FAIL <name>: <reason>`, and the script exits 0 only when all seven pass:
# spec-trust, scope, tests, red-first, nothing-weakened, docs and writing. The spec is the one
# `toml check-spec` block in the issue body; the PO's separate comment holds its SHA-256.
# `gh` is the only network tool. This wrapper stays within bash 3.2; the logic lives in
# scripts/story-check.py (Python 3.11 or newer, standard library only), like scripts/red-first.py.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"

if ! command -v python3 >/dev/null 2>&1; then
  echo "FAIL spec-trust: python3 3.11 or newer is required" >&2
  exit 1
fi
if ! python3 -c 'import sys; raise SystemExit(0 if sys.version_info >= (3, 11) else 1)' >/dev/null 2>&1; then
  echo "FAIL spec-trust: python3 3.11 or newer is required" >&2
  exit 1
fi

exec python3 -I "$here/story-check.py" "$@"
