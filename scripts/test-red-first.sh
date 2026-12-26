#!/usr/bin/env bash
# script-test-runner: linux
# Shell test for the red-first job's scripts (#1267): scripts/red-first.py (resolve, prepare,
# overlay, mutate, verdict), scripts/red-first-run.sh and the workflow file's trust rules.
# Throwaway git repos, a stub `gh` and a stub `cargo` on PATH: nothing is downloaded or built.
#
#   scripts/test-red-first.sh
#
# Needs python3 with tomllib (3.11+), as the job does; a python without it fails the test, it
# never skips. Leaves nothing behind. Kept to bash 3.2 (macOS).
set -u
# No byte-code beside the scripts: an untracked __pycache__ dirties the tree and a dirty build
# refuses client inspections (scripts/test-python-bytecode.sh).
export PYTHONDONTWRITEBYTECODE=1
HERE="$(cd "$(dirname "$0")" && pwd)"
PY="${RED_FIRST_PY:-$HERE/red-first.py}"
RUNNER="${RED_FIRST_RUN:-$HERE/red-first-run.sh}"
WORKFLOW="${RED_FIRST_WORKFLOW:-$HERE/../.github/workflows/red-first.yml}"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
failures=0
scenario=""
fail() {
  echo "FAIL [$scenario]: $1" >&2
  [ -f "$T/out" ] && sed 's/^/    /' "$T/out" >&2
  failures=$((failures + 1))
}

if [ ! -f "$PY" ]; then
  scenario="script-exists"
  : > "$T/out"
  fail "$PY does not exist"
  echo "$failures failure(s)" >&2
  exit 1
fi
if ! python3 -c 'import tomllib' > /dev/null 2>&1; then
  scenario="python"
  : > "$T/out"
  fail "python3 with tomllib (3.11+) is required"
  exit 1
fi

# run <scenario> <command...>: output in $T/out, exit code in $status.
run() {
  scenario="$1"
  shift
  "$@" > "$T/out" 2>&1
  status=$?
}
ok() { [ "$status" -eq 0 ] || fail "exit $status, want 0"; }
bad() { [ "$status" -ne 0 ] || fail "exit 0, want a failure"; }
has() { grep -q -F -- "$1" "$T/out" || fail "output lacks: $1"; }

# ---- a stub gh: canned answers from $T/gh/*.json ----------------------------------------
mkdir -p "$T/bin" "$T/gh"
cat > "$T/bin/gh" <<'STUB'
#!/usr/bin/env bash
# gh pr view N ... -> pr.json ; gh issue view N ... -> issue-N.json
if [ "$1" = pr ]; then cat "$GH_DIR/pr.json"; exit 0; fi
if [ "$1" = issue ]; then cat "$GH_DIR/issue-$3.json"; exit 0; fi
exit 1
STUB
chmod +x "$T/bin/gh"

SPEC_BASE='paths = ["crates/foo/tests/t.rs"]
new_tests = ["t::a_new_test"]
must_still_pass = []
red_first = "base"
mutant = []
docs_required = false
'
write_issue() { # $1 = number, $2 = label list json, $3 = body (printf format arg)
  python3 -I - "$T/gh/issue-$1.json" "$1" "$2" "$3" <<'PYEOF'
import json, sys
path, number, labels, body = sys.argv[1:]
json.dump({"number": int(number), "labels": [{"name": n} for n in json.loads(labels)], "body": body}, open(path, "w"))
PYEOF
}
SHA="aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
write_pr() { # $1 = PR body, $2 = closing issues json list of numbers, $3 = state (default OPEN), $4 = base (default feat/x)
  python3 -I - "$T/gh/pr.json" "$1" "$2" "$SHA" "${3:-OPEN}" "${4:-feat/x}" <<'PYEOF'
import json, sys
path, body, closing, sha, state, basename = sys.argv[1:]
json.dump({"number": 7, "headRefOid": sha, "baseRefName": basename, "body": body, "state": state,
           "closingIssuesReferences": [{"number": n} for n in json.loads(closing)]}, open(path, "w"))
PYEOF
}
resolve() { # runs resolve; output folder $T/res; extra arguments (a dispatch's --expect-*) go after
  rm -rf "$T/res"
  : > "$T/gh-output"
  : > "$T/summary"
  GH_DIR="$T/gh" GITHUB_STEP_SUMMARY="$T/summary" GITHUB_OUTPUT="$T/gh-output" PATH="$T/bin:$PATH" python3 -I "$PY" resolve --repo o/r --pr 7 --out "$T/res" "$@"
}

# a spec block in an issue body
body_with() { printf 'Story.\n\n```toml check-spec\n%s```\n\nMore.\n' "$1"; }

write_issue 5 '["check:script"]' "$(body_with "$SPEC_BASE")"
write_pr "Closes #5" '[5]'
run resolve-applies resolve
ok
grep -q '^applies=true$' "$T/gh-output" || fail "applies is not true"
grep -q "^head=$SHA$" "$T/gh-output" || fail "head output missing"
want="$(printf '%s' "$SPEC_BASE" | python3 -I -c 'import hashlib,sys;print(hashlib.sha256(sys.stdin.buffer.read()).hexdigest())')"
grep -q "\"spec_sha256\": \"$want\"" "$T/res/spec.json" || fail "spec hash is not the sha256 of the text between the fences"

# CRLF in the body must not change the hash
write_issue 5 '["check:script"]' "$(body_with "$SPEC_BASE" | sed 's/$/\r/')"
run resolve-crlf resolve
ok
grep -q "\"spec_sha256\": \"$want\"" "$T/res/spec.json" || fail "a CRLF body changed the spec hash"

# found by the PR body text when GitHub lists no closing issue
write_pr "Issue #5 is the story." '[]'
run resolve-by-text resolve
ok
grep -q '^applies=true$' "$T/gh-output" || fail "the issue named in the PR body was not found"

write_issue 5 '["refined"]' "$(body_with "$SPEC_BASE")"
write_pr "Closes #5" '[5]'
run resolve-no-label resolve
ok
grep -q '^applies=false$' "$T/gh-output" || fail "an issue without check:script must not apply"

write_issue 5 '["check:script"]' "no spec here"
run resolve-no-spec resolve
bad
has "exactly one"

write_issue 5 '["check:script"]' "$(body_with "$SPEC_BASE")$(body_with "$SPEC_BASE")"
run resolve-two-specs resolve
bad
has "exactly one"

write_issue 5 '["check:script"]' "$(body_with 'red_first = "base"
new_tests = ["a;rm -rf x"]
')"
run resolve-bad-test-name resolve
bad
has "not a test path"

write_issue 5 '["check:script"]' "$(body_with 'red_first = "mutant"
new_tests = ["t::a"]
mutant = [{ file = "../etc/x", find = "a", replace = "b" }]
')"
run resolve-mutant-path-escape resolve
bad
has "plain path"

write_issue 5 '["check:script"]' "$(body_with 'red_first = "mutant"
new_tests = ["t::a"]
mutant = [{ file = ".github/workflows/ci.yml", find = "a", replace = "b" }]
')"
run resolve-mutant-in-github-folder resolve
bad
has "may not touch"

write_issue 5 '["check:script"]' "$(body_with 'red_first = "sometimes"
new_tests = ["t::a"]
')"
run resolve-bad-mode resolve
bad
has "red_first"

write_issue 5 '["check:script"]' "$(body_with "$SPEC_BASE")"
write_issue 6 '["check:script"]' "$(body_with "$SPEC_BASE")"
write_pr "Closes #5 and #6" '[5, 6]'
run resolve-two-issues resolve
bad
has "must link one"

# ---- a dispatched run (#1395): the inputs are checked against the PR before anything else ----
OTHER="bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
write_issue 5 '["check:script"]' "$(body_with "$SPEC_BASE")"
write_pr "Closes #5" '[5]'
run dispatch-matching-head-and-base resolve --expect-head "$SHA" --expect-base feat/x
ok
grep -q '^applies=true$' "$T/gh-output" || fail "a dispatch whose head and base match must resolve the spec"
[ ! -s "$T/summary" ] || fail "a check:script story must not write the not-a-check:script summary"

run dispatch-head-mismatch resolve --expect-head "$OTHER" --expect-base feat/x
bad
has "head"
has "differs"
[ ! -f "$T/res/spec.json" ] || fail "a head mismatch must write no spec"

write_pr "Closes #5" '[5]' CLOSED
run dispatch-closed-pr resolve --expect-head "$SHA" --expect-base feat/x
bad
has "not open"
[ ! -f "$T/res/spec.json" ] || fail "a closed PR must write no spec"

write_pr "Closes #5" '[5]'
run dispatch-other-base resolve --expect-head "$SHA" --expect-base main
bad
has "based on"
[ ! -f "$T/res/spec.json" ] || fail "a PR on another base must write no spec"

# a round PR's base is the previous agent branch: accepted (the grading code is the dispatch ref's, not that branch's)
write_pr "Closes #5" '[5]' OPEN agent/6-444
run dispatch-agent-base resolve --expect-head "$SHA" --expect-base feat/x
ok
grep -q '^applies=true$' "$T/gh-output" || fail "a PR based on an agent/ branch must be accepted"
grep -q '^base_ref=agent/6-444$' "$T/gh-output" || fail "the grading must compare against the PR's own base"
write_pr "Closes #5" '[5]' OPEN claude/story-1
run dispatch-claude-base resolve --expect-head "$SHA" --expect-base feat/x
ok
grep -q '^applies=true$' "$T/gh-output" || fail "a PR based on a claude/ branch must be accepted"
# any other base is refused, even a branch name that only contains agent/
write_pr "Closes #5" '[5]' OPEN fix/x
run dispatch-fix-base resolve --expect-head "$SHA" --expect-base feat/x
bad
has "based on"
[ ! -f "$T/res/spec.json" ] || fail "a PR on fix/x must write no spec"
write_pr "Closes #5" '[5]' OPEN fix/agent/x
run dispatch-nested-agent-base resolve --expect-head "$SHA" --expect-base feat/x
bad
has "based on"
write_pr "Closes #5" '[5]'

# a dispatch on a PR with no check:script issue still ends green, and says why
write_issue 5 '["refined"]' "$(body_with "$SPEC_BASE")"
run dispatch-not-check-script resolve --expect-head "$SHA" --expect-base feat/x
ok
grep -q '^applies=false$' "$T/gh-output" || fail "a dispatch on a PR with no check:script issue must not apply"
grep -q '^summary=not a check:script story$' "$T/gh-output" || fail "the output lacks the summary: not a check:script story"
has "not a check:script story"
grep -q '^Red first: not a check:script story$' "$T/summary" || fail "the step summary lacks: Red first: not a check:script story"
write_issue 5 '["check:script"]' "$(body_with "$SPEC_BASE")"

# ---- a throwaway repo: base on main, head on a branch ------------------------------------
R="$T/repo"
mkdir -p "$R/crates/foo/src" "$R/crates/foo/tests"
(
  cd "$R" && git init -q -b main . && git config user.email t@t && git config user.name t
  printf '[package]\nname = "foo"\nversion = "0.0.0"\n' > crates/foo/Cargo.toml
  printf 'pub fn one() -> u32 { 1 }\n' > crates/foo/src/lib.rs
  printf '// old\n' > crates/foo/tests/old.rs
  git add -A && git commit -q -m base
  git update-ref refs/remotes/origin/main HEAD
  git checkout -q -b story
  printf '#[test]\nfn a_new_test() {}\n' > crates/foo/tests/t.rs
  printf 'pub fn one() -> u32 { 2 }\n' > crates/foo/src/lib.rs
  git add -A && git commit -q -m head
)
HEAD_SHA="$(git -C "$R" rev-parse HEAD)"
spec_json() { # $1 = spec as JSON
  printf '{"issue": 5, "spec_sha256": "abc", "head": "%s", "base_ref": "main", "spec": %s}' "$HEAD_SHA" "$1" > "$T/spec.json"
}
prepare() { python3 -I "$PY" prepare --spec "$T/spec.json" --head "$HEAD_SHA" --base-ref main --repo-dir "$R" --out "$T/plan"; }

spec_json '{"red_first": "base", "new_tests": ["t::a_new_test"], "mutant": []}'
run prepare-base prepare
ok
grep -q '"pkg_args": "-p foo"' "$T/plan/plan.json" || fail "the package of the test file is not foo"
grep -q 'binary(t) & test(=a_new_test)' "$T/plan/plan.json" || fail "the filterset lacks the binary reading"
grep -q '"crates/foo/tests/t.rs"' "$T/plan/plan.json" || fail "the test file is not listed"
grep -q 'crates/foo/src/lib.rs' "$T/plan/plan.json" && fail "a source file was listed as a test file"

# overlay copies the test file only, never the source change
mkdir -p "$T/basetree/crates/foo/src"
printf 'pub fn one() -> u32 { 1 }\n' > "$T/basetree/crates/foo/src/lib.rs"
run overlay python3 -I "$PY" overlay --plan "$T/plan/plan.json" --src "$R" --dst "$T/basetree"
ok
[ -f "$T/basetree/crates/foo/tests/t.rs" ] || fail "the test file was not copied"
grep -q '{ 1 }' "$T/basetree/crates/foo/src/lib.rs" || fail "the source file was overwritten"

# a new fixture under tests/ (not a .rs file) is overlaid with the test, or the base run would fail
# on the missing fixture and not on the behavior
(cd "$R" && git checkout -q main && git checkout -q -b fixture \
  && mkdir -p crates/foo/tests/fixtures \
  && printf '#[test]\nfn reads_fixture() {}\n' > crates/foo/tests/f.rs \
  && printf '{"x": 1}\n' > crates/foo/tests/fixtures/x.json \
  && printf 'pub fn one() -> u32 { 5 }\n' > crates/foo/src/lib.rs \
  && git add -A && git commit -q -m fixture)
FX_SHA="$(git -C "$R" rev-parse HEAD)"
printf '{"issue": 5, "spec_sha256": "abc", "head": "%s", "base_ref": "main", "spec": {"red_first": "base", "new_tests": ["f::reads_fixture"], "mutant": []}}' "$FX_SHA" > "$T/spec.json"
run prepare-new-fixture python3 -I "$PY" prepare --spec "$T/spec.json" --head "$FX_SHA" --base-ref main --repo-dir "$R" --out "$T/planfx"
ok
grep -q '"crates/foo/tests/fixtures/x.json"' "$T/planfx/plan.json" || fail "the new fixture is not listed with the test files"
grep -q 'crates/foo/src/lib.rs' "$T/planfx/plan.json" && fail "a source file was listed as a test file (fixture case)"
rm -rf "$T/fxtree" && mkdir -p "$T/fxtree/crates/foo/src"
printf 'pub fn one() -> u32 { 1 }\n' > "$T/fxtree/crates/foo/src/lib.rs"
run overlay-new-fixture python3 -I "$PY" overlay --plan "$T/planfx/plan.json" --src "$R" --dst "$T/fxtree"
ok
[ -f "$T/fxtree/crates/foo/tests/f.rs" ] || fail "the test file was not copied (fixture case)"
[ -f "$T/fxtree/crates/foo/tests/fixtures/x.json" ] || fail "the new fixture was not copied to the base tree"
grep -q '{ 1 }' "$T/fxtree/crates/foo/src/lib.rs" || fail "the source file was overwritten (fixture case)"

# a PR with a source change and no test file cannot be a "base" story
(cd "$R" && git checkout -q main && git checkout -q -b nontest && printf 'pub fn one() -> u32 { 3 }\n' > crates/foo/src/lib.rs && git commit -q -am src)
NT_SHA="$(git -C "$R" rev-parse HEAD)"
printf '{"issue": 5, "spec_sha256": "abc", "head": "%s", "base_ref": "main", "spec": {"red_first": "base", "new_tests": ["t::a"], "mutant": []}}' "$NT_SHA" > "$T/spec.json"
run prepare-base-without-test-file python3 -I "$PY" prepare --spec "$T/spec.json" --head "$NT_SHA" --base-ref main --repo-dir "$R" --out "$T/plan2"
bad
has "changed none"

# mutant mode takes its crate from the mutant file
printf '{"issue": 5, "spec_sha256": "abc", "head": "%s", "base_ref": "main", "spec": {"red_first": "mutant", "new_tests": ["t::a"], "mutant": [{"file": "crates/foo/src/lib.rs", "find": "{ 3 }", "replace": "{ 4 }"}]}}' "$NT_SHA" > "$T/spec.json"
run prepare-mutant python3 -I "$PY" prepare --spec "$T/spec.json" --head "$NT_SHA" --base-ref main --repo-dir "$R" --out "$T/plan3"
ok
grep -q '"pkg_args": "-p foo"' "$T/plan3/plan.json" || fail "the mutant file's package is not foo"

# mutate: exactly one match applies; none or two fail and change nothing
mut() { # $1 = find ; applies to a copy of the repo tree
  rm -rf "$T/tree" && mkdir -p "$T/tree/crates/foo/src"
  printf 'pub fn one() -> u32 { 3 }\npub fn two() -> u32 { 3 }\n// only here: unique\n' > "$T/tree/crates/foo/src/lib.rs"
  printf '{"mutant": [{"file": "crates/foo/src/lib.rs", "find": "%s", "replace": "REPLACED"}]}' "$1" > "$T/mplan.json"
  python3 -I "$PY" mutate --plan "$T/mplan.json" --repo-dir "$T/tree"
}
run mutant-matches-once mut "unique"
ok
grep -q REPLACED "$T/tree/crates/foo/src/lib.rs" || fail "the mutant was not applied"
run mutant-matches-twice mut "{ 3 }"
bad
has "matches 2 times"
grep -q REPLACED "$T/tree/crates/foo/src/lib.rs" && fail "a failed mutant changed the file"
run mutant-matches-never mut "no such text"
bad
has "matches 0 times"

# ---- verdict -----------------------------------------------------------------------------
junit() { # $1 = file, then triples: classname name pass|fail
  f="$1"; shift
  { echo '<testsuites><testsuite name="s">'
    while [ "$#" -ge 3 ]; do
      if [ "$3" = fail ]; then echo "<testcase name=\"$2\" classname=\"$1\"><failure/></testcase>"
      else echo "<testcase name=\"$2\" classname=\"$1\"/>"; fi
      shift 3
    done
    echo '</testsuite></testsuites>'; } > "$f"
}
PLAN="$T/vplan.json"
printf '{"mode": "%s", "issue": 5, "spec_sha256": "abc", "new_tests": ["t::a_new_test"]}' base > "$PLAN"
GRADER_SHA="cccccccccccccccccccccccccccccccccccccccc"
verdict() { python3 -I "$PY" verdict --plan "$PLAN" --first "$T/first" --head-run "$T/headrun" --head "$HEAD_SHA" --grader-ref feat/audit-report-export --grader-sha "$GRADER_SHA" --out "$T/result.json"; }
reset_runs() { rm -f "$T"/first.* "$T"/headrun.*; }

reset_runs; junit "$T/first.xml" "foo::t" a_new_test fail; echo 100 > "$T/first.exit"
junit "$T/headrun.xml" "foo::t" a_new_test pass; echo 0 > "$T/headrun.exit"
run verdict-green verdict
ok
grep -q '"ok": true' "$T/result.json" || fail "result.json is not ok"
grep -q "\"head_sha\": \"$HEAD_SHA\"" "$T/result.json" || fail "result.json lacks the head sha"
# the ref and sha the grading code came from (#1395): the verdict refuses an untrusted ref (tested below)
grep -q '"grader_ref": "feat/audit-report-export"' "$T/result.json" || fail "result.json lacks grader_ref"
grep -q "\"grader_sha\": \"$GRADER_SHA\"" "$T/result.json" || fail "result.json lacks grader_sha"

reset_runs; junit "$T/first.xml" "foo::t" a_new_test pass; echo 0 > "$T/first.exit"
junit "$T/headrun.xml" "foo::t" a_new_test pass; echo 0 > "$T/headrun.exit"
run a_test_that_passes_when_it_must_fail_is_red verdict
bad
has "t::a_new_test passes on the base with the PR's test files, it must fail"
grep -q '"ok": false' "$T/result.json" || fail "result.json is not red"

reset_runs; junit "$T/first.xml" "foo::t" a_new_test fail; echo 100 > "$T/first.exit"
junit "$T/headrun.xml" "foo::t" a_new_test fail; echo 100 > "$T/headrun.exit"
run a_test_failing_on_the_head_is_red verdict
bad
has "on the clean head, it must pass"

reset_runs; junit "$T/first.xml" "foo::other" some_other pass; echo 0 > "$T/first.exit"
junit "$T/headrun.xml" "foo::t" a_new_test pass; echo 0 > "$T/headrun.exit"
run a_named_test_not_found_is_red verdict
bad
has "was not found"

reset_runs; echo 101 > "$T/first.exit"; echo "error: could not compile \`foo\`" > "$T/first.log"
junit "$T/headrun.xml" "foo::t" a_new_test pass; echo 0 > "$T/headrun.exit"
run a_compile_error_on_the_base_counts_as_red verdict
ok
grep -q build_failed "$T/result.json" || fail "the build failure is not recorded"

reset_runs; echo 101 > "$T/first.exit"; : > "$T/first.log"
junit "$T/headrun.xml" "foo::t" a_new_test pass; echo 0 > "$T/headrun.exit"
run no_junit_and_no_compile_error_is_not_red verdict
bad
has "was not found"

reset_runs; junit "$T/first.xml" "foo::t" a_new_test fail; echo 100 > "$T/first.exit"
run a_head_run_that_never_ran_is_red verdict
bad
has "did not finish"

# prepare may fail before it makes the rf folder: the verdict must still write a red result there
rm -f "$PLAN"; rm -rf "$T/not-yet" "$T/result.json"
verdict() { python3 -I "$PY" verdict --plan "$PLAN" --first "$T/first" --head-run "$T/headrun" --head "$HEAD_SHA" --out "$T/not-yet/deeper/result.json"; }
run no_plan_is_red verdict
bad
has "before it had a plan"
grep -q '"ok": false' "$T/not-yet/deeper/result.json" || fail "no plan did not write a red result in a new folder"
verdict() { python3 -I "$PY" verdict --plan "$PLAN" --first "$T/first" --head-run "$T/headrun" --head "$HEAD_SHA" --grader-ref feat/audit-report-export --grader-sha "$GRADER_SHA" --out "$T/result.json"; }

# a mutant that does not compile proves nothing: red in "mutant" mode, accepted in "base" mode
printf '{"mode": "mutant", "issue": 5, "spec_sha256": "abc", "new_tests": ["t::a_new_test"]}' > "$PLAN"
reset_runs; echo 101 > "$T/first.exit"; echo "error: could not compile \`foo\`" > "$T/first.log"
junit "$T/headrun.xml" "foo::t" a_new_test pass; echo 0 > "$T/headrun.exit"
run a_mutant_that_does_not_compile_is_red verdict
bad
has "the mutant does not compile"

# a lib test is matched by its full path
printf '{"mode": "mutant", "issue": 5, "spec_sha256": "abc", "new_tests": ["m::tests::a_lib_test"]}' > "$PLAN"
reset_runs; junit "$T/first.xml" "foo" m::tests::a_lib_test fail; echo 100 > "$T/first.exit"
junit "$T/headrun.xml" "foo" m::tests::a_lib_test pass; echo 0 > "$T/headrun.exit"
run lib-test-by-full-path verdict
ok

# ---- red-first-run.sh with a stub cargo --------------------------------------------------
cat > "$T/bin/cargo" <<'STUB'
#!/usr/bin/env bash
echo "stub cargo $*"
mkdir -p target/nextest/ci
cp "$STUB_JUNIT" target/nextest/ci/junit.xml
exit "${STUB_EXIT:-0}"
STUB
chmod +x "$T/bin/cargo"
junit "$T/stub.xml" "foo::t" a_new_test fail
mkdir -p "$T/runtree"
run runner-keeps-junit-and-exit-code env STUB_JUNIT="$T/stub.xml" STUB_EXIT=100 PATH="$T/bin:$PATH" PKG_ARGS="-p foo" FILTERSET="test(=a)" \
  bash "$RUNNER" "$T/runtree" "$T/runout" first
ok
[ -f "$T/runout/first.xml" ] || fail "the JUnit file was not kept"
[ "$(cat "$T/runout/first.exit")" = 100 ] || fail "the exit code was not kept"
grep -q -- "-p foo --filterset test(=a)" "$T/runout/first.log" || fail "cargo did not get the packages and the filterset"
run runner-needs-a-filterset env PATH="$T/bin:$PATH" PKG_ARGS="-p foo" bash "$RUNNER" "$T/runtree" "$T/runout" x
bad

# ---- the workflow's trust rules ----------------------------------------------------------
scenario="workflow-trust"
: > "$T/out"
if [ ! -f "$WORKFLOW" ]; then
  fail "$WORKFLOW does not exist"
else
  grep -v -E '^[[:space:]]*#' "$WORKFLOW" > "$T/wf"
  grep -q 'secrets\.' "$T/wf" && fail "the workflow reads a secret"
  grep -q 'pull_request_target' "$T/wf" && fail "the workflow uses pull_request_target"
  grep -q '^  pull_request:' "$T/wf" || fail "the workflow does not run on pull_request"
  # #1395: agent PRs get the check from a dispatch on the base ref, with the PR number and the head sha.
  grep -q '^  workflow_dispatch:' "$T/wf" || fail "the workflow does not take workflow_dispatch"
  disp_block="$(awk '/^  workflow_dispatch:/ { on = 1; print; next } on && /^  [A-Za-z_]+:/ { on = 0 } on && /^[^ ]/ { on = 0 } on { print }' "$T/wf")"
  printf '%s\n' "$disp_block" | grep -q -E '^      pr:' || fail "workflow_dispatch has no pr input"
  printf '%s\n' "$disp_block" | grep -q -E '^      head:' || fail "workflow_dispatch has no head input"
  conc_block="$(awk '/^concurrency:/ { on = 1; print; next } on && /^[^ ]/ { on = 0 } on { print }' "$T/wf")"
  printf '%s\n' "$conc_block" | grep -q 'inputs\.pr' || fail "the concurrency group does not use the pr input on a dispatch"
  printf '%s\n' "$conc_block" | grep -q 'github\.event\.pull_request\.number' || fail "the concurrency group does not use the PR number on pull_request"
  printf '%s\n' "$conc_block" | grep -q 'github\.event_name' || fail "the concurrency group does not tell a dispatch from a pull_request, so the two could cancel each other"
  grep -q -- '--expect-head' "$T/wf" || fail "the resolve step does not pass the dispatched head to the check"
  # Ruling 1: the grading code is a separate checkout of the trusted ref (the dispatch ref, or the PR's
  # base on pull_request), never the PR's own checkout. Nothing from the PR head runs but the tests.
  grep -q -E '^[[:space:]]+path:[[:space:]]*grader[[:space:]]*$' "$T/wf" || fail "no checkout of the grading code into grader/"
  # The exact commit, not a branch name: the grader that resolves and the grader that grades are the
  # one commit that result.json records as grader_sha.
  gref="github.event_name == 'workflow_dispatch' && github.sha || github.event.pull_request.base.sha"
  [ "$(grep -c -F "ref: \${{ $gref }}" "$T/wf")" -eq 2 ] || fail "both grader checkouts must use the dispatch sha, or the PR's base sha on pull_request"
  grep -q -F "GRADER_SHA: \${{ $gref }}" "$T/wf" || fail "grader_sha is not the sha the grader was checked out at"
  n_checkout="$(grep -c 'uses: actions/checkout@' "$T/wf")"
  n_nocred="$(grep -c 'persist-credentials: false' "$T/wf")"
  [ "$n_checkout" -eq "$n_nocred" ] || fail "a checkout keeps its credentials ($n_checkout checkouts, $n_nocred with persist-credentials: false)"
  own_script="$(grep -E 'red-first\.py|red-first-run\.sh|scripts/ci-' "$T/wf" | grep -v -E 'grader/scripts/' || true)"
  [ -z "$own_script" ] || { echo "$own_script" > "$T/out"; fail "a step runs a script from the PR checkout, not the grader copy"; }
  # Each call is the subcommand, a space, then its flags: a glued `resolve--repo` is an argparse error.
  for call in 'resolve --repo' 'prepare --spec' 'overlay --plan' 'mutate --plan' 'verdict --plan'; do
    grep -q -F "python3 grader/scripts/red-first.py $call" "$T/wf" || fail "no call of the form: python3 grader/scripts/red-first.py $call"
  done
  # And every call is parsed by the real argparse: the command lines of the workflow, with the
  # variables they use set to plain values, run against red-first.py with each subcommand's body stubbed.
  cat > "$T/argcheck.py" <<'PYEOF'
import importlib.util, sys
spec = importlib.util.spec_from_file_location("rf", sys.argv[1])
rf = importlib.util.module_from_spec(spec)
spec.loader.exec_module(rf)
for name in dir(rf):
    if name.startswith("cmd_"):
        setattr(rf, name, lambda args: 0)
sys.exit(rf.main(sys.argv[2:]))
PYEOF
  grep -E 'python3 grader/scripts/red-first\.py' "$T/wf" | sed -E 's/^[[:space:]]*(run:[[:space:]]*)?//' > "$T/calls"
  [ -s "$T/calls" ] || fail "the workflow has no red-first.py calls to parse"
  while IFS= read -r line; do
    cmdline="python3 -I \"$T/argcheck.py\" \"$PY\" ${line#python3 grader/scripts/red-first.py }"
    if ! (REPO=o/r PR=7 RUNNER_TEMP="$T/rt" EXPECT_HEAD="" EXPECT_BASE="" HEAD="$SHA" BASE_REF=main GRADER_REF=main GRADER_SHA="$SHA" eval "$cmdline") > "$T/out" 2>&1; then
      fail "argparse rejects the workflow line: $line"
    else
      echo "argparse accepts: ${line%% --*}"
    fi
  done < "$T/calls"
  [ "$(grep -c 'python3 grader/scripts/red-first.py' "$T/wf")" -ge 5 ] || fail "resolve, prepare, overlay, mutate and verdict must all run python3 grader/scripts/red-first.py"
  grep -q -- '--grader-ref "\$GRADER_REF"' "$T/wf" || fail "the verdict step does not record the grader ref"
  grep -q -- '--grader-sha "\$GRADER_SHA"' "$T/wf" || fail "the verdict step does not record the grader sha"
  grep -q -- '--expect-base' "$T/wf" || fail "the resolve step does not pass the base ref the run is on to the check"
  grep -q '^permissions:' "$T/wf" || fail "no workflow-level permissions block"
  grep -E '^[[:space:]]+(contents|issues|pull-requests|actions|packages|checks|statuses|id-token):[[:space:]]*write' "$T/wf" && fail "a job has a write permission"
  grep -q 'persist-credentials: false' "$T/wf" || fail "the checkout keeps its credentials"
  # The job that runs the PR's code holds contents: read and nothing else; the read access to pull
  # requests and issues that `gh` needs is on the resolve job only.
  job_block() { awk -v job="  $1:" '$0 == job { on = 1; print; next } on && /^  [A-Za-z_-]+:/ { on = 0 } on { print }' "$T/wf"; }
  top_block="$(awk '/^permissions:/ { on = 1; print; next } on && /^[^ ]/ { on = 0 } on { print }' "$T/wf")"
  rf_block="$(job_block red-first)"
  rs_block="$(job_block resolve)"
  [ -n "$rf_block" ] || fail "the red-first job block was not found"
  printf '%s\n' "$rf_block" | grep -q '^    permissions:' || fail "the red-first job has no permissions block of its own"
  printf '%s\n' "$rf_block" | grep -q -E '^      contents:[[:space:]]*read[[:space:]]*$' || fail "the red-first job does not hold contents: read"
  printf '%s\n' "$rf_block" | grep -q -E 'pull-requests:|issues:' && fail "the red-first job holds pull-requests or issues access"
  printf '%s\n' "$top_block" | grep -q -E 'pull-requests:|issues:' && fail "the workflow-level permissions grant pull-requests or issues"
  printf '%s\n' "$rs_block" | grep -q -E 'pull-requests:[[:space:]]*read' || fail "the resolve job lost pull-requests: read"
  printf '%s\n' "$rs_block" | grep -q -E 'issues:[[:space:]]*read' || fail "the resolve job lost issues: read"
  bad_uses="$(grep -E '^[[:space:]]*-?[[:space:]]*uses:' "$T/wf" | grep -v -E '@[0-9a-f]{40}( |$)')"
  [ -z "$bad_uses" ] || { echo "$bad_uses" > "$T/out"; fail "an action is not pinned to a full commit sha"; }

  # #1395: the verdict records where the grading code came from. A dispatch records the branch it ran
  # on; a pull_request run records the PR's base branch (the grader checkout is the base's), not the
  # merge ref.
  grep -q -F "GRADER_REF: \${{ github.event_name == 'workflow_dispatch' && github.ref_name || github.base_ref }}" "$T/wf" \
    || fail "GRADER_REF is not the dispatch branch, or the PR's base branch on pull_request"

  # A PR may not track anything under grader/ (#1395). The grader checkout is written over the PR's tree,
  # so a tracked grader/scripts/red-first.py would be restored from the PR's index by `git checkout -- .`
  # in mutant mode and then run. Two defences: a step before the grader checkout that fails on any tracked
  # grader/ file, and a restore that cannot reach grader/.
  scenario="grader-dir-guard"
  [ "$(grep -c -F 'git ls-files grader' "$T/wf")" -eq 1 ] || fail "the workflow must hold exactly one step that checks git ls-files grader"
  guard_line="$(grep -F 'git ls-files grader' "$T/wf" | sed -E 's/^[[:space:]]*(-[[:space:]]*)?run:[[:space:]]*//')"
  guard_no="$(grep -n -F 'git ls-files grader' "$T/wf" | head -1 | cut -d: -f1)"
  second_grader_no="$(grep -n -E '^[[:space:]]+path:[[:space:]]*grader[[:space:]]*$' "$T/wf" | sed -n 2p | cut -d: -f1)"
  { [ -n "$guard_no" ] && [ -n "$second_grader_no" ] && [ "$guard_no" -lt "$second_grader_no" ]; } \
    || fail "the grader/ guard must come before the second grader checkout (the one in the red-first job)"
  GUARD_REPO="$T/guard-repo"
  mkdir -p "$GUARD_REPO/scripts"
  ( cd "$GUARD_REPO" && git init -q -b main . && git config user.email t@t && git config user.name t
    printf 'x\n' > scripts/other.sh && git add -A && git commit -q -m clean )
  run a_pr_that_tracks_nothing_under_grader_passes_the_guard bash -c "cd '$GUARD_REPO' && $guard_line"
  ok
  mkdir -p "$GUARD_REPO/grader/scripts"
  printf 'print("the PR own script")\n' > "$GUARD_REPO/grader/scripts/red-first.py"
  git -C "$GUARD_REPO" add grader/scripts/red-first.py
  git -C "$GUARD_REPO" commit -q -m "a PR that tracks the grader script"
  run a_pr_that_tracks_grader_red_first_py_fails_the_guard bash -c "cd '$GUARD_REPO' && $guard_line"
  bad
  has "grader"

  # The restore after the mutant run: with a tracked grader/ file (the guard failed to stop it), the
  # grader's copy must survive and the PR's own file under src/ must be restored.
  restore_line="$(grep -F 'git checkout -- .' "$T/wf" | sed -E 's/^[[:space:]]*//')"
  [ -n "$restore_line" ] || fail "the mutant mode has no git checkout -- . restore"
  printf 'the grader copy of the script\n' > "$GUARD_REPO/grader/scripts/red-first.py"
  printf 'mutated\n' > "$GUARD_REPO/scripts/other.sh"
  run the_mutant_restore_keeps_the_grader_copy bash -c "cd '$GUARD_REPO' && $restore_line"
  ok
  [ "$(cat "$GUARD_REPO/scripts/other.sh")" = "x" ] || fail "the restore did not undo the mutant"
  [ "$(cat "$GUARD_REPO/grader/scripts/red-first.py")" = "the grader copy of the script" ] \
    || fail "the restore replaced the grader's script with the PR's tracked copy"
fi

# ---- a result from an untrusted grader ref is refused (#1395) ---------------------------
scenario="grader-ref-refusal"
printf '{"mode": "base", "issue": 5, "spec_sha256": "abc", "new_tests": ["t::a_new_test"]}' > "$PLAN"
reset_runs; junit "$T/first.xml" "foo::t" a_new_test fail; echo 100 > "$T/first.exit"
junit "$T/headrun.xml" "foo::t" a_new_test pass; echo 0 > "$T/headrun.exit"
verdict_ref() { python3 -I "$PY" verdict --plan "$PLAN" --first "$T/first" --head-run "$T/headrun" --head "$HEAD_SHA" --grader-ref "$1" --grader-sha "$GRADER_SHA" --out "$T/result.json"; }
run verdict-on-main-is-accepted verdict_ref main
ok
grep -q '"grader_trusted": true' "$T/result.json" || fail "a result from main does not say the grader is trusted"
run verdict-on-feat-is-accepted verdict_ref feat/audit-report-export
ok
for untrusted in "ci/1395-red-first-feat" "agent/1-2" "1400/merge" "main-evil" ""; do
  run "verdict-refuses-grader-ref-[$untrusted]" verdict_ref "$untrusted"
  bad
  has "is not a trusted grader ref"
  grep -q '"ok": false' "$T/result.json" || fail "a result from [$untrusted] is not red"
  grep -q '"grader_trusted": false' "$T/result.json" || fail "a result from [$untrusted] does not say the grader is untrusted"
  grep -q "is not a trusted grader ref" "$T/result.json" || fail "the reason in result.json does not name the refusal for [$untrusted]"
done
# the refusal also applies when the job stopped before it had a plan
rm -f "$PLAN"
run verdict-without-a-plan-and-an-untrusted-ref verdict_ref "ci/x"
bad
has "is not a trusted grader ref"

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "test-red-first: all scenarios passed"
