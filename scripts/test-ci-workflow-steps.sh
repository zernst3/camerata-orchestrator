#!/usr/bin/env bash
# script-test-runner: linux
# Shell test: every gate step has a runner in CI (#1258).
#
# Each `gate step <name>: <command>` line of .config/test-ignore-allowlist.txt is a command the
# release gate must run (a wall time test ignored in the normal suite). This test fails when no
# workflow under .github/workflows runs that exact command, so a new `gate step` row with no
# runner fails the build. It also checks the liveview clippy command, which the owner's Mac gate
# ran and no workflow did. And it checks that every step that installs typst has a time limit: the
# step downloads, and without one a connection that stands still holds the job for its six hours.
#
#   scripts/test-ci-workflow-steps.sh
#
# A workflow comment never counts: comment lines are dropped before the search. The command must
# sit on one line of the workflow, as the allowlist holds it. Kept to bash 3.2 (macOS), so it runs
# in script-tests.yml. Leaves nothing behind.
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
ALLOWLIST="${CI_STEPS_ALLOWLIST:-$ROOT/.config/test-ignore-allowlist.txt}"
WORKFLOWS="${CI_STEPS_WORKFLOWS:-$ROOT/.github/workflows}"

# The liveview clippy command of the Mac gate. The click-through build (feature liveview-review)
# is not linted by the workspace clippy job, which builds with default features.
LIVEVIEW_CLIPPY="cargo clippy -p camerata-ui --all-targets --features liveview-review --locked -- -D warnings"

T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
failures=0

# The workflow lines that are not comments, in one file.
code_of() {
  for f in "$WORKFLOWS"/*.yml "$WORKFLOWS"/*.yaml; do
    [ -f "$f" ] || continue
    grep -v -E '^[[:space:]]*#' "$f"
  done
}
code_of > "$T/code"

if [ ! -s "$T/code" ]; then
  echo "FAIL: no workflow files under $WORKFLOWS" >&2
  exit 1
fi

steps=0
while IFS= read -r line; do
  case "$line" in
    "gate step "*:*) ;;
    *) continue ;;
  esac
  name="${line#gate step }"
  name="${name%%:*}"
  cmd="${line#*: }"
  steps=$((steps + 1))
  if ! grep -F -q -- "$cmd" "$T/code"; then
    echo "FAIL: no workflow runs the gate step '$name': $cmd" >&2
    failures=$((failures + 1))
  fi
done < "$ALLOWLIST"

if [ "$steps" -eq 0 ]; then
  echo "FAIL: $ALLOWLIST has no 'gate step' line" >&2
  failures=$((failures + 1))
fi

if ! grep -F -q -- "$LIVEVIEW_CLIPPY" "$T/code"; then
  echo "FAIL: no workflow runs the liveview clippy command: $LIVEVIEW_CLIPPY" >&2
  failures=$((failures + 1))
fi

# A step begins at "- ". Its lines are read whole before it is judged.
awk '
  function judge() { if (installs) { n++; if (!limited) print step } installs = limited = 0 }
  /^ *- / { judge(); step = $0 }
  /run:.*ci-install-typst\.sh/ { installs = 1 }
  /^ *(- )?timeout-minutes: *[0-9]+ *$/ { limited = 1 }
  END { judge(); print n + 0 > counted }
' counted="$T/typst-steps" "$T/code" > "$T/without-a-limit"
typst_steps="$(cat "$T/typst-steps")"
if [ "$typst_steps" -eq 0 ]; then
  echo "FAIL: no workflow step installs typst; this check looks for nothing" >&2
  failures=$((failures + 1))
fi
if [ -s "$T/without-a-limit" ]; then
  echo "FAIL: a step that installs typst has no timeout-minutes:" >&2
  cat "$T/without-a-limit" >&2
  failures=$((failures + 1))
fi

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "test-ci-workflow-steps: $steps gate step command(s) and the liveview clippy command all have a runner, and the $typst_steps typst step(s) a time limit"
