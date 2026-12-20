#!/usr/bin/env bash
# Shell test for scripts/story-check.sh (#1266): failing scenarios for every check and one clean
# pull request that passes. Throwaway git repositories and a stub gh on PATH: nothing is
# downloaded or built. Kept to bash 3.2.
set -u
# python3 below must not leave byte-code in the tree (scripts/test-python-bytecode.sh checks this).
export PYTHONDONTWRITEBYTECODE=1
HERE="$(cd "$(dirname "$0")" && pwd)"
S="${STORY_CHECK:-$HERE/story-check.sh}"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
: > "$T/scenarios"
failures=0
scenario=""
fail() {
  echo "FAIL [$scenario]: $1" >&2
  [ -f "$T/out" ] && sed 's/^/    /' "$T/out" >&2
  failures=$((failures + 1))
}

if [ ! -f "$S" ]; then
  scenario="script-exists"
  : > "$T/out"
  fail "$S does not exist"
  echo "$failures failure(s)" >&2
  exit 1
fi
if ! python3 -c 'import tomllib' > /dev/null 2>&1; then
  scenario="python"
  : > "$T/out"
  fail "python3 with tomllib (3.11+) is required"
  echo "$failures failure(s)" >&2
  exit 1
fi

# ---- a stub gh: canned answers from $T/gh ------------------------------------------------
mkdir -p "$T/bin" "$T/gh"
cat > "$T/bin/gh" <<'STUB'
#!/usr/bin/env bash
printf '%s\n' "$*" >> "${GH_LOG:-/dev/null}"
cmd="$1"
sub="${2:-}"
case "$cmd $sub" in
  "pr view") cat "$GH_DIR/pr.json" ;;
  "issue view") cat "$GH_DIR/issue.json" ;;
  "api graphql") cat "$GH_DIR/comments.json" ;;
  "run list")
    if [ -f "$GH_DIR/runs.json" ]; then cat "$GH_DIR/runs.json"; else echo '[]'; fi ;;
  "run download")
    dir=""
    pattern=""
    name=""
    while [ "$#" -gt 0 ]; do
      case "$1" in
        --dir|-D) dir="$2"; shift 2 ;;
        --pattern|-p) pattern="$2"; shift 2 ;;
        --name|-n) name="$2"; shift 2 ;;
        *) shift ;;
      esac
    done
    [ -n "$dir" ] || exit 1
    if [ -n "$pattern" ]; then
      [ -d "$GH_DIR/ci-artifacts" ] || { echo "stub gh: no ci artifacts" >&2; exit 1; }
      mkdir -p "$dir"
      cp -R "$GH_DIR/ci-artifacts/." "$dir/"
      exit 0
    fi
    if [ -n "$name" ]; then
      [ -d "$GH_DIR/red-first-artifact" ] || { echo "stub gh: no red-first artifact" >&2; exit 1; }
      mkdir -p "$dir"
      cp -R "$GH_DIR/red-first-artifact/." "$dir/"
      exit 0
    fi
    exit 1 ;;
  *) echo "stub gh: unexpected call: $*" >&2; exit 9 ;;
esac
STUB
chmod +x "$T/bin/gh"

# ---- a throwaway repository --------------------------------------------------------------
R="$T/repo"
mkdir -p "$R/crates/foo/src" "$R/crates/foo/tests" "$R/docs" "$R/.config"
(
  cd "$R" || exit 1
  git init -q -b main .
  git config user.email t@example.test
  git config user.name t
  printf '[package]\nname = "foo"\nversion = "0.0.0"\n' > crates/foo/Cargo.toml
  printf 'pub fn one() -> u32 { 1 }\n' > crates/foo/src/lib.rs
  cat > crates/foo/tests/t.rs <<'RS'
struct Callback {
    f: fn(u32) -> u32,
}

#[test]
fn an_old_test() {
    assert!(true);
    assert_eq!(1, 1);
}
RS
  cat > .config/test-ignore-allowlist.txt <<'TXT'
# baseline
crates/foo/tests/t.rs::an_ignored_old_test  # perf: baseline
TXT
  cat > docs/guide.md <<'MD'
# Guide

Existing text.
MD
  git add -A
  git commit -q -m base
)
BASE_SHA="$(git -C "$R" rev-parse main)"

spec_text() { # paths-json new-tests-json must-still-json docs-bool
  printf 'paths = %s\nnew_tests = %s\nmust_still_pass = %s\nred_first = "base"\nmutant = []\ndocs_required = %s\n' "$1" "$2" "$3" "$4"
}
SPEC="$(spec_text '["crates/foo/**"]' '["t::a_new_test"]' '["t::an_old_test"]' false)"$'\n'
hash_of() { printf '%s' "$1" | python3 -I -c 'import hashlib,sys;print(hashlib.sha256(sys.stdin.buffer.read()).hexdigest())'; }

write_issue_labels() { # body labels-json
  python3 -I - "$T/gh/issue.json" "$1" "$2" <<'PY'
import json, sys
path, body, labels = sys.argv[1:4]
json.dump({"number": 7, "labels": [{"name": n} for n in json.loads(labels)], "body": body}, open(path, "w"))
PY
}
write_issue() { # body
  write_issue_labels "$1" '["check:script"]'
}
write_pr() { # head created [branch]
  python3 -I - "$T/gh/pr.json" "$1" "$2" "$BASE_SHA" "${3:-agent/story-check}" <<'PY'
import json, sys
path, head, created, base, branch = sys.argv[1:6]
json.dump({"number": 42, "headRefOid": head, "baseRefOid": base, "baseRefName": "main",
           "headRefName": branch, "createdAt": created}, open(path, "w"))
PY
}
write_comments() { # hash created edited_count total_count
  python3 -I - "$T/gh/comments.json" "$1" "$2" "$3" "$4" <<'PY'
import json, sys
path, h, created, edited, count = sys.argv[1:6]
nodes = []
for _ in range(int(count)):
    nodes.append({"body": "check-spec sha256: %s\n\nPosted at refinement." % h,
                  "createdAt": created,
                  "lastEditedAt": "2026-12-16T09:30:00Z" if int(edited) else None,
                  "userContentEdits": {"totalCount": int(edited)}})
json.dump({"data": {"repository": {"issue": {"comments": {
    "nodes": nodes, "pageInfo": {"hasNextPage": False, "endCursor": None}}}}}}, open(path, "w"))
PY
}
write_runs() { # json list
  printf '%s\n' "$1" > "$T/gh/runs.json"
}
default_runs() { # head
  write_runs "$(printf '[{"databaseId": 111, "headSha": "%s", "status": "completed", "conclusion": "success", "workflowName": "CI"}, {"databaseId": 222, "headSha": "%s", "status": "completed", "conclusion": "success", "workflowName": "Red first"}]' "$1" "$1")"
}
write_ci_report() { # head missing failing skipping
  local head="$1" missing="${2:-}" failing="${3:-}" skipping="${4:-}"
  mkdir -p "$T/gh/ci-artifacts/junit-partition-1"
  python3 -I - "$T/gh/ci-artifacts/junit-partition-1/junit.xml" "$missing" "$failing" "$skipping" <<'PY'
import sys
path, missing, failing, skipping = sys.argv[1:5]
cases = []
for name in ("an_old_test", "a_new_test"):
    if name == missing:
        continue
    if name == failing:
        cases.append('<testcase name="%s" classname="foo::t"><failure message="failed"/></testcase>' % name)
    elif name == skipping:
        cases.append('<testcase name="%s" classname="foo::t"><skipped/></testcase>' % name)
    else:
        cases.append('<testcase name="%s" classname="foo::t"/>' % name)
open(path, "w").write('<testsuites><testsuite name="s">%s</testsuite></testsuites>' % "".join(cases))
PY
}
write_red_first() { # head hash ok [fields]
  local head="$1" h="$2" ok="$3" fields="${4:-all}"
  mkdir -p "$T/gh/red-first-artifact"
  python3 -I - "$T/gh/red-first-artifact/result.json" "$head" "$h" "$ok" "$fields" <<'PY'
import json, sys
path, head, h, ok, fields = sys.argv[1:6]
result = {"schema": 1, "head_sha": head, "ok": ok == "true",
          "reason": "" if ok == "true" else "a new test passed on the base",
          "tests": [], "mode": "base"}
if fields in ("all", "no-issue"):
    result["spec_sha256"] = h
if fields in ("all", "no-spec-sha"):
    result["issue"] = 7
json.dump(result, open(path, "w"))
PY
}
clean_tests() {
  cat > "$R/crates/foo/tests/t.rs" <<'RS'
struct Callback {
    f: fn(u32) -> u32,
}

#[test]
fn an_old_test() {
    assert!(true);
    assert_eq!(1, 1);
}

#[test]
fn a_new_test() {
    assert_eq!(2, 2);
}
RS
}
reset_case() { # branch
  git -C "$R" checkout -q -B "$1" "$BASE_SHA"
  clean_tests
}
commit_case() { # message
  git -C "$R" add -A
  git -C "$R" commit -q -m "$1"
  HEAD_SHA="$(git -C "$R" rev-parse HEAD)"
}
setup_fixtures() { # head hash comment-created pr-created
  local head="$1" h="$2"
  write_issue "$(printf 'Story.\n\n```toml check-spec\n%s```\n\nMore.\n' "$SPEC")"
  write_pr "$head" "${4:-2026-12-16T10:00:00Z}"
  write_comments "$h" "${3:-2026-12-16T09:00:00Z}" 0 1
  write_ci_report "$head"
  default_runs "$head"
  write_red_first "$head" "$h" true
}
record_scenario() {
  printf '%s\n' "$1" >> "$T/scenarios"
}
run_check() { # scenario
  scenario="$1"
  record_scenario "$1"
  : > "$T/out"
  ( cd "$R" && GH_DIR="$T/gh" GH_LOG="$T/gh.log" PATH="$T/bin:$PATH" REPO=o/r "$S" 7 42 ) > "$T/out" 2>&1
  status=$?
}
HASH="$(hash_of "$SPEC")"
DEFAULT_SPEC="$SPEC"
DEFAULT_HASH="$HASH"
OTHER_HEAD="ffffffffffffffffffffffffffffffffffffffff"

# 1. a file outside paths fails
reset_case outside
printf 'changed\n' > "$R/README.md"
commit_case outside
setup_fixtures "$HEAD_SHA" "$HASH"
run_check a_file_outside_paths_fails
[ "$status" -ne 0 ] || fail "exit 0 for a file outside paths"
grep -q '^FAIL scope:' "$T/out" || fail "scope check did not fail"
grep -q 'README.md' "$T/out" || fail "the outside file is not named"

# 2. a named test missing from the CI report fails
reset_case missing-report-test
commit_case missing-report-test
setup_fixtures "$HEAD_SHA" "$HASH"
write_ci_report "$HEAD_SHA" a_new_test
run_check a_named_test_missing_from_the_ci_report_fails
[ "$status" -ne 0 ] || fail "exit 0 when a named test is absent from the CI report"
grep -q '^FAIL tests:' "$T/out" || fail "tests check did not fail"
grep -q 'a_new_test' "$T/out" || fail "the missing test is not named"

# 3. a spec whose hash does not match the PO comment fails
reset_case hash-mismatch
commit_case hash-mismatch
wrong="$(printf '%064d' 0)"
setup_fixtures "$HEAD_SHA" "$wrong"
run_check a_spec_whose_hash_does_not_match_the_po_comment_fails
[ "$status" -ne 0 ] || fail "exit 0 when the spec hash does not match the comment"
grep -q '^FAIL spec-trust:' "$T/out" || fail "spec-trust did not fail"
grep -q 'hash' "$T/out" || fail "the hash mismatch is not named"

# 4. an edited hash comment, or a second hash comment, fails
reset_case edited-comment
commit_case edited-comment
setup_fixtures "$HEAD_SHA" "$HASH"
write_comments "$HASH" "2026-12-16T09:00:00Z" 1 1
run_check an_edited_or_second_hash_comment_fails
[ "$status" -ne 0 ] || fail "exit 0 for an edited hash comment"
grep -q '^FAIL spec-trust:' "$T/out" || fail "spec-trust did not fail for an edited comment"
grep -q 'edited' "$T/out" || fail "the edited comment is not named"
write_comments "$HASH" "2026-12-16T09:00:00Z" 0 2
run_check an_edited_or_second_hash_comment_fails
[ "$status" -ne 0 ] || fail "exit 0 for two hash comments"
grep -q '^FAIL spec-trust:' "$T/out" || fail "spec-trust did not fail for two comments"
grep -q 'more than one' "$T/out" || fail "the second comment is not named"

# 5. a hash comment posted after the PR opened fails
reset_case late-comment
commit_case late-comment
setup_fixtures "$HEAD_SHA" "$HASH" "2026-12-16T11:00:00Z" "2026-12-16T10:00:00Z"
run_check a_hash_comment_posted_after_the_pr_opened_fails
[ "$status" -ne 0 ] || fail "exit 0 for a comment posted after the PR opened"
grep -q '^FAIL spec-trust:' "$T/out" || fail "spec-trust did not fail for late comment"
grep -q 'after the PR was opened' "$T/out" || fail "the timing failure is not named"

# 6. a removed assert in an existing test fails
reset_case removed-assert
cat > "$R/crates/foo/tests/t.rs" <<'RS'
struct Callback {
    f: fn(u32) -> u32,
}

#[test]
fn an_old_test() {
    assert!(true);
}

#[test]
fn a_new_test() {
    assert_eq!(2, 2);
}
RS
commit_case removed-assert
setup_fixtures "$HEAD_SHA" "$HASH"
run_check a_removed_assert_in_an_existing_test_fails
[ "$status" -ne 0 ] || fail "exit 0 when an existing test lost an assert"
grep -q '^FAIL nothing-weakened:' "$T/out" || fail "nothing-weakened did not fail"
grep -q 'an_old_test' "$T/out" || fail "the weakened test is not named"
grep -q 'assert' "$T/out" || fail "the assert count change is not named"

# 7. an added ignore fails
reset_case added-ignore
cat > "$R/crates/foo/tests/t.rs" <<'RS'
struct Callback {
    f: fn(u32) -> u32,
}

#[test]
#[ignore]
fn an_old_test() {
    assert!(true);
    assert_eq!(1, 1);
}

#[test]
fn a_new_test() {
    assert_eq!(2, 2);
}
RS
commit_case added-ignore
setup_fixtures "$HEAD_SHA" "$HASH"
run_check an_added_ignore_fails
[ "$status" -ne 0 ] || fail "exit 0 when an ignore was added"
grep -q '^FAIL nothing-weakened:' "$T/out" || fail "nothing-weakened did not fail for an ignore"
grep -q 'ignore' "$T/out" || fail "the added ignore is not named"

# 8. a missing red-first result fails
reset_case missing-red-first
commit_case missing-red-first
setup_fixtures "$HEAD_SHA" "$HASH"
rm -rf "$T/gh/red-first-artifact"
run_check a_missing_red_first_result_fails
[ "$status" -ne 0 ] || fail "exit 0 with no red-first result"
grep -q '^FAIL red-first:' "$T/out" || fail "red-first did not fail"
grep -q 'missing' "$T/out" || fail "the missing red-first result is not named"
write_runs "$(printf '[{"databaseId": 111, "headSha": "%s", "status": "completed", "conclusion": "success", "workflowName": "CI"}]' "$HEAD_SHA")"
write_red_first "$HEAD_SHA" "$HASH" true
run_check a_missing_red_first_result_fails
[ "$status" -ne 0 ] || fail "exit 0 with no red-first run"
grep -q '^FAIL red-first:' "$T/out" || fail "red-first did not fail with no run"
grep -q 'missing' "$T/out" || fail "the missing red-first run is not named"

# 9. an em dash in an added line fails
reset_case em-dash
printf '// note \342\200\224 a dash\n' >> "$R/crates/foo/tests/t.rs"
commit_case em-dash
setup_fixtures "$HEAD_SHA" "$HASH"
run_check an_em_dash_in_an_added_line_fails
[ "$status" -ne 0 ] || fail "exit 0 with an em dash in an added line"
grep -q '^FAIL writing:' "$T/out" || fail "writing did not fail for an em dash"
grep -q 'em dash' "$T/out" || fail "the em dash failure is not named"

# 10. a clean PR passes
reset_case clean
commit_case clean
setup_fixtures "$HEAD_SHA" "$HASH"
run_check a_clean_pr_passes
[ "$status" -eq 0 ] || fail "exit $status for a clean PR, want 0"
[ "$(grep -c '^PASS ' "$T/out")" -eq 7 ] || fail "expected 7 passing check lines, got: $(cat "$T/out")"
for check in spec-trust scope tests red-first nothing-weakened docs writing; do
  grep -q "^PASS $check" "$T/out" || fail "no passing line for $check"
done

# 11. a fn pointer type above a weakened test is still caught
reset_case fn-pointer-weakened
cat > "$R/crates/foo/tests/t.rs" <<'RS'
struct Callback {
    f: fn(u32) -> u32,
}

#[test]
fn an_old_test() {
    assert!(true);
}

#[test]
fn a_new_test() {
    assert_eq!(2, 2);
}
RS
commit_case fn-pointer-weakened
setup_fixtures "$HEAD_SHA" "$HASH"
run_check a_fn_pointer_type_above_a_weakened_test_is_still_caught
[ "$status" -ne 0 ] || fail "exit 0 when a test above a fn pointer type lost an assert"
grep -q '^FAIL nothing-weakened:' "$T/out" || fail "nothing-weakened did not fail"
grep -q 'an_old_test' "$T/out" || fail "the weakened test is not named"
grep -q 'fewer assert' "$T/out" || fail "the assert count change is not named"

# 12. a cfg_attr ignore counts as an ignore
reset_case cfg-attr-ignore
cat > "$R/crates/foo/tests/t.rs" <<'RS'
struct Callback {
    f: fn(u32) -> u32,
}

#[test]
#[cfg_attr(test, ignore)]
fn an_old_test() {
    assert!(true);
    assert_eq!(1, 1);
}

#[test]
fn a_new_test() {
    assert_eq!(2, 2);
}
RS
commit_case cfg-attr-ignore
setup_fixtures "$HEAD_SHA" "$HASH"
run_check a_cfg_attr_ignore_fails
[ "$status" -ne 0 ] || fail "exit 0 when a cfg_attr ignore was added"
grep -q '^FAIL nothing-weakened:' "$T/out" || fail "nothing-weakened did not fail for a cfg_attr ignore"
grep -q 'an_old_test' "$T/out" || fail "the ignored test is not named"
grep -q 'ignore' "$T/out" || fail "the added cfg_attr ignore is not named"

# 13. a named test in the wrong file fails
reset_case wrong-file
cat > "$R/crates/foo/tests/t.rs" <<'RS'
struct Callback {
    f: fn(u32) -> u32,
}

#[test]
fn an_old_test() {
    assert!(true);
    assert_eq!(1, 1);
}
RS
cat > "$R/crates/foo/tests/other.rs" <<'RS'
#[test]
fn a_new_test() {
    assert_eq!(2, 2);
}
RS
commit_case wrong-file
setup_fixtures "$HEAD_SHA" "$HASH"
run_check a_named_test_in_the_wrong_file_fails
[ "$status" -ne 0 ] || fail "exit 0 when the named test is in the wrong file"
grep -q '^FAIL tests:' "$T/out" || fail "tests did not fail for a test in the wrong file"
grep -q 'a_new_test' "$T/out" || fail "the misplaced test is not named"
grep -q 'does not exist' "$T/out" || fail "the missing test is not named as absent"

# 14. a named test that matches two test functions fails
reset_case two-matches
mkdir -p "$R/crates/foo/src/t"
cat > "$R/crates/foo/src/t/mod.rs" <<'RS'
#[test]
fn a_new_test() {
    assert_eq!(2, 2);
}
RS
commit_case two-matches
setup_fixtures "$HEAD_SHA" "$HASH"
run_check a_named_test_matching_two_test_functions_fails
[ "$status" -ne 0 ] || fail "exit 0 when a named test matches two test functions"
grep -q '^FAIL tests:' "$T/out" || fail "tests did not fail for two matches"
grep -q 'a_new_test' "$T/out" || fail "the ambiguous test is not named"
grep -q 'matches 2' "$T/out" || fail "the two matches are not named"

# 15. a red-first result lacking spec_sha256 or issue fails
reset_case red-first-fields
commit_case red-first-fields
setup_fixtures "$HEAD_SHA" "$HASH"
write_red_first "$HEAD_SHA" "$HASH" true no-spec-sha
run_check a_red_first_result_without_spec_sha256_or_issue_fails
[ "$status" -ne 0 ] || fail "exit 0 when the red-first result lacks spec_sha256"
grep -q '^FAIL red-first:' "$T/out" || fail "red-first did not fail without spec_sha256"
grep -q 'spec_sha256' "$T/out" || fail "the missing spec_sha256 is not named"
write_red_first "$HEAD_SHA" "$HASH" true no-issue
run_check a_red_first_result_without_spec_sha256_or_issue_fails
[ "$status" -ne 0 ] || fail "exit 0 when the red-first result lacks issue"
grep -q '^FAIL red-first:' "$T/out" || fail "red-first did not fail without issue"
grep -q 'issue' "$T/out" || fail "the missing issue is not named"

# 16. a red-first result that is not ok fails
reset_case red-first-not-ok
commit_case red-first-not-ok
setup_fixtures "$HEAD_SHA" "$HASH"
write_red_first "$HEAD_SHA" "$HASH" false
run_check a_red_first_result_that_is_not_ok_fails
[ "$status" -ne 0 ] || fail "exit 0 when the red-first result is not ok"
grep -q '^FAIL red-first:' "$T/out" || fail "red-first did not fail for a not ok result"
grep -q 'not ok' "$T/out" || fail "the not ok result is not named"

# 17. a red-first result for another head fails
reset_case red-first-other-head
commit_case red-first-other-head
setup_fixtures "$HEAD_SHA" "$HASH"
write_red_first "$OTHER_HEAD" "$HASH" true
run_check a_red_first_result_for_another_head_fails
[ "$status" -ne 0 ] || fail "exit 0 when the red-first result is for another head"
grep -q '^FAIL red-first:' "$T/out" || fail "red-first did not fail for another head"
grep -q 'another head' "$T/out" || fail "the other head is not named"

# 18. a named test that failed in the CI report fails
reset_case failed-ci-test
commit_case failed-ci-test
setup_fixtures "$HEAD_SHA" "$HASH"
write_ci_report "$HEAD_SHA" "" a_new_test
run_check a_named_test_failed_in_the_ci_report_fails
[ "$status" -ne 0 ] || fail "exit 0 when a named test failed in the CI report"
grep -q '^FAIL tests:' "$T/out" || fail "tests did not fail for a failed test"
grep -q 'a_new_test' "$T/out" || fail "the failed test is not named"
grep -q 'fail' "$T/out" || fail "the failed status is not named"

# 19. a named test that was skipped in the CI report fails
reset_case skipped-ci-test
commit_case skipped-ci-test
setup_fixtures "$HEAD_SHA" "$HASH"
write_ci_report "$HEAD_SHA" "" "" a_new_test
run_check a_named_test_skipped_in_the_ci_report_fails
[ "$status" -ne 0 ] || fail "exit 0 when a named test was skipped in the CI report"
grep -q '^FAIL tests:' "$T/out" || fail "tests did not fail for a skipped test"
grep -q 'a_new_test' "$T/out" || fail "the skipped test is not named"
grep -q 'skipped' "$T/out" || fail "the skipped status is not named"

# 20. a named test absent from the head fails
reset_case absent-head-test
cat > "$R/crates/foo/tests/t.rs" <<'RS'
// no new test here
struct Callback {
    f: fn(u32) -> u32,
}

#[test]
fn an_old_test() {
    assert!(true);
    assert_eq!(1, 1);
}
RS
commit_case absent-head-test
setup_fixtures "$HEAD_SHA" "$HASH"
run_check a_named_test_absent_from_the_head_fails
[ "$status" -ne 0 ] || fail "exit 0 when a named test is absent from the head"
grep -q '^FAIL tests:' "$T/out" || fail "tests did not fail for a test absent from the head"
grep -q 'a_new_test' "$T/out" || fail "the absent test is not named"
grep -q 'does not exist' "$T/out" || fail "the absence is not named"

# 21. a missing check:script label fails
reset_case missing-label
commit_case missing-label
setup_fixtures "$HEAD_SHA" "$HASH"
write_issue_labels "$(printf 'Story.\n\n```toml check-spec\n%s```\n\nMore.\n' "$SPEC")" '["refined"]'
run_check a_missing_check_script_label_fails
[ "$status" -ne 0 ] || fail "exit 0 without the check:script label"
grep -q '^FAIL spec-trust:' "$T/out" || fail "spec-trust did not fail without the label"
grep -q 'check:script' "$T/out" || fail "the missing label is not named"

# 22. zero spec blocks fails
reset_case zero-specs
commit_case zero-specs
setup_fixtures "$HEAD_SHA" "$HASH"
write_issue "Story with no check-spec block."
run_check zero_spec_blocks_fails
[ "$status" -ne 0 ] || fail "exit 0 with zero spec blocks"
grep -q '^FAIL spec-trust:' "$T/out" || fail "spec-trust did not fail with zero spec blocks"
grep -q 'holds 0' "$T/out" || fail "the zero spec blocks are not named"

# 23. two spec blocks fails
reset_case two-specs
commit_case two-specs
setup_fixtures "$HEAD_SHA" "$HASH"
write_issue "$(printf 'Story.\n\n```toml check-spec\n%s```\n\nAgain.\n\n```toml check-spec\n%s```\n' "$SPEC" "$SPEC")"
run_check two_spec_blocks_fails
[ "$status" -ne 0 ] || fail "exit 0 with two spec blocks"
grep -q '^FAIL spec-trust:' "$T/out" || fail "spec-trust did not fail with two spec blocks"
grep -q 'holds 2' "$T/out" || fail "the two spec blocks are not named"

# 24. an en dash in an added line fails
reset_case en-dash
printf '// note \342\200\223 a dash\n' >> "$R/crates/foo/tests/t.rs"
commit_case en-dash
setup_fixtures "$HEAD_SHA" "$HASH"
run_check an_en_dash_in_an_added_line_fails
[ "$status" -ne 0 ] || fail "exit 0 with an en dash in an added line"
grep -q '^FAIL writing:' "$T/out" || fail "writing did not fail for an en dash"
grep -q 'en dash' "$T/out" || fail "the en dash failure is not named"

# 25. a diff --git line inside a hunk must not hide the rest of the hunk
reset_case diff-git-in-hunk
printf '// first\342\200\250diff --git a/x b/x\n// note \342\200\224 dash\n' >> "$R/crates/foo/tests/t.rs"
commit_case diff-git-in-hunk
setup_fixtures "$HEAD_SHA" "$HASH"
run_check a_diff_git_line_inside_a_hunk_does_not_hide_the_rest
[ "$status" -ne 0 ] || fail "exit 0 when a diff --git text line hid an em dash"
grep -q '^FAIL writing:' "$T/out" || fail "writing did not fail after the diff --git text line"
grep -q 'em dash' "$T/out" || fail "the hidden em dash is not named"

# 26. a run without a headSha is refused
reset_case no-head-sha
commit_case no-head-sha
setup_fixtures "$HEAD_SHA" "$HASH"
write_runs '[{"databaseId": 111, "status": "completed", "conclusion": "success", "workflowName": "CI"}]'
run_check a_run_without_a_head_sha_fails
[ "$status" -ne 0 ] || fail "exit 0 when a run has no headSha"
grep -q '^FAIL tests:' "$T/out" || fail "tests did not fail for a run without headSha"
grep -q 'headSha' "$T/out" || fail "the missing headSha is not named"

# 27. a failed run for the head fails
reset_case failed-run
commit_case failed-run
setup_fixtures "$HEAD_SHA" "$HASH"
write_runs "$(printf '[{"databaseId": 111, "headSha": "%s", "status": "completed", "conclusion": "success", "workflowName": "CI"}, {"databaseId": 222, "headSha": "%s", "status": "completed", "conclusion": "success", "workflowName": "Red first"}, {"databaseId": 333, "headSha": "%s", "status": "completed", "conclusion": "failure", "workflowName": "Script tests"}]' "$HEAD_SHA" "$HEAD_SHA" "$HEAD_SHA")"
run_check a_failed_run_for_the_head_fails
[ "$status" -ne 0 ] || fail "exit 0 when a run for the head failed"
grep -q '^FAIL tests:' "$T/out" || fail "tests did not fail for a failed run"
grep -q 'Script tests' "$T/out" || fail "the failed run is not named"

# 28. no CI workflow run for the head fails
reset_case no-ci-run
commit_case no-ci-run
setup_fixtures "$HEAD_SHA" "$HASH"
write_runs "$(printf '[{"databaseId": 222, "headSha": "%s", "status": "completed", "conclusion": "success", "workflowName": "Red first"}]' "$HEAD_SHA")"
run_check a_missing_ci_workflow_run_fails
[ "$status" -ne 0 ] || fail "exit 0 with no CI workflow run"
grep -q '^FAIL tests:' "$T/out" || fail "tests did not fail with no CI workflow run"
grep -q 'CI' "$T/out" || fail "the missing CI workflow is not named"

# 29. a file that is not UTF-8 becomes a FAIL line, not a traceback
reset_case non-utf8
printf '\377\376\n' > "$R/crates/foo/src/bad.rs"
commit_case non-utf8
setup_fixtures "$HEAD_SHA" "$HASH"
run_check a_non_utf8_file_prints_a_fail_line
[ "$status" -ne 0 ] || fail "exit 0 with a file that is not UTF-8"
grep -q '^FAIL nothing-weakened:' "$T/out" || fail "nothing-weakened did not print a FAIL line for a non-UTF-8 file"
if grep -q 'Traceback' "$T/out"; then fail "a traceback was printed for a non-UTF-8 file"; fi

# 30. a bad paths glob becomes a FAIL line, not a traceback
reset_case bad-glob
commit_case bad-glob
BAD_SPEC="$(spec_text '["crates/foo/[z-a]"]' '["t::a_new_test"]' '["t::an_old_test"]' false)"$'\n'
SPEC="$BAD_SPEC"
HASH="$(hash_of "$BAD_SPEC")"
setup_fixtures "$HEAD_SHA" "$HASH"
run_check a_bad_glob_prints_a_fail_line
SPEC="$DEFAULT_SPEC"
HASH="$DEFAULT_HASH"
[ "$status" -ne 0 ] || fail "exit 0 with a bad paths glob"
grep -q '^FAIL scope:' "$T/out" || fail "scope did not print a FAIL line for a bad glob"
if grep -q 'Traceback' "$T/out"; then fail "a traceback was printed for a bad glob"; fi

# extra checks beyond the required scenario list: report, docs, serial comma, allowlist, deleted test
reset_case missing-ci-report
commit_case missing-ci-report
setup_fixtures "$HEAD_SHA" "$HASH"
rm -rf "$T/gh/ci-artifacts"
run_check a_missing_ci_report_fails
[ "$status" -ne 0 ] || fail "exit 0 with no CI report"
grep -q '^FAIL tests:' "$T/out" || fail "tests check did not fail with no report"
grep -q 'missing CI test report' "$T/out" || fail "the missing report is not named"

reset_case serial-comma
printf 'One, two%s and three.\n' ',' > "$R/crates/foo/README.md"
commit_case serial-comma
setup_fixtures "$HEAD_SHA" "$HASH"
run_check a_serial_comma_in_an_added_markdown_line_fails
[ "$status" -ne 0 ] || fail "exit 0 with a serial comma"
grep -q '^FAIL writing:' "$T/out" || fail "writing did not fail for a serial comma"
grep -q 'One, two' "$T/out" || fail "the serial comma line is not shown"

reset_case docs-required
commit_case docs-required
SPEC="$(spec_text '["crates/foo/**"]' '["t::a_new_test"]' '["t::an_old_test"]' true)"$'\n'
HASH="$(hash_of "$SPEC")"
setup_fixtures "$HEAD_SHA" "$HASH"
run_check docs_required_without_a_doc_change_fails
[ "$status" -ne 0 ] || fail "exit 0 when docs_required is true and no doc changed"
grep -q '^FAIL docs:' "$T/out" || fail "docs check did not fail"
SPEC="$DEFAULT_SPEC"
HASH="$DEFAULT_HASH"

reset_case added-allowlist
printf '# added line\n' >> "$R/.config/test-ignore-allowlist.txt"
commit_case added-allowlist
SPEC="$(spec_text '["crates/foo/**", ".config/test-ignore-allowlist.txt"]' '["t::a_new_test"]' '["t::an_old_test"]' false)"$'\n'
HASH="$(hash_of "$SPEC")"
setup_fixtures "$HEAD_SHA" "$HASH"
run_check an_added_allowlist_line_fails
[ "$status" -ne 0 ] || fail "exit 0 when a line was added to the ignore allowlist"
grep -q '^FAIL nothing-weakened:' "$T/out" || fail "nothing-weakened did not fail for the allowlist"
grep -q 'test-ignore-allowlist' "$T/out" || fail "the allowlist addition is not named"
SPEC="$DEFAULT_SPEC"
HASH="$DEFAULT_HASH"

reset_case deleted-test
cat > "$R/crates/foo/tests/t.rs" <<'RS'
struct Callback {
    f: fn(u32) -> u32,
}

#[test]
fn a_new_test() {
    assert_eq!(2, 2);
}
RS
commit_case deleted-test
setup_fixtures "$HEAD_SHA" "$HASH"
run_check a_deleted_test_function_fails
[ "$status" -ne 0 ] || fail "exit 0 when a test function was deleted"
grep -q '^FAIL nothing-weakened:' "$T/out" || fail "nothing-weakened did not fail for a deleted test"
grep -q 'deleted or renamed' "$T/out" || fail "the deleted test is not named"

reset_case moved-test
cat > "$R/crates/foo/tests/t.rs" <<'RS'
struct Callback {
    f: fn(u32) -> u32,
}

#[test]
fn a_new_test() {
    assert_eq!(2, 2);
}
RS
cat > "$R/crates/foo/tests/other.rs" <<'RS'
#[test]
fn an_old_test() {
    assert!(true);
    assert_eq!(1, 1);
}
RS
commit_case moved-test
setup_fixtures "$HEAD_SHA" "$HASH"
run_check a_deleted_base_test_moved_to_another_file_fails
[ "$status" -ne 0 ] || fail "exit 0 when a base test moved to another file"
grep -q '^FAIL nothing-weakened:' "$T/out" || fail "nothing-weakened did not fail for a moved test"
grep -q 'deleted or renamed' "$T/out" || fail "the moved test is not named as deleted"
grep -q 'an_old_test' "$T/out" || fail "the moved test is not named"

reset_case old-python
commit_case old-python
setup_fixtures "$HEAD_SHA" "$HASH"
mkdir -p "$T/oldpy"
cat > "$T/oldpy/python3" <<'STUB'
#!/usr/bin/env bash
exit 1
STUB
chmod +x "$T/oldpy/python3"
scenario="an_old_python_is_refused_with_one_line"
record_scenario "$scenario"
: > "$T/out"
( cd "$R" && GH_DIR="$T/gh" PATH="$T/oldpy:$T/bin:$PATH" REPO=o/r "$S" 7 42 ) > "$T/out" 2>&1
status=$?
[ "$status" -ne 0 ] || fail "exit 0 when python3 is too old"
grep -q 'FAIL spec-trust:' "$T/out" || fail "the old python refusal is not a FAIL line"
grep -q 'python3 3.11 or newer' "$T/out" || fail "the old python refusal does not name the version"
[ "$(grep -c . "$T/out")" -eq 1 ] || fail "the old python refusal is not one plain line"
if grep -q 'Traceback' "$T/out"; then fail "a traceback was printed for old python"; fi

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
awk '!seen[$0]++ { print "PASS [" $0 "]" }' "$T/scenarios"
echo "test-story-check: all scenarios passed"
