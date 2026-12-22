#!/usr/bin/env bash
# Split the click-through tests across machines and prove none was lost (UI checks, Linux).
#
#   scripts/ui-shard.sh list <out-dir>
#       Ask every `clickthrough*` test binary for its tests. Writes <out-dir>/all.txt (every test)
#       and <out-dir>/ignored.txt (the `#[ignore]`d ones), one "<binary><TAB><test>" per line,
#       sorted, and <out-dir>/bins.txt ("<binary><TAB><path of its executable>"). Runs where cargo
#       and the built binaries are (inside the test image).
#   scripts/ui-shard.sh plan <all.txt> <shards> <k>
#       Print the tests of shard k (1 to <shards>): the line numbers of the sorted list that leave
#       the remainder k-1 when divided by <shards>. Same list in, same shard out, on every machine.
#   scripts/ui-shard.sh run <all.txt> <shards> <k> <out-dir>
#       Run shard k: each binary's executable (from bins.txt, next to all.txt) with its own tests
#       of the shard, `--exact`, `--no-fail-fast` semantics (a red binary does not stop the next). Writes <out-dir>/ran-<k>.txt, one
#       "<binary><TAB><test><TAB><ok|FAILED|ignored>" per test libtest reported, and
#       <out-dir>/log-<k>.txt. Exits 1 when any test failed, a binary did not run or no result
#       could be read.
#   scripts/ui-shard.sh verify <all.txt> <ignored.txt> <shards> <ran-dir>
#       The proof: the tests the shards RAN (ran-1.txt ... ran-<shards>.txt under <ran-dir>) equal
#       the full list minus the ignored ones, each exactly once. A missing or empty shard result, a
#       test run twice, a test never run and a test run that is not in the list each fail it, and
#       every difference is named. Exits 1 on any difference.
#
# Why this shape (docs/UI_TESTING.md, "UI checks on four machines"): the click-through tests of one
# binary take a process-wide lock (`support::serial()`, one Chrome install and one machine), so
# they run one at a time; the split is across machines, never more parallelism inside one. The
# tests run through libtest itself (the test binary with `--exact <names>`), the same runner as
# `scripts/clickthrough.sh`, one process per binary, started from the package folder as cargo does.
# The executables are run directly, not through `cargo test --test <binary>` once each: a cargo
# test run of ONE binary resolves features differently from the build job's run of all of them and
# rebuilt three crates (2 minutes) before every binary (the first run of this workflow). The split is computed from the list the built
# binaries print, so a new test lands in a shard with no edit anywhere.
#
# UI_SHARD_CARGO replaces `cargo` (the shell test, scripts/test-ui-shard.sh, stubs it).
# Kept to bash 3.2, the bash macOS ships. Stdlib tools only; reads no client data.

set -uo pipefail
export LC_ALL=C

root="$(cd "$(dirname "$0")/.." && pwd)"
cargo_cmd="${UI_SHARD_CARGO:-cargo}"
features="liveview-review"
package="camerata-ui"

usage() {
  sed -n '2,25p' "$0" | sed 's/^# \{0,1\}//' >&2
  exit 2
}

die() {
  echo "ui-shard: $1" >&2
  exit 1
}

# Every click-through binary and its tests, from `cargo test ... -- --list` (stderr has the
# "Running tests/<file>.rs (<path>)" header of each binary, stdout its list; both go to one pipe,
# in order). $1 = extra libtest arguments (--list or --list --ignored).
list_tests() {
  local extra="$1" out line bin exe
  # --color never, and the escape codes stripped anyway: CI sets CARGO_TERM_COLOR=always, and a
  # colored "Running" header would not match below (the first run of this script on a runner).
  out="$("$cargo_cmd" test --locked --color never -p "$package" --features "$features" --test 'clickthrough*' -- $extra 2>&1 | sed $'s/\x1b\\[[0-9;]*m//g')" \
    || { echo "$out" >&2; die "cargo could not list the click-through tests"; }
  bin=""
  while IFS= read -r line; do
    case "$line" in
      *"Running tests/"*)
        bin="${line#*Running tests/}"
        exe="${bin#*(}"
        exe="${exe%)*}"
        bin="${bin%%.rs*}"
        [ "$extra" != "--list" ] || printf '%s\t%s\n' "$bin" "$exe" >&3
        ;;
      *": test")
        [ -n "$bin" ] || die "a test was listed before any binary header: ${line}"
        printf '%s\t%s\n' "$bin" "${line%: test}"
        ;;
    esac
  done <<EOF
$out
EOF
}

cmd_list() {
  [ "$#" -eq 1 ] || usage
  local dir="$1"
  mkdir -p "$dir"
  # fd 3 carries "<binary><TAB><executable>" out of the listing, apart from the test lines on stdout
  list_tests "--list" 3> "${dir}/bins.txt" | sort > "${dir}/all.txt" || exit 1
  sort -o "${dir}/bins.txt" "${dir}/bins.txt"
  list_tests "--list --ignored" | sort > "${dir}/ignored.txt" || exit 1
  [ -s "${dir}/all.txt" ] || die "no click-through test was listed (an empty list proves nothing)"
  [ -s "${dir}/bins.txt" ] || die "no click-through test binary was listed"
  echo "ui-shard: $(wc -l < "${dir}/all.txt" | tr -d ' ') click-through tests, $(wc -l < "${dir}/ignored.txt" | tr -d ' ') ignored, in $(cut -f1 "${dir}/all.txt" | sort -u | wc -l | tr -d ' ') binaries"
}

check_shard_args() { # shards k
  case "$1" in '' | *[!0-9]* | 0) die "the shard count must be a positive number, not '${1}'" ;; esac
  case "$2" in '' | *[!0-9]* | 0) die "the shard number must be a positive number, not '${2}'" ;; esac
  [ "$2" -le "$1" ] || die "shard ${2} is outside 1 to ${1}"
}

cmd_plan() {
  [ "$#" -eq 3 ] || usage
  local all="$1" shards="$2" k="$3"
  check_shard_args "$shards" "$k"
  [ -s "$all" ] || die "the list ${all} is missing or empty"
  sort "$all" | awk -v n="$shards" -v k="$k" '(NR - 1) % n == k - 1'
}

cmd_run() {
  [ "$#" -eq 4 ] || usage
  local all="$1" shards="$2" k="$3" dir="$4"
  check_shard_args "$shards" "$k"
  [ -n "${CAMERATA_CHROME:-}" ] && [ -x "${CAMERATA_CHROME}" ] \
    || die "Google Chrome is not at: ${CAMERATA_CHROME:-(CAMERATA_CHROME is unset)}; the click-through tests need it and never skip"
  mkdir -p "$dir"
  local mine="${dir}/shard-${k}.txt" ran="${dir}/ran-${k}.txt" log="${dir}/log-${k}.txt"
  cmd_plan "$all" "$shards" "$k" > "$mine" || exit 1
  [ -s "$mine" ] || die "shard ${k} of ${shards} has no test (the list has fewer tests than shards)"
  : > "$ran"
  : > "$log"
  echo "ui-shard: shard ${k} of ${shards}: $(wc -l < "$mine" | tr -d ' ') tests in $(cut -f1 "$mine" | sort -u | wc -l | tr -d ' ') binaries"
  local bins exe workdir failed=0 bin names status one
  bins="$(dirname "$all")/bins.txt"
  [ -s "$bins" ] || die "${bins} is missing: it names the test executables (scripts/ui-shard.sh list writes it)"
  workdir="${UI_SHARD_CWD:-${root}/crates/ui}"
  for bin in $(cut -f1 "$mine" | sort -u); do
    names="$(awk -F'\t' -v b="$bin" '$1 == b { print $2 }' "$mine")"
    one="${dir}/out-${k}-${bin}.txt"
    echo "ui-shard: ${bin}: $(printf '%s\n' "$names" | wc -l | tr -d ' ') tests"
    exe="$(awk -F'\t' -v b="$bin" '$1 == b { print $2 }' "$bins" | head -n 1)"
    case "$exe" in /*) ;; *) exe="${root}/${exe}" ;; esac
    if [ ! -x "$exe" ]; then
      echo "ui-shard: the executable of ${bin} is not there: ${exe}" >&2
      failed=1
      continue
    fi
    # shellcheck disable=SC2086  # the names are split on purpose: one --exact filter each
    (cd "$workdir" && "$exe" --exact $names) 2>&1 | tee "$one"
    status="${PIPESTATUS[0]}"
    cat "$one" >> "$log"
    [ "$status" -eq 0 ] || { echo "ui-shard: ${bin} exited ${status}" >&2; failed=1; }
    # libtest's own lines, up to the failure report (a failing test's captured output follows
    # "failures:" and could hold text that looks like a result line).
    sed $'s/\x1b\\[[0-9;]*m//g' "$one" | awk -F' ' -v b="$bin" '
      /^failures:/ { stop = 1 }
      stop { next }
      /^test .* \.\.\. / {
        line = $0
        sub(/^test /, "", line)
        i = index(line, " ... ")
        name = substr(line, 1, i - 1)
        # libtest adds " - should panic" to a #[should_panic] test in a result line, not in --list.
        sub(/ - should panic$/, "", name)
        res = substr(line, i + 5)
        if (res ~ /^ok/) r = "ok"; else if (res ~ /^FAILED/) r = "FAILED"; else if (res ~ /^ignored/) r = "ignored"; else next
        printf "%s\t%s\t%s\n", b, name, r
      }' >> "$ran"
    rm -f "$one"
  done
  sort -o "$ran" "$ran"
  echo "ui-shard: shard ${k} reported $(wc -l < "$ran" | tr -d ' ') tests ($(grep -c "	FAILED$" "$ran" | tr -d ' ') failed, $(grep -c "	ignored$" "$ran" | tr -d ' ') ignored)"
  [ -s "$ran" ] || { echo "ui-shard: shard ${k} reported no test result" >&2; exit 1; }
  if grep -q "	FAILED$" "$ran"; then
    echo "ui-shard: failed tests of shard ${k}:" >&2
    grep "	FAILED$" "$ran" | cut -f1,2 | tr '\t' ' ' >&2
    failed=1
  fi
  exit "$failed"
}

cmd_verify() {
  [ "$#" -eq 4 ] || usage
  local all="$1" ignored="$2" shards="$3" dir="$4"
  check_shard_args "$shards" 1
  [ -s "$all" ] || die "the full list ${all} is missing or empty"
  [ -f "$ignored" ] || die "the ignored list ${ignored} is missing"
  local problems=0 k f
  # global, not local: the exit trap runs after this function has returned
  work="$(mktemp -d)"
  trap 'rm -rf "$work"' EXIT
  : > "${work}/ran-all"
  : > "${work}/ran-ignored"
  k=1
  while [ "$k" -le "$shards" ]; do
    f="$(find "$dir" -name "ran-${k}.txt" 2> /dev/null | head -n 1)"
    if [ -z "$f" ] || [ ! -s "$f" ]; then
      echo "MISMATCH shard ${k} of ${shards} left no result (the job did not run, was cancelled, or ran nothing)"
      problems=$((problems + 1))
    else
      awk -F'\t' '$3 != "ignored" { print $1 "\t" $2 }' "$f" >> "${work}/ran-all"
      awk -F'\t' '$3 == "ignored" { print $1 "\t" $2 }' "$f" >> "${work}/ran-ignored"
    fi
    k=$((k + 1))
  done
  sort "$all" > "${work}/all"
  sort "$ignored" > "${work}/ign"
  # (FILENAME == ARGV[1], not NR == FNR: with an empty first file NR == FNR holds for the second
  # file too, and the difference came out empty: the first run of this proof on 0 ignored tests.)
  # expected = all minus ignored (a sorted multiset difference; each line of ign removes one)
  awk 'FILENAME == ARGV[1] { skip[$0]++; next } skip[$0] > 0 { skip[$0]--; next } { print }' "${work}/ign" "${work}/all" | sort > "${work}/expected"
  sort "${work}/ran-all" > "${work}/ran"
  sort "${work}/ran-ignored" > "${work}/ranign"

  echo "full list of click-through tests: $(wc -l < "${work}/all" | tr -d ' ') tests, $(wc -l < "${work}/ign" | tr -d ' ') ignored, $(wc -l < "${work}/expected" | tr -d ' ') expected to run"
  echo "shards ran: $(wc -l < "${work}/ran" | tr -d ' ') tests, and reported $(wc -l < "${work}/ranign" | tr -d ' ') ignored, from ${shards} shards"
  if [ ! -s "${work}/expected" ]; then
    echo "MISMATCH the list has no test to expect (empty or unreadable list)"
    problems=$((problems + 1))
  fi
  # never run: expected minus ran. run but unexpected or twice: ran minus expected (a multiset).
  awk 'FILENAME == ARGV[1] { c[$0]++; next } c[$0] > 0 { c[$0]--; next } { print }' "${work}/ran" "${work}/expected" > "${work}/never"
  awk 'FILENAME == ARGV[1] { c[$0]++; next } c[$0] > 0 { c[$0]--; next } { print }' "${work}/expected" "${work}/ran" > "${work}/surplus"
  awk 'FILENAME == ARGV[1] { c[$0]++; next } c[$0] > 0 { c[$0]--; next } { print }' "${work}/ign" "${work}/ranign" > "${work}/ignsurplus"
  while IFS="$(printf '\t')" read -r b t; do
    [ -n "$b" ] || continue
    echo "MISMATCH in the list but never run: ${b} ${t}"
    problems=$((problems + 1))
  done < "${work}/never"
  while IFS="$(printf '\t')" read -r b t; do
    [ -n "$b" ] || continue
    if grep -q -F -x "$(printf '%s\t%s' "$b" "$t")" "${work}/expected"; then
      echo "MISMATCH run more than once: ${b} ${t}"
    else
      echo "MISMATCH run but not in the list: ${b} ${t}"
    fi
    problems=$((problems + 1))
  done < "${work}/surplus"
  while IFS="$(printf '\t')" read -r b t; do
    [ -n "$b" ] || continue
    echo "MISMATCH reported ignored but not an ignored test of the list: ${b} ${t}"
    problems=$((problems + 1))
  done < "${work}/ignsurplus"
  if [ "$problems" -ne 0 ]; then
    echo "FAIL: ${problems} difference(s): the shards did not run exactly the tests of the full list"
    exit 1
  fi
  echo "OK: the shards ran exactly the tests of the full list, each once"
}

[ "$#" -ge 1 ] || usage
sub="$1"
shift
case "$sub" in
  list) cmd_list "$@" ;;
  plan) cmd_plan "$@" ;;
  run) cmd_run "$@" ;;
  verify) cmd_verify "$@" ;;
  *) usage ;;
esac
