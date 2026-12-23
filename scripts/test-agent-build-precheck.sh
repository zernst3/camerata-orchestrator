#!/usr/bin/env bash
# Shell test for agent-build-precheck.sh (#1416). A throwaway repo stands in for the base and each
# case is a branch cut from its main. Every check has a case that must hit and cases that must not
# (the false hits the rulings name). A failed case prints a FAIL line and the run goes on, so one
# run shows every check that is broken; the exit code is 1 when any case failed. Leaves the temp
# folder. Bash 3.2.
set -u
here="$(cd "$(dirname "$0")" && pwd)"
PRE="$here/agent-build-precheck.sh"
T="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/agent-precheck-test.XXXXXX")" && pwd -P)"
cases=0
failed=0
fail() { echo "FAIL: $1" >&2; failed=$((failed + 1)); }
ok() { cases=$((cases + 1)); }

EM="$(printf '\342\200\224')"
EN="$(printf '\342\200\223')"
FENCE='```'

git init -q -b main "$T/repo"
cd "$T/repo" || exit 1
git config user.email t@example.test
git config user.name t
mkdir -p src docs
printf '### RUST-DOMAIN-2 - Newtype IDs\n' > AGENTS.md
printf '### ARCH-TEST-1 - A rule\n' > CONVENTIONS.md
printf 'Only here: OTHER-ONLY-7.\n' > docs/other.md
printf 'base\n' > conflict.txt
printf 'Clean base text\n' > README.md
cat > src/lib.rs <<'RS'
#[test]
fn keeps_alpha() {}

#[test]
fn keeps_beta() {}

#[tokio::test]
async fn keeps_gamma() {}
RS
printf 'fn x() {}\n#[test]\n' > src/tail.rs
printf 'line one\nkept line\nline three\n' > docs/gap.md
git add -A
git commit -q -m "base commit with a dash $EM already on main"

newhead() { git checkout -q -f -B "$1" main; }
commit() { # message
  git add -A
  git commit -q -m "$1"
}
write() { # path text
  mkdir -p "$(dirname "$1")"
  printf '%s\n' "$2" > "$1"
}

# mkbody <file>: a body that passes every check, with each part replaceable through B_* variables
mkbody() {
  {
    echo "## What changed"
    printf '%s\n' "${B_WHAT-Added a thing.}"
    echo
    echo "## How it was tested"
    printf '%s\n' "${B_TESTED-${FENCE}
scripts/test-x.sh
PASS: all 3 cases
${FENCE}}"
    echo
    [ -z "${B_SMOKE-Smoke test: ran it by hand and saw it work.}" ] || printf '%s\n\n' "${B_SMOKE-Smoke test: ran it by hand and saw it work.}"
    [ -n "${B_NOSELF:-}" ] || printf '## Self-check\nDone.\n\n'
    [ -n "${B_NONOTDONE:-}" ] || printf '## Not done\nNothing.\n\n'
    echo '🤖 Generated with [Claude Code](https://claude.com/claude-code)'
  } > "$1"
}

n=0
out="$T/out"
rc=0
run() { # head [body-file]; sets rc
  n=$((n + 1))
  local body="${2:-$T/body-default.md}"
  "$PRE" main "$1" "$body" > "$out" 2>&1
  rc=$?
}
want_hit() { # label check-number
  ok
  # Checks 3, 6 and 7 block (exit 1). Checks 1, 2, 4 and 5 are warnings (owner, 2026-12-18): exit 3
  # when they are the only hits, exit 1 only when a blocking hit is in the same output.
  local want=3
  case "$2" in 3 | 6 | 7) want=1 ;; esac
  if grep -q -E '^check [367]:' "$out"; then want=1; fi
  [ "$rc" -eq "$want" ] || { fail "$1: exit $rc, wanted $want ($(head -n 3 "$out" | tr '\n' '|'))"; return; }
  grep -q "^check $2:" "$out" || fail "$1: no 'check $2:' line ($(head -n 3 "$out" | tr '\n' '|'))"
}
want_no_hit() { # label check-number
  ok
  if grep -q "^check $2:" "$out"; then fail "$1: false hit on check $2 ($(grep "^check $2:" "$out" | head -n 1))"; fi
}
want_out() { # label fixed-text: the output holds this exact text
  ok
  grep -q -F -- "$2" "$out" || fail "$1: output lacks '$2' ($(head -n 3 "$out" | tr '\n' '|'))"
}
want_clean() { # label
  ok
  [ "$rc" -eq 0 ] || fail "$1: exit $rc, wanted 0 ($(head -n 3 "$out" | tr '\n' '|'))"
}
want_error() { # label
  ok
  [ "$rc" -eq 2 ] || fail "$1: exit $rc, wanted 2 ($(head -n 3 "$out" | tr '\n' '|'))"
  if [ "$rc" -eq 0 ]; then fail "$1: an error ended as success"; fi
}

mkbody "$T/body-default.md"

# the baseline: clean text, a clean body, a commit message that is clean
newhead clean; write docs/new.md "A clean line."; commit "Add a doc"
run clean; want_clean "baseline"

# 1. em and en dashes in added md lines, the body and the new commit messages
newhead d1; write docs/d.md "Text $EM with an em dash."; commit "Add a doc"
run d1; want_hit "em dash in an added md line" 1
newhead d2; write docs/d.md "Text $EN with an en dash."; commit "Add a doc"
run d2; want_hit "en dash in an added md line" 1
newhead d3; write docs/new.md "Clean."; commit "Add a doc"
B_WHAT="Body text $EM dash." mkbody "$T/b-d3.md"
run d3 "$T/b-d3.md"; want_hit "em dash in the body" 1
newhead d4; write docs/new.md "Clean."; commit "Fix it $EM and more"
run d4; want_hit "em dash in a new commit message" 1
newhead d5; write src/x.rs "// comment $EM here"; commit "Add code"
run d5; want_no_hit "dash in a non-md file is not checked" 1
newhead d6; write docs/new.md "Clean."; commit "Add a doc"
run d6; want_no_hit "a dash in a commit already on main is not checked" 1

# 2. serial commas
newhead c1; write docs/c.md "We bought apples, pears, and plums."; commit "Add a doc"
run c1; want_hit "serial comma and" 2
newhead c2; write docs/c.md "We can use red, green, or blue."; commit "Add a doc"
run c2; want_hit "serial comma or" 2
newhead c3; write docs/c.md "We bought apples, pears and plums."; commit "Add a doc"
run c3; want_no_hit "A, B and C passes" 2
newhead c4; write docs/c.md "The build ran, and the test passed."; commit "Add a doc"
run c4; want_no_hit "two clauses joined by , and pass" 2
newhead c5; write docs/c.md 'Write `a, b, and c` as shown.'; commit "Add a doc"
run c5; want_no_hit "a list inside backticks is skipped" 2
newhead c6; write docs/c.md "The build ran, or the test did."; commit "Add a doc"
run c6; want_no_hit "two clauses joined by , or pass" 2
B_WHAT="We bought apples, pears, and plums." mkbody "$T/b-c7.md"
newhead c7; write docs/new.md "Clean."; commit "Add a doc"
run c7 "$T/b-c7.md"; want_hit "serial comma in the body" 2
newhead c8; write docs/new.md "Clean."; commit "We bought apples, pears, and plums"
run c8; want_hit "serial comma in a new commit message" 2
B_WHAT="$(printf '%s\n%s\n%s\n%s' "$FENCE" 'a, b, and c' "$FENCE" 'Done.')" mkbody "$T/b-c9.md"
newhead c9; write docs/new.md "Clean."; commit "Add a doc"
run c9 "$T/b-c9.md"; want_no_hit "a fenced block is skipped" 2
newhead c11; write docs/c.md "When the long build step finished on the runner, it passed, and we shipped."; commit "Add a doc"
run c11; want_hit "a long intro clause then a short item is flagged (known false hit, recall wins)" 2
newhead c13; write docs/c.md 'It reads `a.md`, `b.md`, and `c.md` there.'; commit "Add a doc"
run c13; want_hit "a list of backticked items" 2
newhead c14; write docs/c.md "The precheck now also reads the docs, the prompt, and the body."; commit "Add a doc"
run c14; want_hit "a list after a lead-in longer than five words" 2
newhead c15; write docs/c.md "We use the builder, the prompt,
and the docs."; commit "Add a doc"
run c15; want_hit "a list wrapped over two added lines" 2
newhead c16; write docs/c.md "We use the builder, the prompt,

and the docs."; commit "Add a doc"
run c16; want_no_hit "a blank line ends the paragraph" 2
newhead c18; write docs/gap.md "We use the builder, the prompt,
kept line
and the docs."; commit "Add a doc"
run c18; want_no_hit "added lines with an unchanged line between are not one paragraph" 2
newhead c17; write docs/c.md "We use the builder, the prompt,
- and the docs."; commit "Add a doc"
run c17; want_no_hit "a list item starts a new paragraph" 2
newhead c12; write docs/c.md "We fixed it, then ran all the long test suites again, and left."; commit "Add a doc"
run c12; want_no_hit "a long clause before , and is not a list item" 2
newhead c10; write docs/c.md "One sentence ends. Then we bought apples, pears, and plums."; commit "Add a doc"
run c10; want_hit "serial comma in the second sentence" 2

# 3. rule IDs defined in AGENTS.md or CONVENTIONS.md on the base
B_WHAT="Follows FAKE-RULE-9 here." mkbody "$T/b-r1.md"
newhead r1; write docs/new.md "Clean."; commit "Add a doc"
run r1 "$T/b-r1.md"; want_hit "a rule ID that does not exist" 3
B_WHAT="Follows RUST-DOMAIN-2 and ARCH-TEST-1 here." mkbody "$T/b-r2.md"
run r1 "$T/b-r2.md"; want_no_hit "defined rule IDs pass" 3
B_WHAT="Follows OTHER-ONLY-7 here." mkbody "$T/b-r3.md"
run r1 "$T/b-r3.md"; want_hit "an ID that appears only outside AGENTS.md and CONVENTIONS.md" 3
newhead r4; write docs/new.md "See NEW-RULE-5."; commit "Add a doc"
run r4; want_hit "an ID in an added md line" 3
newhead r5; write docs/new.md "Clean."; commit "Per GHOST-RULE-3"
run r5; want_hit "an ID in a commit message" 3
newhead r6; write AGENTS.md "### NEW-RULE-5 - Added by this PR"; commit "Add a rule"
B_WHAT="Follows NEW-RULE-5 here." mkbody "$T/b-r6.md"
run r6 "$T/b-r6.md"; want_hit "an ID defined only by the PR itself is not defined on the base" 3
newhead r8; write docs/new.md "Fixes RUSTSEC-2024-0370."; commit "Add a doc"
run r8; want_no_hit "a RUSTSEC id is not a rule ID" 3
newhead r9; write docs/new.md "Fixes CVE-2026-1234."; commit "Add a doc"
run r9; want_no_hit "a CVE id is not a rule ID" 3
newhead r10; write docs/new.md "Fixes GHSA-ABCD-EFGH-1234."; commit "Add a doc"
run r10; want_no_hit "a GHSA id is not a rule ID" 3
newhead r7; write docs/new.md "Version SHA-256 and UTF-8 text."; commit "Add a doc"
run r7; want_no_hit "SHA-256 and UTF-8 are not rule IDs" 3

# 4. the body has a Smoke test line, a Self-check section and a Not done section
B_SMOKE="" mkbody "$T/b-s1.md"
run clean "$T/b-s1.md"; want_hit "no Smoke test line" 4
B_NOSELF=1 mkbody "$T/b-s2.md"
run clean "$T/b-s2.md"; want_hit "no Self-check section" 4
B_NONOTDONE=1 mkbody "$T/b-s3.md"
run clean "$T/b-s3.md"; want_hit "no Not done section" 4
B_SMOKE="Smoke test: x" mkbody "$T/b-s4.md"
run clean "$T/b-s4.md"; want_no_hit "a body with all three passes" 4
printf '## What changed\nx\n\nSmoke test: ran it.\n\nThe self-check passed.\n\n## Not done\nx\n' > "$T/b-s5.md"
run clean "$T/b-s5.md"; want_hit "prose that mentions the words is not a section" 4
want_out "prose that mentions Self-check is named as the missing heading" "check 4: body: no 'Self-check' heading"
printf '## What changed\nx\n\nThe self-check passed.\n\n## Not done\nx\n' > "$T/b-s6.md"
run clean "$T/b-s6.md"; want_out "a body with no Smoke test line is named" "check 4: body: no line starting 'Smoke test:'"
printf '## What changed\nI ran it. Smoke test: it worked.\n\n## Self-check\nx\n\n## Not done\nx\n' > "$T/b-s7.md"
run clean "$T/b-s7.md"; want_out "a Smoke test phrase inside a line is not a Smoke test line" "check 4: body: no line starting 'Smoke test:'"

# 5. each listed test command is followed by a pasted result line in the same block
B_TESTED="${FENCE}
cargo test --locked -p core
${FENCE}" mkbody "$T/b-t1.md"
run clean "$T/b-t1.md"; want_hit "a cargo test with no result line" 5
B_TESTED="${FENCE}
cargo test --locked -p core
test result: ok. 3 passed; 0 failed
${FENCE}" mkbody "$T/b-t2.md"
run clean "$T/b-t2.md"; want_no_hit "a cargo test with its result line" 5
B_TESTED="${FENCE}
scripts/test-x.sh
running things
${FENCE}" mkbody "$T/b-t3.md"
run clean "$T/b-t3.md"; want_hit "a script test with no PASS or FAIL line" 5
B_TESTED="${FENCE}
scripts/test-x.sh
FAIL: 2 of 9 cases failed
${FENCE}" mkbody "$T/b-t4.md"
run clean "$T/b-t4.md"; want_no_hit "a script test with a FAIL summary line" 5
B_TESTED="Ran scripts/test-x.sh

PASS: all 3 cases" mkbody "$T/b-t5.md"
run clean "$T/b-t5.md"; want_hit "a result in another paragraph is not the same block" 5
B_TESTED="${FENCE}
cargo test -p a
scripts/test-x.sh
PASS: all 3 cases
${FENCE}" mkbody "$T/b-t6.md"
run clean "$T/b-t6.md"; want_hit "two commands with one result" 5
B_TESTED="${FENCE}
cargo test --locked -p core
running 3 tests
${FENCE}" mkbody "$T/b-t11.md"
run clean "$T/b-t11.md"; want_hit "a cargo test followed by a line that is not a result" 5
B_TESTED="### Red run
${FENCE}
cargo test --locked -p core
${FENCE}" mkbody "$T/b-t12.md"
run clean "$T/b-t12.md"; want_hit "a command under a sub-heading of the tested section" 5
printf '## What changed\nx\n\nSmoke test: ran it.\n\n## Self-check\nx\n\n## Not done\nx\n' > "$T/b-t7.md"
run clean "$T/b-t7.md"; want_hit "no How it was tested section" 5
B_TESTED="Ran cargo test --locked and it passed." mkbody "$T/b-t8.md"
run clean "$T/b-t8.md"; want_hit "a prose claim with no pasted line" 5
B_TESTED="${FENCE}
scripts/in-test-image.sh run cargo test --locked -p core
running 3 tests
test result: ok. 3 passed; 0 failed
${FENCE}" mkbody "$T/b-t9.md"
run clean "$T/b-t9.md"; want_no_hit "a cargo test run through the image with its result" 5
printf '## What changed\nx\n\n## How it was tested\n%s\nscripts/test-x.sh\n%s\n\nSmoke test: ran it.\n\n## Self-check\nx\n\n## Not done\nI did not run cargo test.\n' "$FENCE" "$FENCE" > "$T/b-t10.md"
run clean "$T/b-t10.md"; want_hit "a command in the tested section with no result, and Not done text is not read" 5

# 5b. a result line pasted in the first fenced block after a command given outside any fence
B_TESTED="Ran it:

\`scripts/test-x.sh\`

${FENCE}
running things
PASS: all 3 cases
${FENCE}" mkbody "$T/b-f1.md"
run clean "$T/b-f1.md"; want_no_hit "a command, a blank line and a fence holding its result" 5
B_TESTED="\`cargo test --locked -p core\`
${FENCE}
test result: ok. 3 passed; 0 failed
${FENCE}" mkbody "$T/b-f2.md"
run clean "$T/b-f2.md"; want_no_hit "a command and a fence holding its result with no blank line" 5
B_TESTED="\`cargo test --locked -p core\`
Output follows.

${FENCE}
test result: ok. 3 passed; 0 failed
${FENCE}" mkbody "$T/b-f3.md"
run clean "$T/b-f3.md"; want_no_hit "one short prose line between the command and the fence" 5
B_TESTED="\`cargo test --locked -p core\`
First line of prose.
Second line of prose.

${FENCE}
test result: ok. 3 passed; 0 failed
${FENCE}" mkbody "$T/b-f4.md"
run clean "$T/b-f4.md"; want_hit "two prose lines between the command and the fence" 5
B_TESTED="\`cargo test --locked -p core\`

${FENCE}
some diff text
${FENCE}" mkbody "$T/b-f5.md"
run clean "$T/b-f5.md"; want_hit "the next fenced block holds no result line" 5
B_TESTED="\`cargo test --locked -p core\`

${FENCE}
some diff text
${FENCE}

${FENCE}
test result: ok. 3 passed; 0 failed
${FENCE}" mkbody "$T/b-f6.md"
run clean "$T/b-f6.md"; want_hit "the result sits in the second fence, not the first" 5
B_TESTED="\`cargo test --locked -p core\`

\`scripts/test-x.sh\`

${FENCE}
PASS: all 3 cases
${FENCE}" mkbody "$T/b-f7.md"
run clean "$T/b-f7.md"; want_out "another command comes before any result" "check 5: body:"
B_TESTED="\`scripts/test-x.sh\`

Nothing was pasted for it." mkbody "$T/b-f8.md"
run clean "$T/b-f8.md"; want_hit "no fence and no result follow" 5
B_TESTED="\`scripts/test-x.sh\`

Prose in a new paragraph.

${FENCE}
PASS: all 3 cases
${FENCE}" mkbody "$T/b-f9.md"
run clean "$T/b-f9.md"; want_hit "a new paragraph of prose sits before the fence" 5

# 6. every removed #[test] function is named in the body
newhead t1
cat > src/lib.rs <<'RS'
#[test]
fn keeps_beta() {}

#[tokio::test]
async fn keeps_gamma() {}
RS
commit "Remove a test"
run t1; want_hit "a removed test not named" 6
B_WHAT="Removed keeps_alpha because it was a duplicate." mkbody "$T/b-x1.md"
run t1 "$T/b-x1.md"; want_no_hit "a removed test named in the body" 6
newhead t2
cat > src/lib.rs <<'RS'
#[test]
fn keeps_alpha() {}

#[test]
fn keeps_beta() {}
RS
commit "Remove an async test"
run t2; want_hit "a removed tokio test not named" 6
newhead t3
cat > src/lib.rs <<'RS'
#[test]
fn keeps_beta() {}

#[tokio::test]
async fn keeps_gamma() {}
RS
write src/other.rs '#[test]
fn keeps_alpha() {}'
commit "Move a test"
run t3; want_no_hit "a moved test is not a removal" 6
newhead t4
cat > src/lib.rs <<'RS'
#[test]
fn keeps_alpha() {}

fn keeps_beta() {}

#[tokio::test]
async fn keeps_gamma() {}
RS
commit "Drop an attribute"
run t4; want_hit "a test whose attribute is removed and function kept" 6
newhead t5; write src/lib.rs "$(cat src/lib.rs)
#[test]
fn brand_new() {}"; commit "Add a test"
run t5; want_no_hit "an added test is not a removal" 6
newhead t6
cat > src/lib.rs <<'RS'
#[test]
fn keeps_beta() {}
RS
commit "Remove two tests"
B_WHAT="Removed keeps_alpha." mkbody "$T/b-x6.md"
run t6 "$T/b-x6.md"; want_hit "two removed and only one named" 6
B_WHAT="Removed keeps_alpha and keeps_gamma." mkbody "$T/b-x7.md"
run t6 "$T/b-x7.md"; want_no_hit "two removed and both named" 6
B_WHAT="Removed keeps_alpha_test." mkbody "$T/b-x8.md"
run t1 "$T/b-x8.md"; want_hit "a longer name does not name the test" 6

newhead t7; write src/tail.rs "fn x() {}"; commit "Remove a trailing attribute"
run t7; want_hit "a removed test attribute with no function in view" 6
newhead t8; write src/tail.rs "fn x() {}"; write src/zlast.rs "fn z() {}"; commit "Remove a trailing attribute in a file that is not the last"
run t8; want_hit "a pending removed attribute at a file boundary" 6

# the diff is against the merge base (three dots): work the base gained after the fork is not the
# head's own. Main later cleans a dash line and adds a test file that the head does not have.
git checkout -q -f main
write docs/olddash.md "Old text $EM with a dash."; commit "A doc with a dash lands on main"
newhead mb1; write docs/new.md "Clean."; commit "Add a doc"
git checkout -q -f main
write docs/olddash.md "Old text, now clean."; write src/mainonly.rs "#[test]
fn main_only() {}"; commit "Main cleans the dash and adds a test"
run mb1; want_no_hit "a dash that main cleaned after the fork is not the head's" 1
want_no_hit "a test that main added after the fork is not removed by the head" 6

# 7. the merge with the base is clean
newhead m1; write conflict.txt "head"; commit "Change the head side"
git checkout -q main
write conflict.txt "main"; commit "Change the main side"
run m1; want_hit "a merge conflict with the base" 7
newhead m2; write docs/m.md "Clean."; commit "Add a doc"
run m2; want_no_hit "a clean merge" 7
mkdir -p "$T/shimbin"
printf '#!/usr/bin/env bash\nif [ "${1:-}" = merge-tree ]; then echo "shim: merge-tree refused" >&2; exit 128; fi\nexec %s "$@"\n' "$(command -v git)" > "$T/shimbin/git"
chmod +x "$T/shimbin/git"
PATH="$T/shimbin:$PATH" run m2; want_error "a failed git merge-tree is an error, not a clean merge"
# PRECHECK_MERGE_BASE: a later round (mc2) whose base is an earlier round (m1) merges cleanly into that
# round, but the story lands on main, where m1 conflicts. Only check 7 changes base.
git checkout -q -f m1; git checkout -q -B mc2; write docs/round2.md "Round two."; commit "Round two"
n=$((n + 1)); "$PRE" m1 mc2 "$T/body-default.md" > "$out" 2>&1; rc=$?; want_no_hit "a later round merges cleanly into its earlier round" 7
n=$((n + 1)); PRECHECK_MERGE_BASE=main "$PRE" m1 mc2 "$T/body-default.md" > "$out" 2>&1; rc=$?; want_hit "PRECHECK_MERGE_BASE: the later round's conflict with main" 7
ok; grep -q "^check 7: mc2 does not merge cleanly into main" "$out" || fail "PRECHECK_MERGE_BASE: check 7 does not name main"
n=$((n + 1)); PRECHECK_MERGE_BASE=no-such-ref "$PRE" m1 mc2 "$T/body-default.md" > "$out" 2>&1; rc=$?; want_error "an unreadable PRECHECK_MERGE_BASE"
git checkout -q -f main
git update-ref refs/heads/unrelated "$(git commit-tree -m unrelated "$(git hash-object -t tree /dev/null)")"
run unrelated; want_error "a head with no common history is an error, not a pass"

# fail closed: an error is exit 2 and never success
run clean "$T/no-such-body.md"; want_error "a missing body file"
n=$((n + 1)); "$PRE" no-such-base clean "$T/body-default.md" > "$out" 2>&1; rc=$?; want_error "an unreadable base"
n=$((n + 1)); "$PRE" main no-such-head "$T/body-default.md" > "$out" 2>&1; rc=$?; want_error "an unreadable head"
n=$((n + 1)); "$PRE" main clean > "$out" 2>&1; rc=$?; want_error "missing arguments"
ok; grep -q '^agent-precheck: error' "$out" || fail "an error prints no 'agent-precheck: error' line"
: > "$T/empty-body.md"
run clean "$T/empty-body.md"; want_hit "an empty body is a hit, not an error" 4
n=$((n + 1)); "$PRE" main clean "$T" > "$out" 2>&1; rc=$?; want_error "a body path that is a folder"

# the clean run prints nothing it would be mistaken for a hit
run clean; ok; if grep -q '^check ' "$out"; then fail "a clean run printed a check line"; fi

if [ "$failed" -ne 0 ]; then
  echo "FAIL: ${failed} of ${cases} cases failed (${T})" >&2
  exit 1
fi
echo "PASS: all ${cases} agent-build-precheck cases passed (${T})"
