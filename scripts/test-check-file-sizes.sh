#!/bin/bash
# Shell test for check-file-sizes.sh, run in a throwaway git repo under a temp folder. Each case
# builds its own repo, so a failure in one cannot leak into the next. Leaves the temp folder.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
S="$here/check-file-sizes.sh"
base="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/check-file-sizes-test.XXXXXX")" && pwd -P)"
list='scripts/file-size-exceptions.txt'
fail() { echo "FAIL: $1" >&2; echo "--- output of the last run:" >&2; printf '%s\n' "$out" >&2; exit 1; }
pass() { echo "PASS $1"; }

# A fresh repo with an empty exceptions list (comments only), committed. Leaves the shell in it.
fresh() {
  repo="$base/$1"; mkdir -p "$repo/scripts" "$repo/src"; cd "$repo"
  git init -q; git config user.email t@example.test; git config user.name t
  printf '# exceptions\n' > "$list"
  lines 10 src/small.rs
  git add -A; git commit -q -m base
}
# lines <count> <file>: write exactly <count> newline-terminated lines.
lines() { awk -v n="$1" 'BEGIN { for (i = 1; i <= n; i++) print "// line " i }' > "$2"; }
commit() { git add -A; git commit -q -m "$1"; }
# run [args...]: run the gate, keeping its combined output in $out and its exit status in $status.
run() { set +e; out="$("$S" "$@" 2>&1)"; status=$?; set -e; }
expect_status() { [ "$status" -eq "$1" ] || fail "$2: expected exit $1, got $status"; }
expect_out() { printf '%s\n' "$out" | grep -qF -- "$1" || fail "$2: output lacks: $1"; }
out=''

# Rule 1: an unlisted file over 2,000 lines fails; at exactly 2,000 it passes.
fresh unlisted
lines 2000 src/big.rs; commit edge
run; expect_status 0 "2,000 lines unlisted"
lines 2001 src/big.rs; commit grow
run; expect_status 1 "unlisted 2,001 lines"
expect_out "src/big.rs has 2001 lines (over 2000) and is not in the exceptions list" "unlisted 2,001 lines"
pass "an unlisted 2,001-line file fails"

# Rule 2: a listed file may sit at its recorded size but not one line over it.
fresh grow
lines 2500 src/big.rs; printf '# exceptions\nsrc/big.rs 2500\n' > "$list"; commit listed
run; expect_status 0 "listed file at its recorded size"
lines 2501 src/big.rs; commit grow
run; expect_status 1 "listed file one line over"
expect_out "src/big.rs has 2501 lines, over its recorded 2500" "listed file one line over"
pass "a listed file with one more line fails"

# Rule 3: against a base, the list may not gain an entry or raise a number, but may shrink.
fresh gain
lines 2500 src/big.rs; printf '# exceptions\nsrc/big.rs 2500\n' > "$list"; commit listed
b="$(git rev-parse HEAD)"
lines 2100 src/other.rs; printf '# exceptions\nsrc/big.rs 2500\nsrc/other.rs 2100\n' > "$list"
commit gain
run; expect_status 0 "a gained entry with no base"
run "$b"; expect_status 1 "a gained entry against the base"
expect_out "the exceptions list gains an entry for src/other.rs" "a gained entry against the base"
pass "a list gaining an entry against the base fails"
git reset -q --hard "$b"
lines 2501 src/big.rs; printf '# exceptions\nsrc/big.rs 2501\n' > "$list"; commit raise
run "$b"; expect_status 1 "a raised number against the base"
expect_out "the exceptions list raises src/big.rs from 2500 to 2501" "a raised number against the base"
pass "a list raising a recorded number against the base fails"
git reset -q --hard "$b"
lines 2400 src/big.rs; printf '# exceptions\nsrc/big.rs 2400\n' > "$list"; commit lower
run "$b"; expect_status 0 "a lowered number against the base"
pass "a list lowering a recorded number against the base passes"

# A base that has no list at all (the commit that introduces the gate) skips rule 3 only.
fresh nolist
git rm -q "$list"; git commit -q -m "no list"; b="$(git rev-parse HEAD)"; mkdir -p scripts
lines 2100 src/old.rs; printf '# exceptions\nsrc/old.rs 2100\n' > "$list"; commit introduce
run "$b"; expect_out "has no $list, so the list-only-shrinks check is skipped" "base without a list"
expect_out "src/old.rs is new since" "base without a list still caps new files"
expect_status 1 "base without a list"
pass "a base without a list skips only the list check"

# Rule 4: a file added since the base is capped at 1,500 lines.
fresh new
b="$(git rev-parse HEAD)"
lines 1501 src/new.rs; commit new
run; expect_status 0 "a new 1,501-line file with no base"
run "$b"; expect_status 1 "a new 1,501-line file"
expect_out "src/new.rs is new since $b and has 1501 lines, over the 1500 line cap" "a new 1,501-line file"
pass "a new 1,501-line file fails"
lines 1500 src/new.rs; commit trim
run "$b"; expect_status 0 "a new 1,500-line file"
pass "a new 1,500-line file passes"

# Rule 4 counts a moved file as new, so a big file cannot dodge the cap by moving.
fresh moved
lines 1800 src/mid.rs; commit mid; b="$(git rev-parse HEAD)"
mkdir src/split; git mv src/mid.rs src/split/mid.rs; git commit -q -m move
run "$b"; expect_status 1 "a moved 1,800-line file"
expect_out "src/split/mid.rs is new since" "a moved 1,800-line file"
pass "a moved file counts as new"

# Lines are counted as `wc -l` counts them: a last line with no newline does not count.
fresh wc
lines 2000 src/edge.rs; printf 'no newline' >> src/edge.rs; commit edge
[ "$(wc -l < src/edge.rs | tr -d ' ')" = 2000 ] || fail "setup: wc -l of src/edge.rs is not 2000"
run; expect_status 0 "2,000 newlines plus an unterminated line"
pass "lines are counted as wc -l counts them"

# Rule 5: a listed file that shrank to 2,000 lines or fewer, or was deleted, only warns.
fresh shrunk
lines 2500 src/big.rs; lines 2200 src/gone.rs
printf '# exceptions\nsrc/big.rs 2500\nsrc/gone.rs 2200\n' > "$list"; commit listed
# gone.rs is deleted but the deletion is not committed, so git still lists it as tracked.
lines 2000 src/big.rs; commit shrink; rm src/gone.rs
run; expect_status 0 "a shrunk and a deleted file"
expect_out "warning: src/big.rs is down to 2000 lines, at or under 2000: run --prune" "a shrunk file"
expect_out "warning: src/gone.rs is listed but no longer exists: run --prune" "a deleted file"
pass "a shrunk file passes with the warning"

# --prune drops only stale entries, lowers numbers to the current size, keeps comments and
# never adds an entry, even for an unlisted file over the limit.
fresh prune
lines 2500 src/a.rs; lines 3000 src/b.rs; lines 2200 src/c.rs; lines 2300 src/d.rs
printf '# header\nsrc/a.rs 2500\n# about b\nsrc/b.rs 3000\nsrc/c.rs 2200\nsrc/d.rs 2300\n' > "$list"
commit listed
lines 2000 src/a.rs; lines 2800 src/b.rs; git rm -q src/d.rs; lines 2100 src/unlisted.rs; commit change
run --prune; expect_status 0 "--prune"
expect_out "dropped src/a.rs (2000 lines)" "--prune"
expect_out "dropped src/d.rs (deleted)" "--prune"
expect_out "lowered src/b.rs from 3000 to 2800" "--prune"
expected="$(printf '# header\n# about b\nsrc/b.rs 2800\nsrc/c.rs 2200')"
[ "$(cat "$list")" = "$expected" ] || { out="$(cat "$list")"; fail "--prune left the wrong list"; }
run; expect_status 1 "the unlisted file after --prune"
expect_out "src/unlisted.rs has 2100 lines (over 2000) and is not in the exceptions list" "--prune never adds"
pass "--prune removes only stale entries"

# --record lists every file over the limit, sorted by path, under the standard header.
fresh record
lines 2100 src/z.rs; lines 2001 src/a.rs; lines 2000 src/edge.rs; commit files
run --record; expect_status 0 "--record"
[ "$(grep -v '^#' "$list")" = "$(printf 'src/a.rs 2001\nsrc/z.rs 2100')" ] || { out="$(cat "$list")"; fail "--record wrote the wrong entries"; }
grep -q '^# File size exceptions' "$list" || { out="$(cat "$list")"; fail "--record wrote no header"; }
run; expect_status 0 "the check after --record"
pass "--record lists every file over the limit"

# A malformed or duplicated entry is an error, not a silent skip.
fresh malformed
printf '# exceptions\nsrc/small.rs\n' > "$list"; commit malformed
run; expect_status 1 "a line with no size"
expect_out 'is not "<path> <lines>"' "a line with no size"
printf '# exceptions\nsrc/x.rs 2100\nsrc/x.rs 2200\n' > "$list"; commit dup
run; expect_status 1 "a duplicated entry"
expect_out "lists src/x.rs twice" "a duplicated entry"
pass "a malformed or duplicated entry fails"

# An unknown base is a setup error (exit 2), not a pass.
run no-such-rev; expect_status 2 "an unknown base"
pass "an unknown base is an error"

echo "check-file-sizes tests passed in $base"
