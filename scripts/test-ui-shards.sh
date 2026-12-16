#!/usr/bin/env bash
# Shell test for scripts/ui-shards.sh (#1105, story 2): the sharding of the click-throughs and the
# visual check must run every test exactly once across the shards.
#
# It proves the checks FAIL, and name the test, when
#   - a test is in no shard,
#   - a test is in two shards (or twice in one),
#   - a shard plan holds a test the binaries do not list,
#   - a test the plan gave a shard did not run, ran twice or ran without being planned,
#   - a visual state is in no shard or in two,
# and that a correct plan, a correct run and a correct state split pass. It also checks the
# plan is spread evenly and never reads an empty list as green. It also checks that the harness still reads the
# `CARGO` variable the shard runner relies on (scripts/ci-prebuilt-cargo.sh).
#
#   scripts/test-ui-shards.sh              # tests scripts/ui-shards.sh
#   scripts/test-ui-shards.sh <script>     # tests another copy
#
# Leaves nothing behind. Kept to bash 3.2 (macOS).
set -u
here="$(cd "$(dirname "$0")" && pwd)"
SCRIPT="${1:-${here}/ui-shards.sh}"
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
tab="$(printf '\t')"

# run <args...>: the script's output in $T/out and its status in $status.
run() {
  bash "$SCRIPT" "$@" > "$T/out" 2>&1
  status=$?
}
expect_ok() {
  [ "$status" -eq 0 ] || fail "$1 (exit $status, wanted 0)"
}
expect_red() {
  [ "$status" -ne 0 ] || fail "$1 (exit 0, wanted a failure)"
}
expect_says() {
  grep -Fq -- "$1" "$T/out" || fail "output does not say: $1"
}

# Seven tests in three binaries, two of them with a module path, as the real list looks.
cat > "$T/list" <<LIST
clickthrough${tab}anchor::the_detail_notice_arriving_moves_nothing
clickthrough${tab}a_press_that_lands_off_its_target_is_pressed_again
clickthrough${tab}queue_headers::collapse_all_closes_every_group
clickthrough${tab}queue_headers::review_stacked_opens_the_stack
clickthrough_pack${tab}pack_mount::the_pack_mount_lists_the_nav_tabs
clickthrough_pack${tab}support::a_seed_cannot_save_an_anthropic_key
clickthrough_fix_tier${tab}flow::the_walk_presses_the_control_named_exactly
LIST

# ── plan ──────────────────────────────────────────────────────────────────────────────────
scenario="plan: every test in exactly one shard, evenly"
run plan 3 "$T/list"
expect_ok "plan failed"
cp "$T/out" "$T/plan"
[ "$(wc -l < "$T/plan" | tr -d ' ')" -eq 7 ] || fail "plan has $(wc -l < "$T/plan") lines, wanted 7"
for s in 1 2 3; do
  n="$(awk -F'\t' -v s="$s" '$1 == s' "$T/plan" | wc -l | tr -d ' ')"
  { [ "$n" -ge 2 ] && [ "$n" -le 3 ]; } || fail "shard $s got $n tests, wanted 2 or 3"
done
run cover 3 "$T/list" "$T/plan"
expect_ok "cover refused the plan the planner just made"

scenario="plan: the same list gives the same plan (every shard computes it alone)"
run plan 3 "$T/list"
cmp -s "$T/out" "$T/plan" || fail "two runs of plan differ"
# The order of the list does not matter.
sort -r "$T/list" > "$T/list-reversed"
run plan 3 "$T/list-reversed"
cmp -s "$T/out" "$T/plan" || fail "plan depends on the order of the list"

scenario="plan: more shards than tests leaves some shards empty and still covers"
run plan 10 "$T/list"
expect_ok "plan 10 failed"
cp "$T/out" "$T/plan10"
run cover 10 "$T/list" "$T/plan10"
expect_ok "cover refused a plan with empty shards"

scenario="plan: an empty list is refused, never read as green"
: > "$T/empty"
run plan 3 "$T/empty"
expect_red "an empty list was planned"
expect_says "no tests"

scenario="plan: a test listed twice is refused"
cat "$T/list" "$T/list" > "$T/dup-list"
run plan 3 "$T/dup-list"
expect_red "a doubled list was planned"
expect_says "listed twice"

scenario="plan: a shard count of 0 or text is refused"
run plan 0 "$T/list"
expect_red "0 shards accepted"
run plan many "$T/list"
expect_red "'many' shards accepted"

# ── cover: no shard, two shards ───────────────────────────────────────────────────────────
run plan 3 "$T/list"
cp "$T/out" "$T/plan"

scenario="cover: a test in no shard fails and names it"
grep -v 'review_stacked_opens_the_stack' "$T/plan" > "$T/plan-missing"
run cover 3 "$T/list" "$T/plan-missing"
expect_red "a test in no shard passed"
expect_says "in no shard"
expect_says "review_stacked_opens_the_stack"

scenario="cover: a test in two shards fails and names it"
{
  cat "$T/plan"
  # The same test again, in a shard other than its own.
  awk -F'\t' '$3 ~ /collapse_all_closes_every_group/ { s = ($1 % 3) + 1; print s "\t" $2 "\t" $3 }' "$T/plan"
} > "$T/plan-twice"
run cover 3 "$T/list" "$T/plan-twice"
expect_red "a test in two shards passed"
expect_says "in 2 shards"
expect_says "collapse_all_closes_every_group"

scenario="cover: a test twice in one shard fails"
{
  cat "$T/plan"
  grep 'a_press_that_lands_off_its_target_is_pressed_again' "$T/plan"
} > "$T/plan-same-twice"
run cover 3 "$T/list" "$T/plan-same-twice"
expect_red "a test twice in one shard passed"
expect_says "a_press_that_lands_off_its_target_is_pressed_again"

scenario="cover: a test the binaries do not list fails"
{
  cat "$T/plan"
  printf '1\tclickthrough\tmade_up::not_in_any_binary\n'
} > "$T/plan-extra"
run cover 3 "$T/list" "$T/plan-extra"
expect_red "a made-up test passed"
expect_says "not in the test list"
expect_says "made_up::not_in_any_binary"

scenario="cover: a shard number outside 1..N fails"
sed "s/^1${tab}/9${tab}/" "$T/plan" > "$T/plan-range"
run cover 3 "$T/list" "$T/plan-range"
expect_red "shard 9 of 3 passed"

scenario="cover: an empty plan fails"
run cover 3 "$T/list" "$T/empty"
expect_red "an empty plan passed"

# ── replicated tests (the visual check's own splitter runs in every shard) ─────────────────
scenario="plan -e: a replicated test is in every shard once each and covers"
run plan 3 "$T/list" -e queue_headers::collapse_all_closes_every_group
expect_ok "plan -e failed"
cp "$T/out" "$T/plan-e"
[ "$(grep -c 'collapse_all_closes_every_group' "$T/plan-e")" -eq 3 ] || fail "replicated test is not in 3 shards"
run cover 3 "$T/list" "$T/plan-e" -e queue_headers::collapse_all_closes_every_group
expect_ok "cover refused a correct replicated plan"
grep -v '^2.*collapse_all_closes_every_group' "$T/plan-e" > "$T/plan-e-short"
run cover 3 "$T/list" "$T/plan-e-short" -e queue_headers::collapse_all_closes_every_group
expect_red "a replicated test missing from shard 2 passed"
expect_says "collapse_all_closes_every_group"

# ── tests-of ──────────────────────────────────────────────────────────────────────────────
scenario="tests-of: names one shard's tests of one binary"
run tests-of 1 clickthrough "$T/plan"
expect_ok "tests-of failed"
want="$(awk -F'\t' '$1 == 1 && $2 == "clickthrough" { print $3 }' "$T/plan" | sort)"
[ "$(sort "$T/out")" = "$want" ] || fail "tests-of printed the wrong names"

# ── verify: what ran against what was planned ─────────────────────────────────────────────
# One ran file per shard: "binary<TAB>test" for every test that ran in it.
for s in 1 2 3; do
  awk -F'\t' -v s="$s" '$1 == s { print $2 "\t" $3 }' "$T/plan" > "$T/ran-$s"
done

scenario="verify: every planned test ran once"
run verify "$T/plan" "$T/ran-1" "$T/ran-2" "$T/ran-3"
expect_ok "verify refused a complete run"
expect_says "7 planned"

scenario="verify: a planned test that did not run fails and names it"
grep -v 'the_pack_mount_lists_the_nav_tabs' "$T/ran-1" > "$T/ran-1-short" || true
grep -v 'the_pack_mount_lists_the_nav_tabs' "$T/ran-2" > "$T/ran-2-short" || true
grep -v 'the_pack_mount_lists_the_nav_tabs' "$T/ran-3" > "$T/ran-3-short" || true
run verify "$T/plan" "$T/ran-1-short" "$T/ran-2-short" "$T/ran-3-short"
expect_red "a missing run passed"
expect_says "did not run"
expect_says "the_pack_mount_lists_the_nav_tabs"

scenario="verify: a shard that never reported fails"
run verify "$T/plan" "$T/ran-1" "$T/ran-2"
expect_red "a missing shard passed"
expect_says "did not run"

scenario="verify: a test that ran in two shards fails and names it"
cat "$T/ran-1" >> "$T/ran-2"
run verify "$T/plan" "$T/ran-1" "$T/ran-2" "$T/ran-3"
expect_red "a test that ran twice passed"
expect_says "ran 2 times"
for s in 1 2 3; do
  awk -F'\t' -v s="$s" '$1 == s { print $2 "\t" $3 }' "$T/plan" > "$T/ran-$s"
done

scenario="verify: a test that ran without being planned fails"
printf 'clickthrough\tmade_up::ran_but_not_planned\n' >> "$T/ran-3"
run verify "$T/plan" "$T/ran-1" "$T/ran-2" "$T/ran-3"
expect_red "an unplanned test passed"
expect_says "was not planned"
expect_says "made_up::ran_but_not_planned"

scenario="verify: nothing ran fails"
run verify "$T/plan" "$T/empty"
expect_red "an empty run passed"

# ── ran: the libtest output of one binary ─────────────────────────────────────────────────
scenario="ran: reads libtest's own result lines, should-panic and failed ones included"
cat > "$T/libtest" <<OUT

running 5 tests
test anchor::the_detail_notice_arriving_moves_nothing ... ok
test a_press_that_lands_on_another_control_fails_the_test - should panic ... ok
test queue_headers::collapse_all_closes_every_group ... FAILED
test support::a_seed_cannot_save_an_anthropic_key ... ignored, only on request
test full_app::the_whole_app ... ok

failures:

---- queue_headers::collapse_all_closes_every_group stdout ----
test result: FAILED. 3 passed; 1 failed; 1 ignored
OUT
bash "$SCRIPT" ran clickthrough < "$T/libtest" > "$T/out" 2>&1
status=$?
expect_ok "ran failed"
printf 'clickthrough\tanchor::the_detail_notice_arriving_moves_nothing\n' > "$T/want"
printf 'clickthrough\ta_press_that_lands_on_another_control_fails_the_test\n' >> "$T/want"
printf 'clickthrough\tqueue_headers::collapse_all_closes_every_group\n' >> "$T/want"
printf 'clickthrough\tfull_app::the_whole_app\n' >> "$T/want"
[ "$(sort "$T/out")" = "$(sort "$T/want")" ] || fail "ran read the wrong tests (an ignored or a summary line counted, or one was missed)"

# ── list: the tests a binary holds, minus the ignored ones ────────────────────────────────
scenario="list: a binary's tests without its #[ignore]d ones"
cat > "$T/fake-binary" <<'BIN'
#!/usr/bin/env bash
if [ "${1:-}" = "--list" ] && [ "${2:-}" = "--ignored" ]; then
  echo "visual_approve: test"
  exit 0
fi
if [ "${1:-}" = "--list" ]; then
  echo "a_page_still_animating: test"
  echo "visual_approve: test"
  echo "visual_regression_matches_baselines: test"
  echo "some_bench: benchmark"
  echo
  echo "3 tests, 1 benchmarks"
  exit 0
fi
exit 3
BIN
chmod +x "$T/fake-binary"
run list visual "$T/fake-binary"
expect_ok "list failed"
printf 'visual\ta_page_still_animating\nvisual\tvisual_regression_matches_baselines\n' > "$T/want"
[ "$(sort "$T/out")" = "$(sort "$T/want")" ] || fail "list printed the wrong tests"

scenario="list: a binary that cannot list is a failure, not an empty list"
printf '#!/usr/bin/env bash\nexit 1\n' > "$T/broken-binary"
chmod +x "$T/broken-binary"
run list visual "$T/broken-binary"
expect_red "a binary that failed to list passed"

# ── states: the visual check's own split of the gallery ───────────────────────────────────
# One log per shard. Each prints the whole sorted list ("all") and the states it took ("mine").
states_log() { # <shard> <of> <mine...>
  s="$1"; of="$2"; shift 2
  for st in tree/markers detail/plain shell/empty tree/30k inspection/done; do
    echo "visual-shard: $s/$of all $st"
  done
  for st in "$@"; do echo "visual-shard: $s/$of mine $st"; done
  echo "other output the log also holds"
}
states_log 1 3 detail/plain tree/30k > "$T/vlog-1"
states_log 2 3 inspection/done shell/empty > "$T/vlog-2"
states_log 3 3 tree/markers > "$T/vlog-3"

scenario="states: every state in exactly one shard passes"
run states "$T/vlog-1" "$T/vlog-2" "$T/vlog-3"
expect_ok "states refused a correct split"
expect_says "5 states"

scenario="states: a state in no shard fails and names it"
states_log 3 3 > "$T/vlog-3-none"
run states "$T/vlog-1" "$T/vlog-2" "$T/vlog-3-none"
expect_red "a state in no shard passed"
expect_says "in no shard"
expect_says "tree/markers"

scenario="states: a state in two shards fails and names it"
states_log 3 3 tree/markers tree/30k > "$T/vlog-3-two"
run states "$T/vlog-1" "$T/vlog-2" "$T/vlog-3-two"
expect_red "a state in two shards passed"
expect_says "in 2 shards"
expect_says "tree/30k"

scenario="states: a shard that never reported fails"
run states "$T/vlog-1" "$T/vlog-2"
expect_red "a missing shard passed"
expect_says "3 shards"

scenario="states: shards that saw different galleries fail"
{ echo "visual-shard: 3/3 all tree/markers"; echo "visual-shard: 3/3 mine tree/markers"; } > "$T/vlog-3-other"
run states "$T/vlog-1" "$T/vlog-2" "$T/vlog-3-other"
expect_red "shards with different galleries passed"

scenario="states: a log with no state lines fails"
run states "$T/vlog-1" "$T/vlog-2" "$T/empty"
expect_red "an empty log passed"

# ── report only: the visual proofs warn and never fail the run (until story 1b) ─────────────
scenario="report-only: a proof that fails is a warning and exits 0"
run report-only verify "$T/plan" "$T/ran-1-short" "$T/ran-2-short" "$T/ran-3-short"
expect_ok "a failing proof failed the run although it is report only"
expect_says "::warning"
expect_says "the_pack_mount_lists_the_nav_tabs"

scenario="report-only: a visual shard whose approve failed (no ran file, no log) is a warning"
run report-only verify "$T/plan" "$T/no-such-shard/ran.tsv"
expect_ok "a shard with no ran file failed the run although it is report only"
expect_says "::warning"
run report-only states "$T/no-such-shard/visual.log"
expect_ok "a shard with no log failed the run although it is report only"
expect_says "::warning"

scenario="report-only: a proof that passes prints its verdict and no warning"
run report-only states "$T/vlog-1" "$T/vlog-2" "$T/vlog-3"
expect_ok "a passing proof failed"
expect_says "5 states"
if grep -Fq '::warning' "$T/out"; then fail "a passing proof printed a warning"; fi

scenario="report-only: the same proof without report-only still fails"
run verify "$T/plan" "$T/no-such-shard/ran.tsv"
expect_red "a shard with no ran file passed a proof that is not report only"

scenario="report-only: a warning is one line (a multi-line verdict does not break the annotation)"
run report-only verify "$T/plan" "$T/ran-1-short" "$T/ran-2-short" "$T/ran-3-short"
warning_lines="$(grep -c '^::warning' "$T/out")"
[ "$warning_lines" -eq 1 ] || fail "wanted one ::warning line, got $warning_lines"

scenario="report-only: needs a proof to run"
run report-only
expect_red "report-only with no proof passed"

# ── the harness seam the shard runner uses ─────────────────────────────────────────────────
scenario="harness: support.rs still builds its server binaries with the CARGO variable"
support="${here}/../crates/ui/tests/clickthrough/support.rs"
if [ -f "$support" ]; then
  grep -Fq 'std::env::var("CARGO")' "$support" ||
    { echo "no" > "$T/out"; fail "the click-through harness no longer reads CARGO: scripts/ci-prebuilt-cargo.sh would not stand in for its build, and every shard would build the server binaries again"; }
fi

if [ "$failures" -ne 0 ]; then
  echo "test-ui-shards: $failures failure(s)" >&2
  exit 1
fi
echo "test-ui-shards: ok"
