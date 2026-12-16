#!/usr/bin/env bash
# The sharding of the UI checks (#1105, story 2): split the click-throughs (and the visual check's
# own tests) across runners, and prove every test ran exactly once.
#
# A "list" is one test per line, "<binary><TAB><test>", where <binary> is the test binary's name
# without its hash (clickthrough, clickthrough_pack, visual) and <test> is libtest's own name
# (queue_headers::the_queue_shows_one_header_line_per_rule_with_its_controls). Two binaries can
# hold a test of the same name (the shared harness modules do), so a test is the pair.
#
#   ui-shards.sh list <binary-name> <path>        the tests a built binary holds, without its
#                                                 #[ignore]d ones (it runs `<path> --list`)
#   ui-shards.sh plan <shards> <list> [-e <test>]...
#                                                 "<shard><TAB><binary><TAB><test>" for every test:
#                                                 sorted, then dealt out in turn (shard 1 gets the
#                                                 1st, 1+N th ...), so each shard computes the same
#                                                 plan from the same list. A test named with -e is
#                                                 in EVERY shard (the visual check's own test, which
#                                                 splits the visual states itself).
#   ui-shards.sh cover <shards> <list> <plan> [-e <test>]...
#                                                 fails unless the plan holds every listed test in
#                                                 exactly one shard (an -e test in every shard,
#                                                 once each) and nothing else: names each test that
#                                                 is in no shard, in two or not in the list
#   ui-shards.sh tests-of <shard> <binary> <plan> the test names one shard runs of one binary
#   ui-shards.sh ran <binary>                     reads one binary's libtest output on stdin and
#                                                 prints "<binary><TAB><test>" for every test that
#                                                 ran (passed or failed; not the ignored ones)
#   ui-shards.sh verify <plan> <ran-file>...      fails unless the tests that ran, over all shards,
#                                                 are exactly the planned ones, each as often as
#                                                 planned: names each one that did not run, ran
#                                                 more often than planned or was not planned
#   ui-shards.sh states <shard-log>...            the visual states: each shard's log holds lines
#                                                 "visual-shard: <i>/<n> all <state>" (the whole
#                                                 gallery) and "visual-shard: <i>/<n> mine <state>"
#                                                 (the states it took); fails unless every shard
#                                                 reported, they saw the same gallery and each
#                                                 state is in exactly one shard
#   ui-shards.sh report-only <subcommand> [arguments]
#                                                 runs one of the proofs above, prints its output
#                                                 and exits 0 even when it fails, after one
#                                                 "::warning" line with what it said. The visual
#                                                 proofs run this way until story 1b: the visual
#                                                 check is report only, and a shard whose approve
#                                                 failed leaves no ran file and no log, which must
#                                                 show as a warning and never turn the run red
#
# Every failure names the test or state and exits 1; an empty list, plan or run is a failure, never
# a green. Tested by scripts/test-ui-shards.sh. Reads and writes no repository file. Kept to bash 3.2
# (macOS) with POSIX awk.
set -euo pipefail
export LC_ALL=C

die() {
  echo "ui-shards: $*" >&2
  exit 1
}

usage() {
  sed -n '2,/^set -euo/p' "$0" | sed -e '$d' -e 's/^# \{0,1\}//' >&2
  exit 2
}

whole_number() { # <what> <value>
  case "$2" in
    '' | *[!0-9]*) die "$1 must be a whole number of 1 or more, got '$2'" ;;
  esac
  [ "$2" -ge 1 ] || die "$1 must be 1 or more, got '$2'"
}

# A list, plan or ran file must exist; it may be empty only where the caller allows it.
need_file() { # <what> <path>
  [ -f "$2" ] || die "$1 '$2' does not exist"
}

# Names after -e into $replicated (a file, one test name per line).
replicated="$(mktemp)"
trap 'rm -f "$replicated"' EXIT
read_replicated() {
  : > "$replicated"
  while [ "$#" -gt 0 ]; do
    case "$1" in
      -e)
        [ "$#" -ge 2 ] || die "-e needs a test name"
        echo "$2" >> "$replicated"
        shift 2
        ;;
      *) die "unknown argument '$1'" ;;
    esac
  done
}

# The list without blank lines, sorted; refused when empty, malformed or holding a test twice.
clean_list() { # <list>
  need_file "the test list" "$1"
  local tmp
  tmp="$(mktemp)"
  awk -F'\t' 'NF == 0 { next } NF != 2 || $1 == "" || $2 == "" { bad = 1; print "ui-shards: malformed list line: " $0 > "/dev/stderr" } { print } END { exit bad }' "$1" | sort > "$tmp" ||
    { rm -f "$tmp"; die "the test list is malformed"; }
  if [ ! -s "$tmp" ]; then
    rm -f "$tmp"
    die "no tests in the list '$1': an empty list would run nothing and read as green"
  fi
  local dups
  dups="$(uniq -d "$tmp" | tr '\t' ' ')"
  if [ -n "$dups" ]; then
    echo "$dups" | sed 's/^/ui-shards: listed twice: /' >&2
    rm -f "$tmp"
    exit 1
  fi
  cat "$tmp"
  rm -f "$tmp"
}

cmd_list() {
  [ "$#" -eq 2 ] || usage
  local name="$1" path="$2" all ignored
  [ -x "$path" ] || die "the test binary '$path' is not an executable file"
  # A binary that cannot list its tests is a failure, not an empty list.
  all="$("$path" --list 2> /dev/null)" || die "'$path --list' failed"
  ignored="$("$path" --list --ignored 2> /dev/null)" || die "'$path --list --ignored' failed"
  # (awk adds the tab: BSD sed does not read \t in a replacement.)
  { printf '%s\n' "$ignored" | sed -n 's/: test$//p' | awk '{ print "I\t" $0 }'
    printf '%s\n' "$all" | sed -n 's/: test$//p' | awk '{ print "A\t" $0 }'; } |
    awk -F'\t' -v b="$name" '$1 == "I" { skip[$2] = 1; next } !($2 in skip) { print b "\t" $2 }'
}

cmd_plan() {
  [ "$#" -ge 2 ] || usage
  local n="$1" list="$2" sorted
  shift 2
  whole_number "the shard count" "$n"
  read_replicated "$@"
  sorted="$(mktemp)"
  clean_list "$list" > "$sorted" || { rm -f "$sorted"; exit 1; }
  # The replicated names come first; a file is told apart by name, not by record count (the first
  # file is empty when no -e was given).
  awk -F'\t' -v n="$n" '
    FILENAME == ARGV[1] { rep[$0] = 1; next }
    {
      if ($2 in rep) { for (s = 1; s <= n; s++) print s "\t" $1 "\t" $2 }
      else { print (i % n) + 1 "\t" $1 "\t" $2; i++ }
    }' "$replicated" "$sorted" || { rm -f "$sorted"; exit 1; }
  rm -f "$sorted"
}

cmd_cover() {
  [ "$#" -ge 3 ] || usage
  local n="$1" list="$2" plan="$3" sorted
  shift 3
  whole_number "the shard count" "$n"
  read_replicated "$@"
  need_file "the plan" "$plan"
  sorted="$(mktemp)"
  clean_list "$list" > "$sorted" || { rm -f "$sorted"; exit 1; }
  if [ ! -s "$plan" ]; then
    rm -f "$sorted"
    die "the plan '$plan' is empty: no test is in any shard"
  fi
  # Three inputs in one awk: the replicated names, the list, then the plan.
  awk -F'\t' -v n="$n" '
    FILENAME == ARGV[1] { rep[$0] = 1; next }
    FILENAME == ARGV[2] { listed[$1 "\t" $2] = 1; order[++count] = $1 "\t" $2; next }
    NF == 0 { next }
    {
      key = $2 "\t" $3
      if ($1 !~ /^[0-9]+$/ || $1 < 1 || $1 > n) {
        printf "ui-shards: shard %s is outside 1..%d: %s %s\n", $1, n, $2, $3; bad = 1; next
      }
      seen[key]++
      where[key] = (key in where) ? where[key] ", " $1 : $1
      inshard[key "\t" $1]++
    }
    END {
      for (k in seen) if (!(k in listed)) {
        split(k, p, "\t"); printf "ui-shards: not in the test list: %s %s\n", p[1], p[2]; bad = 1
      }
      for (i = 1; i <= count; i++) {
        k = order[i]; split(k, p, "\t")
        if (p[2] in rep) {
          for (s = 1; s <= n; s++) {
            c = inshard[k "\t" s] + 0
            if (c == 0) { printf "ui-shards: missing from shard %d (it runs in every shard): %s %s\n", s, p[1], p[2]; bad = 1 }
            else if (c > 1) { printf "ui-shards: in shard %d %d times: %s %s\n", s, c, p[1], p[2]; bad = 1 }
          }
        } else if (!(k in seen)) {
          printf "ui-shards: in no shard: %s %s\n", p[1], p[2]; bad = 1
        } else if (seen[k] > 1) {
          printf "ui-shards: in %d shards (%s): %s %s\n", seen[k], where[k], p[1], p[2]; bad = 1
        }
      }
      if (!bad) printf "ui-shards: %d tests, each in exactly one of %d shards\n", count, n
      exit bad
    }' "$replicated" "$sorted" "$plan" || { rm -f "$sorted"; exit 1; }
  rm -f "$sorted"
}

cmd_tests_of() {
  [ "$#" -eq 3 ] || usage
  whole_number "the shard number" "$1"
  need_file "the plan" "$3"
  awk -F'\t' -v s="$1" -v b="$2" '$1 == s && $2 == b { print $3 }' "$3"
}

cmd_ran() {
  [ "$#" -eq 1 ] || usage
  # libtest prints "test <name> ... ok" or "... FAILED" for a test that ran, "... ignored" for one
  # that did not, and "test result: ..." once at the end (it has no " ... ").
  tr -d '\r' | awk -v b="$1" '
    /^test .* \.\.\. (ok|FAILED)$/ {
      name = $0
      sub(/^test /, "", name)
      sub(/ \.\.\. (ok|FAILED)$/, "", name)
      sub(/ - should panic$/, "", name)
      print b "\t" name
    }'
}

cmd_verify() {
  [ "$#" -ge 2 ] || usage
  local plan="$1" f
  shift
  need_file "the plan" "$plan"
  for f in "$@"; do need_file "the ran file" "$f"; done
  [ -s "$plan" ] || die "the plan '$plan' is empty: nothing was planned to run"
  awk -F'\t' '
    FILENAME == ARGV[1] { if (NF) { planned[$2 "\t" $3]++; total++ }; next }
    NF { ran[$1 "\t" $2]++; ranTotal++ }
    END {
      for (k in planned) {
        split(k, p, "\t"); r = ran[k] + 0
        if (r == 0) { printf "ui-shards: did not run: %s %s\n", p[1], p[2]; bad = 1 }
        else if (r != planned[k]) { printf "ui-shards: ran %d times, planned %d: %s %s\n", r, planned[k], p[1], p[2]; bad = 1 }
      }
      for (k in ran) if (!(k in planned)) {
        split(k, p, "\t"); printf "ui-shards: ran but was not planned: %s %s\n", p[1], p[2]; bad = 1
      }
      printf "ui-shards: %d planned, %d ran\n", total, ranTotal
      exit bad
    }' "$plan" "$@" | sort | awk '{ print } /did not run|ran [0-9]+ times|not planned/ { bad = 1 } END { exit bad }'
}

cmd_states() {
  [ "$#" -ge 1 ] || usage
  local f
  for f in "$@"; do need_file "the shard log" "$f"; done
  awk '
    function fail(msg) { print "ui-shards: " msg; bad = 1 }
    /^visual-shard: [0-9]+\/[0-9]+ (all|mine) / {
      split($2, ix, "/"); shard = ix[1]; of = ix[2]; kind = $3
      state = $0; sub(/^visual-shard: [0-9]+\/[0-9]+ (all|mine) /, "", state)
      files[FILENAME] = 1
      if (!(FILENAME in myshard)) { myshard[FILENAME] = shard; myof[FILENAME] = of }
      if (myshard[FILENAME] != shard || myof[FILENAME] != of) fail(FILENAME ": its lines name more than one shard")
      if (kind == "all") {
        if ((FILENAME SUBSEP state) in sawall) fail("a gallery lists " state " twice in " FILENAME)
        sawall[FILENAME, state] = 1; allcount[state]++; allper[FILENAME]++
      } else {
        mine[state]++; wherem[state] = (state in wherem) ? wherem[state] ", " shard : shard
      }
    }
    END {
      nfiles = 0; for (f in files) nfiles++
      if (nfiles == 0) { fail("no visual-shard lines in any log: no shard reported its states"); exit 1 }
      for (i = 1; i <= ARGC - 1; i++) if (!(ARGV[i] in files)) fail("no visual-shard lines in " ARGV[i])
      of = ""; for (f in myof) { if (of == "") of = myof[f]; else if (of != myof[f]) fail("the shards disagree on how many there are") }
      if (nfiles != of) fail(of " shards expected, " nfiles " logs with states given")
      for (f in myshard) { if (seenshard[myshard[f]]++) fail("shard " myshard[f] " reported twice") }
      for (s = 1; s <= of; s++) if (!(s in seenshard)) fail("shard " s " of " of " did not report")
      total = 0
      for (st in allcount) {
        total++
        if (allcount[st] != nfiles) fail("the shards saw different galleries: " st " is in " allcount[st] " of " nfiles " galleries")
        if (!(st in mine)) fail("in no shard: " st)
        else if (mine[st] > 1) fail("in " mine[st] " shards (" wherem[st] "): " st)
      }
      for (st in mine) if (!(st in allcount)) fail("not in the gallery: " st)
      if (total == 0) fail("the galleries hold no states")
      if (!bad) printf "ui-shards: %d states in %d shards, each in exactly one\n", total, of
      exit bad
    }' "$@"
}

# A proof that is report only: the same proof with its verdict printed. A failure is shown as ONE
# warning line (newlines escaped as %0A so the annotation keeps all of it) instead of a failed run.
cmd_report_only() {
  [ "$#" -ge 1 ] || die "report-only needs a proof to run: report-only <subcommand> [arguments]"
  case "$1" in
    verify | states) ;;
    *) die "report-only runs verify or states, not '$1'" ;;
  esac
  local out status
  status=0
  out="$(bash "$0" "$@" 2>&1)" || status=$?
  [ -z "$out" ] || printf '%s\n' "$out"
  if [ "$status" -ne 0 ]; then
    local one_line
    one_line="$(printf '%s' "$out" | awk 'BEGIN { ORS = "" } NR > 1 { print "%0A" } { print }')"
    echo "::warning title=Visual proof (report only)::the proof '$1' failed (exit ${status}), and the visual check is report only until story 1b: ${one_line}"
  fi
  return 0
}

[ "$#" -ge 1 ] || usage
cmd="$1"
shift
case "$cmd" in
  list) cmd_list "$@" ;;
  plan) cmd_plan "$@" ;;
  cover) cmd_cover "$@" ;;
  tests-of) cmd_tests_of "$@" ;;
  ran) cmd_ran "$@" ;;
  verify) cmd_verify "$@" ;;
  states) cmd_states "$@" ;;
  report-only) cmd_report_only "$@" ;;
  *) usage ;;
esac
