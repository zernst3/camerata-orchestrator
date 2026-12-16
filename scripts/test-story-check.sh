#!/usr/bin/env bash
# Shell test for scripts/story-check.sh (#1266): one failing scenario per check and one clean
# pull request that passes. Throwaway git repositories and a stub `gh` on PATH: nothing is
# downloaded or built. Kept to bash 3.2.
set -u
HERE="$(cd "$(dirname "$0")" && pwd)"
S="${STORY_CHECK:-$HERE/story-check.sh}"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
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
    wf=""
    prev=""
    for a in "$@"; do
      if [ "$prev" = "--workflow" ]; then wf="$a"; fi
      prev="$a"
    done
    case "$wf" in
      ci.yml)
        if [ -f "$GH_DIR/runs-ci.json" ]; then cat "$GH_DIR/runs-ci.json"; else echo '[]'; fi ;;
      red-first.yml)
        if [ -f "$GH_DIR/runs-red-first.json" ]; then cat "$GH_DIR/runs-red-first.json"; else echo '[]'; fi ;;
      *) echo '[]' ;;
    esac ;;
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

write_issue() { # body
  python3 -I - "$T/gh/issue.json" "$1" <<'PY'
import json, sys
json.dump({"number": 7, "labels": [{"name": "check:script"}], "body": sys.argv[2]}, open(sys.argv[1], "w"))
PY
}
write_pr() { # head created
  python3 -I - "$T/gh/pr.json" "$1" "$2" "$BASE_SHA" <<'PY'
import json, sys
path, head, created, base = sys.argv[1:5]
json.dump({"number": 42, "headRefOid": head, "baseRefOid": base, "baseRefName": "main",
           "createdAt": created}, open(path, "w"))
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
write_ci_report() { # head missing-test-name
  mkdir -p "$T/gh/ci-artifacts/junit-partition-1"
  python3 -I - "$T/gh/ci-artifacts/junit-partition-1/junit.xml" "$2" <<'PY'
import sys
path, missing = sys.argv[1], sys.argv[2]
cases = []
for name in ("an_old_test", "a_new_test"):
    if name == missing:
        continue
    cases.append('<testcase name="%s" classname="foo::t"/>' % name)
open(path, "w").write('<testsuites><testsuite name="s">%s</testsuite></testsuites>' % "".join(cases))
PY
  printf '[{"databaseId": 111, "headSha": "%s", "status": "completed", "conclusion": "success", "createdAt": "2026-12-16T10:30:00Z"}]\n' "$1" > "$T/gh/runs-ci.json"
}
write_red_first() { # head hash ok
  mkdir -p "$T/gh/red-first-artifact"
  python3 -I - "$T/gh/red-first-artifact/result.json" "$1" "$2" "$3" <<'PY'
import json, sys
path, head, h, ok = sys.argv[1:5]
json.dump({"schema": 1, "head_sha": head, "ok": ok == "true", "reason": "",
           "tests": [], "mode": "base", "issue": 7, "spec_sha256": h}, open(path, "w"))
PY
  printf '[{"databaseId": 222, "headSha": "%s", "createdAt": "2026-12-16T10:40:00Z"}]\n' "$1" > "$T/gh/runs-red-first.json"
}
clean_tests() {
  cat > "$R/crates/foo/tests/t.rs" <<'RS'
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
  write_ci_report "$head" ""
  write_red_first "$head" "$h" true
}
run_check() { # scenario
  scenario="$1"
  : > "$T/out"
  ( cd "$R" && GH_DIR="$T/gh" GH_LOG="$T/gh.log" PATH="$T/bin:$PATH" REPO=o/r "$S" 7 42 ) > "$T/out" 2>&1
  status=$?
}
HASH="$(hash_of "$SPEC")"
DEFAULT_SPEC="$SPEC"
DEFAULT_HASH="$HASH"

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
echo '[]' > "$T/gh/runs-red-first.json"
run_check a_missing_red_first_result_fails
[ "$status" -ne 0 ] || fail "exit 0 with no red-first result"
grep -q '^FAIL red-first:' "$T/out" || fail "red-first did not fail"
grep -q 'missing' "$T/out" || fail "the missing red-first result is not named"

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

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "test-story-check: all scenarios passed"
