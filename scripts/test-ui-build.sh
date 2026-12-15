#!/usr/bin/env bash
# Shell test for scripts/ui-build.sh (#1105, story 2). `cargo` is a stand-in on PATH that prints
# cargo's own "Executable" lines and writes test binaries that list their tests, so nothing is
# compiled. It proves a build job
#   - finds every test binary cargo built (and refuses when cargo names none, or fewer than the
#     repository has click-through files: a test file whose binary was not built would be in no
#     shard);
#   - lists each binary's tests without its #[ignore]d ones, plans them over the shards, proves the
#     plan covers the list, and stages only what a shard needs (the binaries, the plan, the
#     liveview binary or the two server binaries), under the folders the shards restore them to;
#   - never plans a visual test twice except the splitter test, which runs in every shard.
#
#   scripts/test-ui-build.sh
#
# Leaves nothing behind. Kept to bash 3.2 (macOS).
set -u
SRC="$(cd "$(dirname "$0")" && pwd)"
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

# A repo with the scripts, two click-through files and a stand-in cargo.
make_repo() {
  rm -rf "$T/repo"
  R="$T/repo"
  TD="$R/target/test-image"
  mkdir -p "$R/scripts" "$R/crates/ui/tests" "$T/bin"
  cp "$SRC/ui-build.sh" "$SRC/ui-shards.sh" "$R/scripts/" 2> /dev/null
  : > "$R/crates/ui/tests/clickthrough.rs"
  : > "$R/crates/ui/tests/clickthrough_pack.rs"
  : > "$R/crates/ui/tests/visual.rs"
  cat > "$T/bin/cargo" <<'CARGO'
#!/usr/bin/env bash
# The stand-in: records its arguments, writes fake binaries and prints "Executable" lines.
echo "cargo $*" >> "$FAKE_LOG"
td="${CARGO_TARGET_DIR:?}"
mkdir -p "$td/debug/deps"
case "$1" in
  build)
    printf '#!/usr/bin/env bash\n' > "$td/debug/camerata"
    printf '#!/usr/bin/env bash\n' > "$td/debug/camerata-server"
    chmod +x "$td/debug/camerata" "$td/debug/camerata-server"
    ;;
  test)
    printf '#!/usr/bin/env bash\n' > "$td/debug/camerata-ui"
    chmod +x "$td/debug/camerata-ui"
    for spec in $FAKE_EXECUTABLES; do
      name="${spec%%=*}"; tests="${spec#*=}"
      file="$td/debug/deps/$name-0123456789abcdef"
      {
        echo '#!/usr/bin/env bash'
        echo 'if [ "${1:-}" = "--list" ] && [ "${2:-}" = "--ignored" ]; then'
        echo "  for t in $FAKE_IGNORED; do echo \"\$t: test\"; done; exit 0; fi"
        echo 'if [ "${1:-}" = "--list" ]; then'
        echo "  for t in $(echo "$tests" | tr ',' ' ') $FAKE_IGNORED; do echo \"\$t: test\"; done; exit 0; fi"
        echo 'exit 3'
      } > "$file"
      chmod +x "$file"
      echo "  Executable tests/$name.rs (${td#"$FAKE_ROOT/"}/debug/deps/$name-0123456789abcdef)" >&2
    done
    ;;
esac
exit "${FAKE_CARGO_EXIT:-0}"
CARGO
  chmod +x "$T/bin/cargo"
  : > "$T/fake.log"
}

# run <args...>: from the repo root, with the stand-in cargo first on PATH.
run() {
  (
    cd "$R" || exit 99
    PATH="$T/bin:$PATH" CARGO_TARGET_DIR="$TD" FAKE_LOG="$T/fake.log" FAKE_ROOT="$R" \
      FAKE_IGNORED="${FAKE_IGNORED:-}" \
      FAKE_EXECUTABLES="${FAKE_EXECUTABLES:-clickthrough=a::one,a::two,b::three clickthrough_pack=a::one,support::x}" \
      bash scripts/ui-build.sh "$@"
  ) > "$T/out" 2>&1
  status=$?
}

# ── click-throughs ─────────────────────────────────────────────────────────────────────────
scenario="clickthrough: lists, plans and stages"
make_repo
run clickthrough 2
[ "$status" -eq 0 ] || fail "exit $status, wanted 0"
grep -q 'cargo test --locked -p camerata-ui --features liveview-review --test clickthrough\* --no-run' "$T/fake.log" || fail "cargo was not asked for the click-through test binaries: $(cat "$T/fake.log")"
[ "$(wc -l < "$TD/ui-shards/list-clickthrough.tsv" | tr -d ' ')" -eq 5 ] || fail "the list does not hold the 5 tests"
[ "$(wc -l < "$TD/ui-shards/plan-clickthrough.tsv" | tr -d ' ')" -eq 5 ] || fail "the plan does not hold the 5 tests"
bash "$SRC/ui-shards.sh" cover 2 "$TD/ui-shards/list-clickthrough.tsv" "$TD/ui-shards/plan-clickthrough.tsv" > /dev/null 2>&1 || fail "the plan does not cover the list"
grep -q "^clickthrough_pack$(printf '\t')target/test-image/debug/deps/clickthrough_pack-0123456789abcdef\$" "$TD/ui-shards/binaries-clickthrough.tsv" || fail "binaries-clickthrough.tsv is wrong: $(cat "$TD/ui-shards/binaries-clickthrough.tsv")"
S="$TD/stage-clickthrough"
for f in debug/camerata-ui debug/deps/clickthrough-0123456789abcdef debug/deps/clickthrough_pack-0123456789abcdef ui-shards/plan-clickthrough.tsv ui-shards/binaries-clickthrough.tsv; do
  [ -f "$S/$f" ] || fail "the stage lacks $f"
done
[ ! -e "$S/debug/camerata-server" ] || fail "the click-through stage holds the server binary, which the server stage delivers"

scenario="clickthrough: ignored tests are not planned"
make_repo
FAKE_IGNORED="never_runs" run clickthrough 2
[ "$status" -eq 0 ] || fail "exit $status"
grep -q 'never_runs' "$TD/ui-shards/plan-clickthrough.tsv" && fail "an ignored test was planned"

scenario="clickthrough: a click-through file whose binary was not built is refused"
make_repo
FAKE_EXECUTABLES="clickthrough=a::one" run clickthrough 2
[ "$status" -ne 0 ] || fail "passed with clickthrough_pack.rs built into no binary"
grep -q 'clickthrough_pack' "$T/out" || fail "does not name the missing binary"

scenario="clickthrough: cargo naming no test binary is refused"
make_repo
FAKE_EXECUTABLES=" " run clickthrough 2
[ "$status" -ne 0 ] || fail "passed with no test binary"

scenario="clickthrough: a failed build fails the script"
make_repo
FAKE_CARGO_EXIT=101 run clickthrough 2
[ "$status" -ne 0 ] || fail "a failed build passed"

scenario="clickthrough: a bad shard count is refused"
make_repo
run clickthrough 0
[ "$status" -ne 0 ] || fail "0 shards accepted"
run clickthrough
[ "$status" -ne 0 ] || fail "no shard count accepted"

# ── server ─────────────────────────────────────────────────────────────────────────────────
scenario="server: builds the two binaries and stages exactly them"
make_repo
run server
[ "$status" -eq 0 ] || fail "exit $status"
grep -q 'cargo build --locked -p camerata -p camerata-server' "$T/fake.log" || fail "wrong cargo build: $(cat "$T/fake.log")"
[ -f "$TD/stage-server/debug/camerata" ] && [ -f "$TD/stage-server/debug/camerata-server" ] || fail "the server stage lacks a binary"
[ "$(find "$TD/stage-server" -type f | wc -l | tr -d ' ')" -eq 2 ] || fail "the server stage holds more than the two binaries"

scenario="server: a missing binary after a green build is refused"
make_repo
printf '#!/usr/bin/env bash\ncase "$1" in build) mkdir -p "$CARGO_TARGET_DIR/debug"; : > "$CARGO_TARGET_DIR/debug/camerata";; esac\n' > "$T/bin/cargo"
run server
[ "$status" -ne 0 ] || fail "passed with camerata-server missing"
grep -q 'camerata-server' "$T/out" || fail "does not name camerata-server"

# ── visual ─────────────────────────────────────────────────────────────────────────────────
scenario="visual: the splitter test is in every shard, the others once"
make_repo
FAKE_EXECUTABLES="visual=a_page_still_animating,visual_regression_matches_baselines,the_states_chrome_failed_on,each_shot_runs_in_a_browser_context" FAKE_IGNORED="visual_approve" run visual 3
[ "$status" -eq 0 ] || fail "exit $status"
grep -q 'cargo test --locked -p camerata-ui --features visual-baselines --test visual --no-run' "$T/fake.log" || fail "cargo was not asked for the visual test binary"
[ "$(grep -c 'visual_regression_matches_baselines' "$TD/ui-shards/plan-visual.tsv")" -eq 3 ] || fail "the splitter test is not in all 3 shards"
[ "$(grep -c 'a_page_still_animating' "$TD/ui-shards/plan-visual.tsv")" -eq 1 ] || fail "a helper test is not in exactly one shard"
grep -q 'visual_approve' "$TD/ui-shards/plan-visual.tsv" && fail "the #[ignore]d approve test was planned"
[ -f "$TD/stage-visual/debug/camerata-ui" ] && [ -f "$TD/stage-visual/debug/deps/visual-0123456789abcdef" ] || fail "the visual stage lacks a binary"

scenario="visual: a visual binary that lacks the splitter test is refused"
make_repo
FAKE_EXECUTABLES="visual=a_page_still_animating" run visual 3
[ "$status" -ne 0 ] || fail "passed without visual_regression_matches_baselines: every shard would then check nothing"
grep -q 'visual_regression_matches_baselines' "$T/out" || fail "does not name the splitter test"

scenario="unknown family is a usage error"
make_repo
run frobnicate
[ "$status" -eq 2 ] || fail "exit $status, wanted 2"

if [ "$failures" -ne 0 ]; then
  echo "test-ui-build: $failures failure(s)" >&2
  exit 1
fi
echo "test-ui-build: ok"
