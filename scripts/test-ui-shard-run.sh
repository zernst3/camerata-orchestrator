#!/usr/bin/env bash
# Shell test for scripts/ui-shard-run.sh and scripts/ci-prebuilt-cargo.sh (#1105, story 2). The
# test binaries are stand-ins that print libtest's own lines, so no Chrome and no build run. It
# proves a shard job
#   - runs exactly the tests its plan gives it, by exact name, from each binary the plan names,
#     with the package folder (crates/ui) as the working folder, as `cargo test` would;
#   - makes the downloaded binaries executable (an artifact zip drops the mode bits);
#   - runs every binary even when an earlier one fails (--no-fail-fast) and exits non-zero;
#   - fails when a planned test did not run (a name that matched nothing), and when its plan,
#     binary list, a binary or the Chrome is missing, instead of running fewer tests;
#   - gives the harness a stand-in for `cargo build` that accepts the prebuilt server binaries
#     and refuses when they are missing or anything but `build` is asked.
#
#   scripts/test-ui-shard-run.sh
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
tab="$(printf '\t')"

# A repo with the scripts, the folders cargo test would run in and the files a shard job restores.
make_repo() {
  rm -rf "$T/repo"
  R="$T/repo"
  TD="$R/target/test-image"
  mkdir -p "$R/scripts" "$R/crates/ui" "$TD/debug/deps" "$TD/ui-shards" "$T/bin"
  cp "$SRC/ui-shard-run.sh" "$SRC/ui-shards.sh" "$SRC/ci-prebuilt-cargo.sh" "$R/scripts/" 2> /dev/null
  # A stand-in test binary: prints a libtest line per name given after --exact (FAILED for the names
  # in $FAIL_TESTS), says where it ran and with what, and exits 101 when one failed.
  cat > "$T/fake-test" <<'BIN'
#!/usr/bin/env bash
echo "$(basename "$0") cwd=$(pwd) cargo=${CARGO:-unset} args=$*" >> "$FAKE_LOG"
exact=0; ignored=0; names=(); skip=0
for a in "$@"; do
  if [ "$skip" -eq 1 ]; then skip=0; continue; fi
  case "$a" in
    --color) skip=1 ;;
    --exact) exact=1 ;;
    --ignored) ignored=1 ;;
    --*) ;;
    *) names+=("$a") ;;
  esac
done
[ "${FAKE_SILENT:-}" = "$(basename "$0")" ] && exit 0
status=0
echo
echo "running ${#names[@]} tests"
for n in "${names[@]}"; do
  case " ${FAIL_TESTS:-} " in
    *" $n "*) echo "test $n ... FAILED"; status=101 ;;
    *) echo "test $n ... ok" ;;
  esac
done
echo "test result: done"
exit $status
BIN
  for b in clickthrough-aaaa1111 clickthrough_pack-bbbb2222 visual-cccc3333; do
    cp "$T/fake-test" "$TD/debug/deps/$b"
    chmod -x "$TD/debug/deps/$b" # as an artifact zip delivers them
  done
  for b in camerata camerata-server camerata-ui; do
    printf '#!/usr/bin/env bash\nexit 0\n' > "$TD/debug/$b"
    chmod -x "$TD/debug/$b"
  done
  printf 'clickthrough\ttarget/test-image/debug/deps/clickthrough-aaaa1111\nclickthrough_pack\ttarget/test-image/debug/deps/clickthrough_pack-bbbb2222\n' > "$TD/ui-shards/binaries-clickthrough.tsv"
  printf 'visual\ttarget/test-image/debug/deps/visual-cccc3333\n' > "$TD/ui-shards/binaries-visual.tsv"
  # The plan, as ui-shards.sh plan makes it: two shards.
  printf 'clickthrough\tanchor::a\nclickthrough\tanchor::b\nclickthrough\tfull_app::c\nclickthrough_pack\tpack_mount::d\nclickthrough_pack\tsupport::e\n' > "$T/list"
  bash "$SRC/ui-shards.sh" plan 2 "$T/list" > "$TD/ui-shards/plan-clickthrough.tsv"
  printf 'visual\ta_page_still_animating\nvisual\tvisual_regression_matches_baselines\nvisual\tthe_states_chrome_failed_on\n' > "$T/vlist"
  bash "$SRC/ui-shards.sh" plan 2 "$T/vlist" -e visual_regression_matches_baselines > "$TD/ui-shards/plan-visual.tsv"
  printf '#!/usr/bin/env bash\necho chrome\n' > "$T/chrome"
  chmod +x "$T/chrome"
  : > "$T/fake.log"
}

# run <args...>: from the repo root, as the container runs it.
run() {
  (
    cd "$R" || exit 99
    CARGO_TARGET_DIR="$TD" CAMERATA_CHROME="${CHROME:-$T/chrome}" FAKE_LOG="$T/fake.log" \
      bash scripts/ui-shard-run.sh "$@"
  ) > "$T/out" 2>&1
  status=$?
}
ran_of() { sort "$TD/ui-shards/out-$1/ran.tsv" 2> /dev/null; }

# ── the click-through shard ───────────────────────────────────────────────────────────────
scenario="clickthrough: runs exactly the shard's planned tests, by exact name"
make_repo
run clickthrough 1 2
[ "$status" -eq 0 ] || fail "exit $status, wanted 0"
want="$(awk -F'\t' '$1 == 1 { print $2 "\t" $3 }' "$TD/ui-shards/plan-clickthrough.tsv" | sort)"
[ "$(ran_of clickthrough)" = "$want" ] || fail "ran.tsv is not the shard's plan: $(ran_of clickthrough)"
grep -q -- '--exact' "$T/fake.log" || fail "the binaries were not given --exact"
for other in $(awk -F'\t' '$1 == 2 { print $3 }' "$TD/ui-shards/plan-clickthrough.tsv"); do
  grep -Fq -- "$other" "$T/fake.log" && fail "ran $other, which is in shard 2"
done

scenario="clickthrough: the downloaded binaries are made executable"
[ -x "$TD/debug/deps/clickthrough-aaaa1111" ] || fail "the test binary was not made executable"
[ -x "$TD/debug/camerata-server" ] || fail "the server binary was not made executable"
[ -x "$TD/debug/camerata-ui" ] || fail "the liveview binary was not made executable"

scenario="clickthrough: the working folder is the package folder and CARGO is the stand-in"
grep -q "cwd=$R/crates/ui " "$T/fake.log" || fail "not run in crates/ui: $(cat "$T/fake.log")"
grep -q "cargo=$R/scripts/ci-prebuilt-cargo.sh" "$T/fake.log" || fail "CARGO is not scripts/ci-prebuilt-cargo.sh"

scenario="clickthrough: the other shard runs the rest, and between them every test once"
run clickthrough 2 2
[ "$status" -eq 0 ] || fail "shard 2: exit $status"
cp "$TD/ui-shards/out-clickthrough/ran.tsv" "$T/ran-2"
run clickthrough 1 2
cp "$TD/ui-shards/out-clickthrough/ran.tsv" "$T/ran-1"
bash "$SRC/ui-shards.sh" verify "$TD/ui-shards/plan-clickthrough.tsv" "$T/ran-1" "$T/ran-2" > "$T/out" 2>&1
status=$?
[ "$status" -eq 0 ] || fail "the two shards together did not run the plan once"

scenario="clickthrough: a failing test fails the shard, and every binary still runs"
make_repo
FAIL_TESTS="anchor::a" run clickthrough 1 2
[ "$status" -ne 0 ] || fail "a failing test passed"
grep -q 'clickthrough_pack-bbbb2222' "$T/fake.log" || fail "the second binary did not run after the first failed"
grep -Fq 'anchor::a' "$TD/ui-shards/out-clickthrough/ran.tsv" || fail "the failed test is not in ran.tsv"

scenario="clickthrough: a planned test that did not run fails the shard"
make_repo
FAKE_SILENT=clickthrough-aaaa1111 run clickthrough 1 2
[ "$status" -ne 0 ] || fail "a shard whose binary ran nothing passed"
grep -q 'did not run' "$T/out" || fail "does not say 'did not run'"

scenario="clickthrough: a missing test binary fails and names it"
make_repo
rm -f "$TD/debug/deps/clickthrough_pack-bbbb2222"
run clickthrough 1 2
[ "$status" -ne 0 ] || fail "a missing binary passed"
grep -q 'clickthrough_pack' "$T/out" || fail "does not name the binary"

scenario="clickthrough: a binary the list does not know fails and names it"
make_repo
grep -v '^clickthrough_pack' "$TD/ui-shards/binaries-clickthrough.tsv" > "$T/b"
cp "$T/b" "$TD/ui-shards/binaries-clickthrough.tsv"
run clickthrough 1 2
[ "$status" -ne 0 ] || fail "a binary missing from the list passed"
grep -q 'clickthrough_pack' "$T/out" || fail "does not name the binary"

scenario="clickthrough: no plan or no Chrome fails"
make_repo
rm -f "$TD/ui-shards/plan-clickthrough.tsv"
run clickthrough 1 2
[ "$status" -ne 0 ] || fail "no plan passed"
make_repo
CHROME="$T/no-such-chrome" run clickthrough 1 2
[ "$status" -ne 0 ] || fail "no Chrome passed"
grep -q 'Chrome' "$T/out" || fail "does not name Chrome"

scenario="clickthrough: a shard with nothing planned passes and says so"
make_repo
printf 'clickthrough\tanchor::a\n' > "$T/one"
bash "$SRC/ui-shards.sh" plan 2 "$T/one" > "$TD/ui-shards/plan-clickthrough.tsv"
run clickthrough 2 2
[ "$status" -eq 0 ] || fail "an empty shard failed: exit $status"
grep -q 'no tests' "$T/out" || fail "does not say the shard has no tests"
[ ! -s "$TD/ui-shards/out-clickthrough/ran.tsv" ] || fail "ran.tsv of an empty shard is not empty"

scenario="clickthrough: a shard number outside 1..N is a usage error"
make_repo
run clickthrough 3 2
[ "$status" -ne 0 ] || fail "shard 3 of 2 passed"
run clickthrough x 2
[ "$status" -ne 0 ] || fail "shard x passed"

# ── the visual shard ───────────────────────────────────────────────────────────────────────
scenario="visual-check: runs the shard's tests with output shown, the splitter test in every shard"
make_repo
CAMERATA_VISUAL_SHARD=2/2 run visual-check
[ "$status" -eq 0 ] || fail "exit $status"
grep -q 'visual_regression_matches_baselines' "$T/fake.log" || fail "the splitter test did not run in shard 2"
grep -q -- '--nocapture' "$T/fake.log" || fail "no --nocapture: the shard's own state lines would be lost"
CAMERATA_VISUAL_SHARD=1/2 run visual-check
grep -q 'visual_regression_matches_baselines' "$T/fake.log" || fail "the splitter test did not run in shard 1"
CAMERATA_VISUAL_SHARD=1/2 run visual-check
[ -s "$TD/ui-shards/out-visual/ran.tsv" ] || fail "no ran.tsv for the visual check"

scenario="visual-check: no shard given fails"
make_repo
run visual-check
[ "$status" -ne 0 ] || fail "no CAMERATA_VISUAL_SHARD passed"
CAMERATA_VISUAL_SHARD=0/2 run visual-check
[ "$status" -ne 0 ] || fail "shard 0 passed"

scenario="visual-approve: runs only the ignored approve test"
make_repo
CAMERATA_VISUAL_SHARD=1/2 run visual-approve
[ "$status" -eq 0 ] || fail "exit $status"
grep -q -- '--ignored' "$T/fake.log" || fail "the approve test is #[ignore]d: --ignored is missing"
grep -q 'visual_approve' "$T/fake.log" || fail "visual_approve did not run"

# ── ci-prebuilt-cargo.sh ───────────────────────────────────────────────────────────────────
stub() { # <args...>
  (cd "$R" && CARGO_TARGET_DIR="$TD" bash scripts/ci-prebuilt-cargo.sh "$@") > "$T/out" 2>&1
  status=$?
}
scenario="prebuilt cargo: accepts the build of the two server binaries when they are there"
make_repo
chmod +x "$TD/debug/camerata" "$TD/debug/camerata-server"
stub build -p camerata -p camerata-server
[ "$status" -eq 0 ] || fail "refused although both binaries are there"

scenario="prebuilt cargo: refuses, naming the file, when a server binary is missing"
rm -f "$TD/debug/camerata-server"
stub build -p camerata -p camerata-server
[ "$status" -ne 0 ] || fail "accepted although camerata-server is missing"
grep -q 'camerata-server' "$T/out" || fail "does not name the missing binary"

scenario="prebuilt cargo: answers nothing but build"
chmod +x "$TD/debug/camerata"
printf '#!/usr/bin/env bash\n' > "$TD/debug/camerata-server"; chmod +x "$TD/debug/camerata-server"
stub test -p camerata-ui
[ "$status" -ne 0 ] || fail "answered 'cargo test'"
stub
[ "$status" -ne 0 ] || fail "answered no arguments"

if [ "$failures" -ne 0 ]; then
  echo "test-ui-shard-run: $failures failure(s)" >&2
  exit 1
fi
echo "test-ui-shard-run: ok"
