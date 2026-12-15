#!/usr/bin/env bash
# Shell test for scripts/ci-visual-linux.sh (#1105). The approve and check commands are stubbed
# through CI_VISUAL_APPROVE and CI_VISUAL_CHECK, so no Chrome runs. It proves the script gives
# both of them the Linux baseline folder (never the committed macOS set), approves before it
# checks, starts from an empty folder, tells a failure apart in its summary and exits with the
# check's own status (the workflow step, not this script, makes the step report only).
#
#   scripts/test-ci-visual-linux.sh              # tests scripts/ci-visual-linux.sh
#   scripts/test-ci-visual-linux.sh <script>     # tests another copy
#
# Leaves nothing behind. Kept to bash 3.2 (macOS).
set -u
SCRIPT="${1:-$(cd "$(dirname "$0")" && pwd)/ci-visual-linux.sh}"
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

# A stub records its name, the baseline folder it saw and whether that folder was empty.
cat > "$T/stub" <<'STUB'
#!/usr/bin/env bash
name="$(basename "$0")"
count="$(ls "$CAMERATA_VISUAL_BASELINES" 2>/dev/null | wc -l | tr -d ' ')"
echo "$name dir=$CAMERATA_VISUAL_BASELINES files=$count args=$*" >> "$STUB_LOG"
if [ "$name" = approve ] && [ -z "${STUB_APPROVE_FAIL:-}" ]; then
  mkdir -p "$CAMERATA_VISUAL_BASELINES"
  echo shot > "$CAMERATA_VISUAL_BASELINES/a-1440.png"
fi
case "$name" in
  approve) exit "${STUB_APPROVE_EXIT:-0}" ;;
  check) exit "${STUB_CHECK_EXIT:-0}" ;;
esac
STUB
chmod +x "$T/stub"
mkdir -p "$T/stubs"
cp "$T/stub" "$T/stubs/approve"
cp "$T/stub" "$T/stubs/check"

# run <scenario> <approve exit> <check exit>
run() {
  scenario="$1"
  : > "$T/log"
  : > "$T/summary"
  rm -rf "$T/baselines"
  mkdir -p "$T/baselines"
  echo stale > "$T/baselines/stale-1440.png"
  CI_VISUAL_APPROVE="$T/stubs/approve" CI_VISUAL_CHECK="$T/stubs/check" \
    CAMERATA_VISUAL_BASELINES="$T/baselines" GITHUB_STEP_SUMMARY="$T/summary" \
    STUB_LOG="$T/log" STUB_APPROVE_EXIT="$2" STUB_CHECK_EXIT="$3" \
    bash "$SCRIPT" > "$T/out" 2>&1
  status=$?
}

# 1. Everything passes: approve then check, both on the Linux folder, the folder emptied first.
run passes 0 0
[ "$status" -eq 0 ] || fail "exit $status, want 0"
[ "$(sed -n 1p "$T/log" | cut -d' ' -f1)" = approve ] || fail "approve did not run first: $(cat "$T/log")"
[ "$(sed -n 2p "$T/log" | cut -d' ' -f1)" = check ] || fail "check did not run second: $(cat "$T/log")"
grep -q "^approve dir=$T/baselines files=0 args=\$" "$T/log" || fail "approve did not start from an empty folder: $(cat "$T/log")"
grep -q "^check dir=$T/baselines files=1 args=\$" "$T/log" || fail "check did not read the folder approve wrote: $(cat "$T/log")"
grep -qi "match" "$T/summary" || fail "the summary does not say the render matched"

# 2. The check fails: the script exits non-zero (the workflow step reports only) and says what failed.
run check-fails 0 101
[ "$status" -ne 0 ] || fail "exit 0 although the check failed"
grep -qi "report only" "$T/summary" || fail "the summary does not say the check is report only"
grep -qi "differ" "$T/summary" || fail "the summary does not say the render differed"

# 3. The approve step fails: no check runs against nothing, and the failure is named.
run approve-fails 1 0
[ "$status" -ne 0 ] || fail "exit 0 although the baselines could not be generated"
[ "$(grep -c '^check ' "$T/log")" -eq 0 ] || fail "check ran after approve failed"
grep -qi "could not be generated" "$T/summary" || fail "the summary does not say generation failed"

# 4. The script never reads or writes the committed macOS set: with no folder named it uses one
#    under target/, not crates/ui/tests/visual/baselines.
scenario="default-folder"
: > "$T/log"
( unset CAMERATA_VISUAL_BASELINES
  CI_VISUAL_APPROVE="$T/stubs/approve" CI_VISUAL_CHECK="$T/stubs/check" \
    GITHUB_STEP_SUMMARY="$T/summary" STUB_LOG="$T/log" bash "$SCRIPT" > "$T/out" 2>&1 )
grep -q "dir=.*/target/visual-linux-baselines " "$T/log" || fail "the default folder is not under target/: $(cat "$T/log")"
grep -q "visual/baselines" "$T/log" && fail "the committed macOS baselines were named: $(cat "$T/log")"
rm -rf "$(cd "$(dirname "$SCRIPT")/.." && pwd)/target/visual-linux-baselines"

# 5. Where cargo's target folder is moved (the test image uses target/test-image), the Linux set
#    goes beside it, where the visual test's own target_dir() writes its diffs.
scenario="follows-the-target-folder"
: > "$T/log"
( unset CAMERATA_VISUAL_BASELINES
  CARGO_TARGET_DIR="$T/elsewhere" CI_VISUAL_APPROVE="$T/stubs/approve" CI_VISUAL_CHECK="$T/stubs/check" \
    GITHUB_STEP_SUMMARY="$T/summary" STUB_LOG="$T/log" bash "$SCRIPT" > "$T/out" 2>&1 )
grep -q "dir=$T/elsewhere/visual-linux-baselines " "$T/log" || fail "the set is not beside CARGO_TARGET_DIR: $(cat "$T/log")"

# 6. A visual shard (#1105, story 2): the summary names the shard, so the run page tells the
#    shards apart; with no shard the summary does not mention one.
scenario="names-the-shard"
CAMERATA_VISUAL_SHARD=2/3 run shard-passes 0 0
grep -q "visual shard 2/3" "$T/summary" || fail "a passing shard's summary does not name it: $(cat "$T/summary")"
CAMERATA_VISUAL_SHARD=2/3 run shard-differs 0 101
grep -q "visual shard 2/3" "$T/summary" || fail "a differing shard's summary does not name it: $(cat "$T/summary")"
CAMERATA_VISUAL_SHARD=2/3 run shard-no-approve 1 0
grep -q "visual shard 2/3" "$T/summary" || fail "a shard whose approve failed does not name itself: $(cat "$T/summary")"
run no-shard 0 0
grep -q "visual shard" "$T/summary" && fail "a run with no shard names one: $(cat "$T/summary")"

# 7. A command may carry arguments (the sharded workflow sets CI_VISUAL_APPROVE to
#    "scripts/ui-shard-run.sh visual-approve"): each word is passed, not run as one file name.
scenario="commands-with-arguments"
: > "$T/log"
rm -rf "$T/baselines"; mkdir -p "$T/baselines"
CI_VISUAL_APPROVE="$T/stubs/approve visual-approve" CI_VISUAL_CHECK="$T/stubs/check visual-check --nocapture" \
  CAMERATA_VISUAL_BASELINES="$T/baselines" GITHUB_STEP_SUMMARY="$T/summary" STUB_LOG="$T/log" \
  bash "$SCRIPT" > "$T/out" 2>&1
status=$?
[ "$status" -eq 0 ] || fail "a command with arguments failed: exit $status"
grep -q "^approve .* args=visual-approve\$" "$T/log" || fail "approve was not given its argument: $(cat "$T/log")"
grep -q "^check .* args=visual-check --nocapture\$" "$T/log" || fail "check was not given its arguments: $(cat "$T/log")"

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "test-ci-visual-linux: all scenarios passed"
