#!/usr/bin/env bash
# Shell test for scripts/ui-shard.sh: the split of the click-through tests across machines and the
# proof that no test was lost. cargo is stubbed (UI_SHARD_CARGO), so no Chrome and no build run.
#
# Red first: each of these is a way the split could silently lose or double a test, and each must
# fail the proof by name: a shard list that misses a test, a test run twice, a shard that left no
# result, an empty shard result, a run test that is not in the list, a wrong ignored test. The
# green cases: a full split, and a new test (a new line in the list) that lands in exactly one shard.
#
#   scripts/test-ui-shard.sh              # tests scripts/ui-shard.sh
#   scripts/test-ui-shard.sh <script>     # tests another copy
#
# Leaves nothing behind. Kept to bash 3.2 (macOS).
set -u
SCRIPT="${1:-$(cd "$(dirname "$0")" && pwd)/ui-shard.sh}"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
failures=0
scenario=""
TAB="$(printf '\t')"
fail() {
  echo "FAIL [$scenario]: $1" >&2
  if [ -s "$T/out" ]; then
    echo "--- output ---" >&2
    cat "$T/out" >&2
    echo "--------------" >&2
  fi
  failures=$((failures + 1))
}

# A stub cargo. `... -- --list` and `... -- --list --ignored` print what a real run prints: a
# "Running tests/<file>.rs (<path>)" header on stderr and "<name>: test" lines on stdout.
# `... --test <bin> -- --exact <names>` prints libtest's result lines (STUB_FAIL names a test that
# fails, STUB_DROP one that prints nothing) and exits 101 when one failed.
cat > "$T/cargo" <<'STUB'
#!/usr/bin/env bash
args="$*"
# STUB_COLOR=1: the header and the result lines carry ANSI color, as under CARGO_TERM_COLOR=always.
esc="$(printf '\033')"
run_hdr() { if [ -n "${STUB_COLOR:-}" ]; then echo "${esc}[1m${esc}[92m     Running${esc}[0m tests/$1.rs ($STUB_EXE_DIR/$1-abc)" >&2; else echo "     Running tests/$1.rs ($STUB_EXE_DIR/$1-abc)" >&2; fi; }
case "$args" in
  *"-- --list --ignored"*)
    run_hdr clickthrough
    echo "slow::the_long_one: test"
    run_hdr clickthrough_pack
    echo; echo "0 tests, 0 benchmarks"
    ;;
  *"-- --list"*)
    run_hdr clickthrough
    for n in a::one a::two a::three b::four b::five panics::it_panics slow::the_long_one; do echo "$n: test"; done
    echo; echo "7 tests, 0 benchmarks"
    run_hdr clickthrough_pack
    for n in p::six p::seven; do echo "$n: test"; done
    echo; echo "2 tests, 0 benchmarks"
    run_hdr clickthrough_extra
    echo "e::eight: test"
    [ -z "${STUB_NEW_TEST:-}" ] || echo "${STUB_NEW_TEST}: test"
    echo; echo "1 test, 0 benchmarks"
    ;;
  "--exact "*)
    names="${args#*--exact }"
    echo "running tests"
    code=0
    for n in $names; do
      if [ "$n" = "${STUB_DROP:-}" ]; then continue; fi
      case "$n" in
        slow::*) echo "test $n ... ignored" ;;
        panics::*) echo "test $n - should panic ... ok" ;;
        "${STUB_COLOR:+$n}") echo "test $n ... ${esc}[32mok${esc}[0m" ;;
        "${STUB_FAIL:-no-such}") echo "test $n ... FAILED"; code=101 ;;
        *) echo "test $n ... ok" ;;
      esac
    done
    if [ "$code" -ne 0 ]; then
      echo; echo "failures:"
      echo "test fake::line ... ok"
      echo "failures:"; echo "    ${STUB_FAIL}"
    fi
    echo "test result: done."
    exit "$code"
    ;;
esac
STUB
chmod +x "$T/cargo"
# The test executables: the stub's own `--exact` branch, under each binary's name. The stub
# records the folder it runs in, to prove the shard starts them from the package folder.
mkdir -p "$T/exe" "$T/pkg"
for b in clickthrough clickthrough_pack clickthrough_extra; do
  { echo '#!/usr/bin/env bash'; echo 'pwd >> "$STUB_PWD_LOG"'; echo 'exec "$STUB_CARGO" "$@"'; } > "$T/exe/$b-abc"
  chmod +x "$T/exe/$b-abc"
done
export STUB_EXE_DIR="$T/exe" STUB_CARGO="$T/cargo" STUB_PWD_LOG="$T/pwd.log" UI_SHARD_CWD="$T/pkg"
export UI_SHARD_CARGO="$T/cargo"
printf '#!/bin/sh\n' > "$T/chrome"
chmod +x "$T/chrome"
export CAMERATA_CHROME="$T/chrome"

sh() { UI_SHARD_RUN=1 bash "$SCRIPT" "$@" > "$T/out" 2>&1; }
count() { wc -l < "$1" | tr -d ' '; }

# ---- list ----------------------------------------------------------------------------------
scenario="list"
rm -rf "$T/l"
sh list "$T/l"
rc=$?
[ "$rc" -eq 0 ] || fail "list exited $rc"
[ "$(count "$T/l/all.txt")" = 10 ] || fail "all.txt should hold 10 tests, holds $(count "$T/l/all.txt")"
grep -q "^clickthrough_pack${TAB}p::six$" "$T/l/all.txt" || fail "a test of the second binary is missing from all.txt"
grep -q "^clickthrough_extra${TAB}e::eight$" "$T/l/all.txt" || fail "a test of the third binary is missing from all.txt"
[ "$(cat "$T/l/ignored.txt")" = "clickthrough${TAB}slow::the_long_one" ] || fail "ignored.txt should hold exactly the ignored test"
sort -c "$T/l/all.txt" 2>/dev/null || fail "all.txt is not sorted"

scenario="list: a colored header (CARGO_TERM_COLOR=always on a runner) is still read"
STUB_COLOR=1 sh list "$T/lc"
[ $? -eq 0 ] || fail "list exited non-zero on colored output"
cmp -s "$T/l/all.txt" "$T/lc/all.txt" || fail "colored output gave another list"
scenario="run: colored result lines are still read"
rm -rf "$T/rcol"
for k in 1 2 3; do STUB_COLOR=1 sh run "$T/l/all.txt" 3 "$k" "$T/rcol"; done
cat "$T"/rcol/ran-*.txt | awk -F'\t' '$3 == "ok"' | wc -l | tr -d ' ' > "$T/okcount"
[ "$(cat "$T/okcount")" = 9 ] || fail "colored ok lines were not all read: $(cat "$T/okcount") of 9"

# ---- plan: three shards partition the list, deterministically -----------------------------------
scenario="plan partitions the list"
for k in 1 2 3; do sh plan "$T/l/all.txt" 3 "$k"; cp "$T/out" "$T/s$k"; done
cat "$T/s1" "$T/s2" "$T/s3" | sort > "$T/union"
[ "$(cat "$T/union")" = "$(sort "$T/l/all.txt")" ] || fail "the union of the three shards is not the full list"
[ "$(count "$T/union")" = "$(sort -u "$T/union" | wc -l | tr -d ' ')" ] || fail "a test is in two shards"
sh plan "$T/l/all.txt" 3 1
cmp -s "$T/out" "$T/s1" || fail "planning shard 1 twice gave two answers"
sh plan "$T/l/all.txt" 3 4
[ $? -ne 0 ] || fail "shard 4 of 3 was accepted"
sh plan "$T/l/all.txt" 0 1
[ $? -ne 0 ] || fail "zero shards were accepted"

# ---- plan: a new test lands in exactly one shard, with no edit ----------------------------------
scenario="a new test appears in exactly one shard"
STUB_NEW_TEST="zz::brand_new" sh list "$T/l2"
[ "$(count "$T/l2/all.txt")" = 11 ] || fail "the new test was not listed"
hits=0
for k in 1 2 3; do
  sh plan "$T/l2/all.txt" 3 "$k"
  if grep -q "${TAB}zz::brand_new$" "$T/out"; then hits=$((hits + 1)); fi
done
[ "$hits" = 1 ] || fail "the new test is in $hits shards, not 1"

# ---- run: each shard runs its own tests and writes what it ran -------------------------------
scenario="run writes what ran"
rm -rf "$T/r"
for k in 1 2 3; do
  sh run "$T/l/all.txt" 3 "$k" "$T/r"
  [ $? -eq 0 ] || fail "shard $k exited non-zero"
done
cat "$T"/r/ran-*.txt | awk -F'\t' '$3 != "ignored" {print $1 "\t" $2}' | sort > "$T/ranall"
awk 'NR==FNR {s[$0]=1; next} !($0 in s)' "$T/l/ignored.txt" "$T/l/all.txt" | sort > "$T/exp"
[ "$(cat "$T/ranall")" = "$(cat "$T/exp")" ] || fail "the shards ran something other than the full list minus ignored"
[ "$(sort -u "$T/pwd.log")" = "$T/pkg" ] || fail "the test executables did not start in the package folder"
grep -q "${TAB}ignored$" "$T"/r/ran-*.txt || fail "the ignored test was not reported as ignored"

scenario="run: a failing test fails the shard and is named"
rm -rf "$T/rf"
STUB_FAIL="a::one" sh run "$T/l/all.txt" 3 1 "$T/rf"
rc=$?
STUB_FAIL="a::one" sh run "$T/l/all.txt" 3 2 "$T/rf"
rc2=$?
STUB_FAIL="a::one" sh run "$T/l/all.txt" 3 3 "$T/rf"
rc3=$?
[ "$rc" -ne 0 ] || [ "$rc2" -ne 0 ] || [ "$rc3" -ne 0 ] || fail "no shard failed though a test failed"
grep -q "${TAB}FAILED$" "$T"/rf/ran-*.txt || fail "the failed test is not recorded as FAILED"
if grep -q "fake::line" "$T"/rf/ran-*.txt; then fail "a line from the failure report was read as a result"; fi

scenario="run: a test that prints nothing is not recorded as run"
rm -rf "$T/rd"
for k in 1 2 3; do STUB_DROP="b::four" sh run "$T/l/all.txt" 3 "$k" "$T/rd"; done
if grep -q "b::four" "$T"/rd/ran-*.txt; then fail "a test that printed no result line was recorded as run"; fi

scenario="run: a missing test executable fails the shard"
mkdir -p "$T/lm"; cp "$T/l/all.txt" "$T/lm/all.txt"; printf 'clickthrough\t/nowhere/x\nclickthrough_pack\t/nowhere/y\nclickthrough_extra\t/nowhere/z\n' > "$T/lm/bins.txt"
sh run "$T/lm/all.txt" 3 1 "$T/rm"
[ $? -ne 0 ] || fail "a shard whose executables are missing passed"

scenario="run: Chrome missing fails, never skips"
CAMERATA_CHROME="$T/nowhere" sh run "$T/l/all.txt" 3 1 "$T/rc"
[ $? -ne 0 ] || fail "a missing Chrome did not fail the run"

# ---- verify: green -------------------------------------------------------------------------
scenario="verify: every test ran once is green"
sh verify "$T/l/all.txt" "$T/l/ignored.txt" 3 "$T/r"
[ $? -eq 0 ] || fail "a complete split failed the proof"
grep -q "^OK:" "$T/out" || fail "no OK line"
if grep -q "unbound" "$T/out"; then fail "verify printed an unbound variable error"; fi

# ---- verify: red ---------------------------------------------------------------------------
red() { # scenario, expected text, all ignored dir
  scenario="$1"
  sh verify "$T/l/all.txt" "$T/l/ignored.txt" 3 "$4"
  rc=$?
  [ "$rc" -ne 0 ] || fail "the proof passed"
  grep -q -F "$2" "$T/out" || fail "the output does not say '$2'"
}

fresh() { rm -rf "$T/v"; mkdir "$T/v"; cp "$T"/r/ran-*.txt "$T/v/"; }

fresh; for f in "$T"/v/ran-*.txt; do grep -v "a::two" "$f" > "$f.n"; mv "$f.n" "$f"; done
red "verify: a shard list that misses a test" "in the list but never run: clickthrough a::two" x "$T/v"

fresh; row="$(grep -h "a::three" "$T"/v/ran-*.txt | head -n 1)"; echo "$row" >> "$T/v/ran-2.txt"; sort -o "$T/v/ran-2.txt" "$T/v/ran-2.txt"
red "verify: a test run twice" "run more than once: clickthrough a::three" x "$T/v"

fresh; rm "$T/v/ran-3.txt"
red "verify: a missing shard result" "shard 3 of 3 left no result" x "$T/v"

fresh; : > "$T/v/ran-2.txt"
red "verify: an empty shard result" "shard 2 of 3 left no result" x "$T/v"

fresh; printf 'clickthrough\tnot::in_the_list\tok\n' >> "$T/v/ran-1.txt"
red "verify: a test run that is not in the list" "run but not in the list: clickthrough not::in_the_list" x "$T/v"

fresh; printf 'clickthrough\tb::four\tignored\n' >> "$T/v/ran-1.txt"
red "verify: a test reported ignored that is not ignored" "reported ignored but not an ignored test" x "$T/v"

scenario="verify: a list with no ignored test (an empty ignored.txt) is green when all ran, red when one is missing"
: > "$T/noign"
rm -rf "$T/ni"; mkdir "$T/ni"
awk -F'\t' '{print $1 "\t" $2 "\tok"}' "$T/l/all.txt" | awk -F'\t' 'NR % 3 == 1' > "$T/ni/ran-1.txt"
awk -F'\t' '{print $1 "\t" $2 "\tok"}' "$T/l/all.txt" | awk -F'\t' 'NR % 3 == 2' > "$T/ni/ran-2.txt"
awk -F'\t' '{print $1 "\t" $2 "\tok"}' "$T/l/all.txt" | awk -F'\t' 'NR % 3 == 0' > "$T/ni/ran-3.txt"
sh verify "$T/l/all.txt" "$T/noign" 3 "$T/ni"
[ $? -eq 0 ] || fail "a complete run with no ignored test failed the proof"
grep -v "a::two" "$T/ni/ran-1.txt" | grep -v "a::two" > "$T/ni/x"; for f in "$T"/ni/ran-*.txt; do grep -v "a::two" "$f" > "$f.n"; mv "$f.n" "$f"; done
sh verify "$T/l/all.txt" "$T/noign" 3 "$T/ni"
[ $? -ne 0 ] || fail "a run missing a test passed when there is no ignored test"

scenario="verify: an empty list is refused"
: > "$T/empty"
sh verify "$T/empty" "$T/l/ignored.txt" 3 "$T/r"
[ $? -ne 0 ] || fail "an empty list passed"

scenario="verify: a new test run in one shard is green, and missing from every shard is red"
rm -rf "$T/n"
for k in 1 2 3; do STUB_NEW_TEST="zz::brand_new" sh run "$T/l2/all.txt" 3 "$k" "$T/n"; done
sh verify "$T/l2/all.txt" "$T/l2/ignored.txt" 3 "$T/n"
[ $? -eq 0 ] || fail "the split with a new test failed the proof"
sh verify "$T/l2/all.txt" "$T/l2/ignored.txt" 3 "$T/r"
[ $? -ne 0 ] || fail "a run without the new test passed against the list that has it"
grep -q "never run: clickthrough_extra zz::brand_new" "$T/out" || fail "the missing new test is not named"

if [ "$failures" -ne 0 ]; then
  echo "test-ui-shard: ${failures} failure(s)" >&2
  exit 1
fi
echo "OK: scripts/ui-shard.sh splits the list, runs each shard, and the proof fails on every way a test could be lost"
