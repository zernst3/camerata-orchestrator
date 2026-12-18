#!/usr/bin/env bash
# Shell test for scripts/visual-approve.sh and scripts/visual-check.sh (#1105, story 1b).
#
# The test image sets CAMERATA_TEST_IMAGE (ci/test-image/Dockerfile); the baselines' source of truth
# is that image, so:
#   - visual-approve.sh refuses outside it: it prints where approval runs, exits non-zero and never
#     starts cargo (fail closed, the same way the Chrome version check refuses a mismatch);
#   - visual-check.sh still runs outside it, and labels its result "debugging aid, not a gate
#     result", on success and on failure alike, and keeps the check's own exit status;
#   - inside the image neither script adds anything to what it did before.
#
# cargo is a stub on PATH that records its arguments, so no Chrome and no build run.
#
#   scripts/test-visual-scripts.sh
#
# Leaves nothing behind. Kept to bash 3.2 (macOS).
set -u
here="$(cd "$(dirname "$0")" && pwd)"
APPROVE="${VISUAL_APPROVE_SCRIPT:-$here/visual-approve.sh}"
CHECK="${VISUAL_CHECK_SCRIPT:-$here/visual-check.sh}"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
failures=0
scenario=""
fail() {
  echo "FAIL [$scenario]: $1" >&2
  echo "--- output ---" >&2
  cat "$T/out" >&2
  echo "--------------" >&2
  failures=$((failures + 1))
}

mkdir -p "$T/bin"
cat > "$T/bin/cargo" <<'STUB'
#!/usr/bin/env bash
echo "cargo $*" >> "$STUB_LOG"
exit "${STUB_CARGO_EXIT:-0}"
STUB
chmod +x "$T/bin/cargo"

# run <scenario> <script> <marker: unset|empty|set> <cargo exit>
run() {
  scenario="$1"
  : > "$T/log"
  case "$3" in
    unset) prefix=(env -u CAMERATA_TEST_IMAGE) ;;
    empty) prefix=(env CAMERATA_TEST_IMAGE=) ;;
    set) prefix=(env CAMERATA_TEST_IMAGE=0123456789abcdef) ;;
  esac
  "${prefix[@]}" PATH="$T/bin:$PATH" STUB_LOG="$T/log" STUB_CARGO_EXIT="$4" \
    bash "$2" > "$T/out" 2>&1 < /dev/null
  status=$?
}

cargo_calls() { wc -l < "$T/log" | tr -d ' '; }

# 1. approval outside the image: refused, with the place to run it, and cargo never starts.
for mk in unset empty; do
  run "approve, marker $mk" "$APPROVE" "$mk" 0
  [ "$status" -ne 0 ] || fail "approval outside the image must exit non-zero, got $status"
  [ "$(cargo_calls)" = 0 ] || fail "approval outside the image started cargo: $(cat "$T/log")"
  grep -q "scripts/in-test-image.sh run scripts/visual-approve.sh" "$T/out" \
    || fail "the refusal must say where approval runs (scripts/in-test-image.sh run scripts/visual-approve.sh)"
  grep -qi "refus" "$T/out" || fail "the refusal must say it refuses"
done

# 2. approval inside the image: cargo runs the approve test, and the script says nothing extra.
run "approve, inside the image" "$APPROVE" set 0
[ "$status" -eq 0 ] || fail "approval inside the image must succeed, got $status"
grep -q "visual_approve" "$T/log" || fail "approval inside the image must run the visual_approve test: $(cat "$T/log")"
if grep -qi "refus" "$T/out"; then fail "approval inside the image must not refuse"; fi
run "approve, inside the image, cargo fails" "$APPROVE" set 3
[ "$status" -eq 3 ] || fail "approval must keep cargo's exit status 3, got $status"

# 3. check outside the image: still runs, labelled, whatever its result.
for mk in unset empty; do
  run "check, marker $mk, passes" "$CHECK" "$mk" 0
  [ "$status" -eq 0 ] || fail "check outside the image must keep its own status 0, got $status"
  [ "$(cargo_calls)" = 1 ] || fail "check outside the image must still run cargo once: $(cat "$T/log")"
  grep -q "debugging aid, not a gate result" "$T/out" || fail "a passing check outside the image must carry the label"
  run "check, marker $mk, fails" "$CHECK" "$mk" 101
  [ "$status" -eq 101 ] || fail "check outside the image must keep its own status 101, got $status"
  grep -q "debugging aid, not a gate result" "$T/out" || fail "a failing check outside the image must carry the label"
done

# 4. check inside the image: its result is a gate result, no label.
run "check, inside the image" "$CHECK" set 0
[ "$status" -eq 0 ] || fail "check inside the image must succeed, got $status"
[ "$(cargo_calls)" = 1 ] || fail "check inside the image must run cargo once: $(cat "$T/log")"
if grep -q "debugging aid" "$T/out"; then fail "a check inside the image must not be labelled a debugging aid"; fi
run "check, inside the image, fails" "$CHECK" set 101
[ "$status" -eq 101 ] || fail "check inside the image must keep its own status 101, got $status"

# 5. BASELINE_SOURCE: the release gate reads it to know the visual check runs in the image. It is in
# the repository with a comment line and the one line `test-image`, and an approval in the image
# keeps it so (an approval into another folder leaves it alone).
source_file="$here/../crates/ui/tests/visual/BASELINE_SOURCE"
want_comment="# The visual baselines are rendered in the pinned test container (#1105 1b); run the visual check inside it, never natively."
scenario="baseline source file"
: > "$T/out"
[ -f "$source_file" ] || fail "crates/ui/tests/visual/BASELINE_SOURCE is missing"
[ "$(grep -vc '^#' "$source_file")" = 1 ] || fail "BASELINE_SOURCE must hold exactly one line besides comments"
[ "$(grep -v '^#' "$source_file")" = "test-image" ] || fail "BASELINE_SOURCE must hold the line test-image"
[ "$(head -n 1 "$source_file")" = "$want_comment" ] || fail "BASELINE_SOURCE must start with the comment line naming the test container"
cp "$source_file" "$T/source.before"
run "approve in the image keeps BASELINE_SOURCE" "$APPROVE" set 0
cmp -s "$source_file" "$T/source.before" || fail "approval in the image changed BASELINE_SOURCE"
printf 'native\n' > "$source_file"
run "approve in the image restores BASELINE_SOURCE" "$APPROVE" set 0
[ "$(grep -v '^#' "$source_file")" = "test-image" ] || fail "approval in the image must write test-image into BASELINE_SOURCE"
cp "$T/source.before" "$source_file"
printf 'native\n' > "$source_file"
scenario="approve into another folder leaves BASELINE_SOURCE"
: > "$T/log"
env CAMERATA_TEST_IMAGE=0123456789abcdef CAMERATA_VISUAL_BASELINES="$T/other" PATH="$T/bin:$PATH" \
  STUB_LOG="$T/log" bash "$APPROVE" > "$T/out" 2>&1 < /dev/null
[ "$(cat "$source_file")" = "native" ] || fail "an approval into another folder must leave BASELINE_SOURCE alone"
cp "$T/source.before" "$source_file"
cmp -s "$source_file" "$T/source.before" || fail "the test did not restore BASELINE_SOURCE"

if [ "$failures" -ne 0 ]; then
  echo "test-visual-scripts: $failures failure(s)" >&2
  exit 1
fi
echo "test-visual-scripts: all scenarios passed"
