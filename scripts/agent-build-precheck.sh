#!/usr/bin/env bash
# Deterministic precheck for an agent pull request (#1416): finds prose, proof and merge slips with
# a script, so no paid review spends a round on them.
#
#   agent-build-precheck.sh <base-ref> <head-ref> <body-file>
#
# Exit 0: clean. Exit 1: at least one BLOCKING hit (check 3, 6 or 7). Exit 3: hits, but only
# warnings (checks 1, 2, 4 and 5: prose and proof format, owner 2026-12-18; fixed later as debt,
# never a reason for a round). One line per hit, "check N: <where>: <what>". Exit 2: the precheck
# itself could not run (missing body file, unreadable ref, internal error); nothing is ever reported
# clean by default, so a caller treats every exit other than 0 and 3 as a failure.
#
# Text checked (checks 1 to 3): added lines of *.md files in <base>...<head>, the body file and the
# message of each commit new on <head> (commits already on the base are not checked).
#   1. no em dash or en dash.
#   2. no serial comma: ", and" or ", or" after at least two short comma separated items in one
#      sentence. A heuristic: each hit prints the phrase. Text in backticks and fenced blocks is skipped.
#   3. every rule ID cited is defined in AGENTS.md or CONVENTIONS.md on the base.
# Body checks:
#   4. a `Smoke test:` line, a `Self-check` heading and a `Not done` heading.
#   5. each cargo or script test command under the `How it was tested` heading is followed, in the
#      same block or in the first fenced block after it (blank lines or one short prose line between),
#      by a pasted result line (`test result:` for cargo, PASS or FAIL otherwise).
# Diff checks:
#   6. every #[test] function the diff removes is named in the body.
#   7. `git merge-tree --write-tree <base> <head>` is clean. With PRECHECK_MERGE_BASE set (a ref), check
#      7 merges into that ref instead, and only check 7: the autopilot sets it to the integration
#      branch for a later round whose base is an earlier round of the same story, because the merge
#      gate squashes the story onto the integration branch, not onto that round.
# Tested by scripts/test-agent-build-precheck.sh. Bash 3.2.

set -uo pipefail

die() { echo "agent-precheck: error: $1" >&2; exit 2; }

[ "$#" -eq 3 ] || die "usage: agent-build-precheck.sh <base-ref> <head-ref> <body-file>"
base="$1"; head="$2"; body="$3"
[ -f "$body" ] && [ -r "$body" ] || die "the body file is missing or unreadable: $body"
git rev-parse --verify --quiet "${base}^{commit}" > /dev/null || die "the base ref is unreadable: $base"
git rev-parse --verify --quiet "${head}^{commit}" > /dev/null || die "the head ref is unreadable: $head"
merge_base="${PRECHECK_MERGE_BASE:-$base}"
git rev-parse --verify --quiet "${merge_base}^{commit}" > /dev/null || die "the merge base ref is unreadable: $merge_base"

tmp="$(mktemp -d "${TMPDIR:-/tmp}/agent-precheck.XXXXXX")" || die "no temp folder"
trap 'rm -rf "$tmp"' EXIT
hits="$tmp/hits"
lines="$tmp/lines.tsv"
: > "$hits" || die "no temp file"
: > "$lines" || die "no temp file"

EM="$(printf '\342\200\224')"
EN="$(printf '\342\200\223')"
RULE_RE='[A-Z][A-Z0-9]*(-[A-Z0-9]+)+-[0-9]+'

# --- collect the text: label TAB line number TAB text ---
awk '{ printf "body\t%d\t%s\n", NR, $0 }' "$body" >> "$lines" || die "could not read the body"

git -c core.quotepath=off diff --unified=0 --no-color "${base}...${head}" -- '*.md' > "$tmp/mddiff" || die "could not diff $base...$head"
awk '
  /^diff --git/ { inhunk = 0; next }
  !inhunk && /^\+\+\+ / { f = $0; sub(/^\+\+\+ (b\/)?/, "", f); next }
  /^@@ / { inhunk = 1; h = $3; sub(/^\+/, "", h); split(h, b, ","); ln = b[1] + 0; next }
  inhunk && /^\+/ { printf "%s\t%d\t%s\n", f, ln, substr($0, 2); ln++ }
' "$tmp/mddiff" >> "$lines" || die "could not read the md diff"

git rev-list "${base}..${head}" > "$tmp/commits" || die "could not list the new commits"
while read -r c; do
  git log -1 --format=%B "$c" | awk -v l="commit ${c:0:7}" '{ printf "%s\t%d\t%s\n", l, NR, $0 }' >> "$lines" || die "could not read commit $c"
done < "$tmp/commits"

# --- 1: em and en dashes ---
dash="$(grep -F -e "$EM" -e "$EN" "$lines")"; rc=$?
[ "$rc" -le 1 ] || die "the dash search failed"
if [ -n "$dash" ]; then
  printf '%s\n' "$dash" | awk -F'\t' '{ printf "check 1: %s:%s: an em dash or an en dash\n", $1, $2 }' >> "$hits"
fi

# --- 2: serial commas ---
awk -F'\t' '
  function words(s,   t, k) { t = s; gsub(/^[ ]+|[ ]+$/, "", t); if (t == "") return 0; return split(t, k, /[ ]+/) }
  # One paragraph is scanned at a time: consecutive lines of one label (with consecutive line
  # numbers) and no blank line between are joined, so a list wrapped over two lines is seen whole.
  # The hit names the first line.
  function scan(lab, num, txt,   ns, s, np, i, a, b, ph) {
    gsub(/`[^`]*`/, "code", txt)
    ns = split(txt, sent, /[.;:!?]( |$)/)
    for (s = 1; s <= ns; s++) {
      np = split(sent[s], p, ",")
      for (i = 3; i <= np; i++) {
        if (p[i] ~ /^ (and|or) /) {
          a = words(p[i-1]); b = words(p[i-2])
          if (a >= 1 && a <= 5 && b >= 1 && (i - 2 == 1 || b <= 5)) {
            ph = p[i-2] "," p[i-1] "," p[i]
            gsub(/^[ ]+/, "", ph)
            printf "check 2: %s:%s: a serial comma in: %s\n", lab, num, substr(ph, (length(ph) > 100 ? length(ph) - 99 : 1))
            break
          }
        }
      }
    }
  }
  function flushp() { if (buf != "") scan(buflabel, bufln, buf); buf = "" }
  {
    label = $1; ln = $2; text = $0; sub(/^[^\t]*\t[^\t]*\t/, "", text)
    if (label != cur) { flushp(); cur = label; fence = 0; prevln = -1 }
    if (text ~ /^[ ]*```/) { flushp(); fence = !fence; next }
    if (fence) next
    if (text ~ /^[ ]*$/) { flushp(); next }
    if (buf != "" && ln == prevln + 1) buf = buf " " text
    else { flushp(); buf = text; bufln = ln; buflabel = label }
    prevln = ln
  }
  END { flushp() }
' "$lines" >> "$hits" || die "the serial comma check failed"

# --- 3: rule IDs ---
: > "$tmp/defined"
for f in AGENTS.md CONVENTIONS.md; do
  if git cat-file -e "${base}:${f}" 2> /dev/null; then
    git show "${base}:${f}" | grep -o -E "$RULE_RE" >> "$tmp/defined"
    [ "${PIPESTATUS[0]}" -eq 0 ] || die "could not read $f on the base"
  fi
done
awk -F'\t' -v re="$RULE_RE" '
  {
    label = $1; ln = $2; text = $0; sub(/^[^\t]*\t[^\t]*\t/, "", text)
    while (match(text, re)) {
      id = substr(text, RSTART, RLENGTH)
      # Advisory identifiers fit the pattern but are not rules.
      if (id !~ /^(RUSTSEC|CVE|GHSA)-/) print label "\t" ln "\t" id
      text = substr(text, RSTART + RLENGTH)
    }
  }
' "$lines" > "$tmp/cited" || die "the rule ID search failed"
while IFS="$(printf '\t')" read -r label ln id; do
  if ! grep -q -x -F -- "$id" "$tmp/defined"; then
    echo "check 3: ${label}:${ln}: rule ID ${id} is not defined in AGENTS.md or CONVENTIONS.md on the base" >> "$hits"
  fi
done < "$tmp/cited"

# --- 4: the body sections ---
grep -q '^Smoke test:' "$body" || echo "check 4: body: no line starting 'Smoke test:'" >> "$hits"
grep -E -i -q '^#{1,6}[ ]+Self-check' "$body" || echo "check 4: body: no 'Self-check' heading" >> "$hits"
grep -E -i -q '^#{1,6}[ ]+Not done' "$body" || echo "check 4: body: no 'Not done' heading" >> "$hits"

# --- 5: each test command has a pasted result line in the same block ---
awk '
  function iscmd(s) { return (s ~ /cargo test/ || s ~ /scripts\/test-[A-Za-z0-9._-]+\.sh/) }
  function flush() { if (pend) { printf "check 5: body:%d: no result line follows: %s\n", pendln, substr(pendtxt, 1, 80); pend = 0 } }
  BEGIN { sec = 0; fence = 0; pend = 0; found = 0; blank = 0; prose = 0; pendfence = 0 }
  {
    line = $0
    if (!fence && line ~ /^#+[ ]/) {
      lvl = match(line, /[^#]/) - 1
      if (sec && lvl > seclvl) next
      flush()
      sec = (tolower(line) ~ /how it was tested|tested|testing/) ? 1 : 0
      if (sec) { found = 1; seclvl = lvl }
      next
    }
    if (!sec) next
    if (line ~ /^[ ]*```/) {
      if (fence) { flush(); fence = 0; next }
      # An opening fence keeps a command outside any fence pending when only blank lines or one short
      # prose line sit between them: its result line may be pasted in this first block.
      if (pend && (pendfence || prose > 1)) flush()
      if (pend) pendfence = 1
      fence = 1; next
    }
    if (line ~ /^[ ]*$/) { if (!fence) blank = 1; next }
    if (iscmd(line)) { flush(); pend = 1; pendln = NR; pendtxt = line; pendcargo = (line ~ /cargo test/); pendfence = fence; prose = 0; blank = 0; next }
    if (pend) {
      if (!fence && blank) { flush(); next }
      if (pendcargo) { if (line ~ /test result:/) { pend = 0; next } }
      else if (line ~ /PASS|FAIL|passed|failed/) { pend = 0; next }
      # Any other line outside a fence: a new paragraph (after a blank line) ends the block, a prose
      # line in the same paragraph is counted, and a long one counts twice.
      if (!fence) prose += (length(line) > 160) ? 2 : 1
    }
  }
  END { flush(); if (!found) print "check 5: body: no \"How it was tested\" heading" }
' "$body" >> "$hits" || die "the test command check failed"

# --- 6: removed tests are named in the body ---
git -c core.quotepath=off diff --unified=3 --no-color "${base}...${head}" > "$tmp/fulldiff" || die "could not diff $base...$head"
awk '
  /^diff --git/ { if (pend) rem[f "\t?"] = 1; inhunk = 0; pend = 0; next }
  !inhunk && /^\+\+\+ / { f = $0; sub(/^\+\+\+ (b\/)?/, "", f); next }
  /^@@ / { if (pend) rem[f "\t?"] = 1; pend = 0; inhunk = 1; next }
  !inhunk { next }
  {
    c = substr($0, 1, 1); t = substr($0, 2)
    if (c == "+") {
      if (match(t, /fn[ ]+[A-Za-z0-9_]+/)) { nm = substr(t, RSTART, RLENGTH); sub(/fn[ ]+/, "", nm); added[nm] = 1 }
      next
    }
    if (pend) {
      if (t ~ /^[ ]*#\[/ || t ~ /^[ ]*(\/\/.*)?$/) next
      if (match(t, /fn[ ]+[A-Za-z0-9_]+/)) { nm = substr(t, RSTART, RLENGTH); sub(/fn[ ]+/, "", nm); rem[f "\t" nm] = 1 }
      else rem[f "\t?"] = 1
      pend = 0
    }
    if (c == "-" && t ~ /^[ ]*#\[([A-Za-z_]+::)*test(\(.*\))?\]/) pend = 1
  }
  END {
    if (pend) rem[f "\t?"] = 1
    for (k in rem) { split(k, a, "\t"); if (!(a[2] in added)) print k }
  }
' "$tmp/fulldiff" > "$tmp/removed" || die "the removed test search failed"
while IFS="$(printf '\t')" read -r f nm; do
  if [ "$nm" = "?" ]; then
    echo "check 6: ${f}: a #[test] attribute was removed and no function name could be read; name the test in the body" >> "$hits"
  elif ! grep -q -w -F -- "$nm" "$body"; then
    echo "check 6: ${f}: the removed test ${nm} is not named in the body" >> "$hits"
  fi
done < "$tmp/removed"

# --- 7: the merge with the base (or PRECHECK_MERGE_BASE) is clean ---
git merge-tree --write-tree "$merge_base" "$head" > "$tmp/merge" 2> "$tmp/merge.err"; rc=$?
if [ "$rc" -eq 1 ]; then
  echo "check 7: ${head} does not merge cleanly into ${merge_base}: $(grep '^CONFLICT' "$tmp/merge" | head -n 3 | tr '\n' ' ')" >> "$hits"
elif [ "$rc" -ne 0 ]; then
  die "git merge-tree failed (exit $rc): $(head -n 1 "$tmp/merge.err")"
fi

if [ -s "$hits" ]; then
  cat "$hits"
  # Prose and proof format (checks 1, 2, 4 and 5) are warnings, never blocking (owner, 2026-12-18):
  # they are reported and fixed later as debt, but a round is never spent on them. Only a rule ID that
  # is not defined (3), a removed test not named (6) or a merge conflict (7) blocks.
  if grep -q -E '^check [367]:' "$hits"; then exit 1; fi
  exit 3
fi
exit 0
