#!/usr/bin/env bash
# Shell test: every wall time gate step has a runner in CI (#1258).
#
# Each `gate step <name>: <command>` line of .config/test-ignore-allowlist.txt that a wall time
# row names is a command the release gate must run (a wall time test ignored in the normal
# suite). This test fails when no workflow under .github/workflows runs that exact command, so
# a new wall time `gate step` row with no runner fails the build. A gate step named only by
# another permitted reason (for example a live network row) is for the local gate, which runs
# only the steps written into it by hand, so this test checks no CI runner for it. It also
# checks the liveview clippy command, which the owner's Mac gate ran and no workflow did.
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

# The gate steps that a wall time row names; only those must have a CI runner.
WALL_STEPS="$T/wall-steps"
: > "$WALL_STEPS"
while IFS= read -r line; do
  case "$line" in
    ""|"#"*) continue ;;
    "gate step "*) continue ;;
  esac
  case "$line" in
    *"# wall time (gate step "*)
      step="${line#*# wall time (gate step }"
      step="${step%%)*}"
      printf '%s\n' "$step" >> "$WALL_STEPS"
      ;;
  esac
done < "$ALLOWLIST"

steps=0
checked=0
while IFS= read -r line; do
  case "$line" in
    "gate step "*:*) ;;
    *) continue ;;
  esac
  name="${line#gate step }"
  name="${name%%:*}"
  cmd="${line#*: }"
  steps=$((steps + 1))
  if grep -F -x -q -- "$name" "$WALL_STEPS"; then
    checked=$((checked + 1))
    if ! grep -F -q -- "$cmd" "$T/code"; then
      echo "FAIL: no workflow runs the wall time gate step '$name': $cmd" >&2
      failures=$((failures + 1))
    fi
  fi
done < "$ALLOWLIST"

if [ "$steps" -eq 0 ]; then
  echo "FAIL: $ALLOWLIST has no 'gate step' line" >&2
  failures=$((failures + 1))
elif [ "$checked" -eq 0 ]; then
  echo "FAIL: $ALLOWLIST has no wall time gate step command to check" >&2
  failures=$((failures + 1))
fi

if ! grep -F -q -- "$LIVEVIEW_CLIPPY" "$T/code"; then
  echo "FAIL: no workflow runs the liveview clippy command: $LIVEVIEW_CLIPPY" >&2
  failures=$((failures + 1))
fi

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "test-ci-workflow-steps: $checked wall time gate step command(s) and the liveview clippy command all have a runner ($steps gate step command(s) total)"
