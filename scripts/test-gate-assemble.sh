#!/usr/bin/env bash
# Shell test for scripts/gate-assemble.sh. A throwaway git repo holds a base commit; each test PR
# is a branch diff stored under $STUB_PULLS/<n>/ (pr.json, files.json, diff) and served by a stub
# gh on PATH that applies the script's own --jq expression with jq. Proves the order, the one
# commit per PR with "<title> (PR n)", the kept prefix refs and the refusals for a conflict, a
# workflow change, a binary change, an empty diff, a closed PR and a wrong base. Also checks the
# exit codes and that no PR code or git hook runs.
#
#   scripts/test-gate-assemble.sh [script]
#
# Leaves nothing behind. Kept to bash 3.2 (macOS).
set -u
SCRIPT="${1:-$(cd "$(dirname "$0")" && pwd)/gate-assemble.sh}"
T="$(mktemp -d "${TMPDIR:-/tmp}/gate-assemble-test.XXXXXX")"
trap 'rm -rf "$T"' EXIT
failures=0
scenario=""
fail() {
  echo "FAIL [$scenario]: $1" >&2
  echo "--- output ---" >&2
  cat "$T/out" >&2 2>/dev/null
  echo "--------------" >&2
  failures=$((failures + 1))
}
scenario_before=0
scenario_total=0
begin() {
  if [ -n "${scenario:-}" ]; then
    scenario_total=$((scenario_total + 1))
    if [ "$failures" -eq "$scenario_before" ]; then
      echo "PASS $scenario"
    else
      echo "FAIL $scenario"
    fi
  fi
  scenario="$1"
  scenario_before="$failures"
}

mkdir -p "$T/bin"
cat > "$T/bin/gh" <<'STUB'
#!/usr/bin/env bash
{ printf 'gh'; for a in "$@"; do printf ' [%s]' "$a"; done; echo; } >> "$STUB_GH_LOG"
cmd="$1"
shift
case "$cmd" in
  api)
    spec=""
    jq_expr=""
    while [ "$#" -gt 0 ]; do
      case "$1" in
        --jq) jq_expr="$2"; shift 2 ;;
        --paginate) shift ;;
        *) case "$1" in repos/*) spec="$1" ;; esac; shift ;;
      esac
    done
    case "$spec" in
      repos/o/r/pulls/*/files)
        n="${spec#repos/o/r/pulls/}"
        n="${n%/files}"
        fixture="$STUB_PULLS/$n/files.json" ;;
      repos/o/r/pulls/*)
        n="${spec#repos/o/r/pulls/}"
        fixture="$STUB_PULLS/$n/pr.json" ;;
      *)
        echo "stub gh: unexpected api $spec" >&2
        exit 9 ;;
    esac
    [ -f "$fixture" ] || { echo "stub gh: no fixture $fixture" >&2; exit 1; }
    if [ -n "$jq_expr" ]; then
      jq -r "$jq_expr" "$fixture"
    else
      cat "$fixture"
    fi ;;
  repo)
    jq_expr=""
    while [ "$#" -gt 0 ]; do
      case "$1" in
        --jq) jq_expr="$2"; shift 2 ;;
        *) shift ;;
      esac
    done
    if [ -n "$jq_expr" ]; then
      printf '%s\n' '{"nameWithOwner":"o/r"}' | jq -r "$jq_expr"
    else
      printf '%s\n' '{"nameWithOwner":"o/r"}'
    fi ;;
  pr)
    if [ "${1:-}" = diff ]; then
      n="${2:-}"
      fixture="$STUB_PULLS/$n/diff"
      [ -f "$fixture" ] || { echo "stub gh: no diff fixture for PR $n" >&2; exit 1; }
      cat "$fixture"
    else
      echo "stub gh: unexpected pr $*" >&2
      exit 9
    fi ;;
  *)
    echo "stub gh: unexpected command: $cmd $*" >&2
    exit 9 ;;
esac
STUB
chmod +x "$T/bin/gh"
export PATH="$T/bin:$PATH"
export STUB_PULLS="$T/pulls"
export STUB_GH_LOG="$T/gh.log"
mkdir -p "$STUB_PULLS"

git init -q "$T/repo"
cd "$T/repo" || exit 1
git config user.email t@example.test
git config user.name t
git config commit.gpgsign false
mkdir -p .github/workflows
printf 'old\n' > shared.txt
printf 'alpha\n' > alpha.txt
printf 'beta\n' > beta.txt
printf 'gamma\n' > gamma.txt
printf 'workflow\n' > .github/workflows/ci.yml
git add -A
git commit -q -m old
OLD="$(git rev-parse HEAD)"
printf 'base\n' > shared.txt
git commit -q -am base
BASE="$(git rev-parse HEAD)"
BASE_BRANCH="feat/audit-report-export"

reset_repo() {
  git checkout -q -f "$BASE"
  git clean -qfd
  for r in $(git for-each-ref --format='%(refname)' 'refs/gate/prefix/'); do
    git update-ref -d "$r"
  done
  rm -rf "$STUB_PULLS"
  mkdir -p "$STUB_PULLS"
  : > "$T/gh.log"
  rm -f "$T/pwned" "$T/pr-ran" "$T/hook-ran"
}

# new_pr <n> <title> [state] [base]: start a branch at the base and write its PR metadata.
new_pr() {
  mkdir -p "$STUB_PULLS/$1"
  jq -n --arg t "$2" --arg s "${3:-open}" --arg b "${4:-$BASE_BRANCH}" \
    '{title: $t, state: $s, base: {ref: $b}}' > "$STUB_PULLS/$1/pr.json"
  printf '[]\n' > "$STUB_PULLS/$1/files.json"
  printf '' > "$STUB_PULLS/$1/diff"
  git checkout -q -B "pr$1" "$BASE"
}

# finish_pr <n>: commit the working tree on the PR branch and record its file list and diff.
finish_pr() {
  git add -A
  git commit -q -m "pr $1"
  git diff -M --name-only "$BASE" "pr$1" \
    | jq -R -s 'split("\n") | map(select(length > 0)) | map({filename: .})' > "$STUB_PULLS/$1/files.json"
  git diff -M "$BASE" "pr$1" > "$STUB_PULLS/$1/diff"
  git checkout -q "$BASE"
}

run_assemble() {
  ( cd "$T/repo" && env REPO=o/r "$SCRIPT" "$@" ) > "$T/out" 2>&1
  status=$?
}

# 1. Each PR becomes one commit on top of the previous prefix, in order and with its message.
begin "assembles_each_pr_in_order_as_one_commit"
reset_repo
new_pr 1 "Add alpha"
printf 'alpha-one\n' > alpha.txt
finish_pr 1
new_pr 2 "Add beta"
printf 'beta-two\n' > beta.txt
finish_pr 2
run_assemble "$BASE" 1 2
[ "$status" -eq 0 ] || fail "exit $status, want 0"
[ "$(git rev-parse refs/gate/prefix/0)" = "$BASE" ] || fail "prefix 0 is not the base"
[ "$(git rev-parse refs/gate/prefix/1^)" = "$BASE" ] || fail "prefix 1 parent is not the base"
[ "$(git rev-parse refs/gate/prefix/2^)" = "$(git rev-parse refs/gate/prefix/1)" ] || fail "prefix 2 parent is not prefix 1"
[ "$(git log -1 --format=%s refs/gate/prefix/1)" = "Add alpha (PR 1)" ] || fail "PR 1 message wrong"
[ "$(git log -1 --format=%s refs/gate/prefix/2)" = "Add beta (PR 2)" ] || fail "PR 2 message wrong"
[ "$(git rev-list --count "$BASE..refs/gate/prefix/2")" -eq 2 ] || fail "not one commit per PR"
[ "$(git show refs/gate/prefix/2:alpha.txt)" = "alpha-one" ] || fail "PR 1 content missing"
[ "$(git show refs/gate/prefix/2:beta.txt)" = "beta-two" ] || fail "PR 2 content missing"
[ "$(git rev-parse HEAD)" = "$BASE" ] || fail "HEAD moved"
[ -z "$(git status --porcelain)" ] || fail "working tree changed"
grep -q '\[api\] \[repos/o/r/pulls/1\]' "$T/gh.log" || fail "PR metadata was not read through gh api"
grep -q '\[pr\] \[diff\] \[2\]' "$T/gh.log" || fail "PR 2 diff was not read through gh pr diff"

# 2. A conflicting PR is refused by its number with exit 2 and leaves no prefix for itself.
begin "a_conflicting_pr_is_refused_by_number"
reset_repo
new_pr 1 "Change shared to one"
printf 'one\n' > shared.txt
finish_pr 1
new_pr 2 "Change shared to two"
printf 'two\n' > shared.txt
finish_pr 2
run_assemble "$BASE" 1 2
[ "$status" -eq 2 ] || fail "exit $status, want 2"
grep -q 'PR 2' "$T/out" || fail "refusal does not name PR 2"
grep -qF 'the diff does not apply' "$T/out" || fail "refusal does not say the diff does not apply"
if git rev-parse --verify --quiet refs/gate/prefix/2 > /dev/null; then fail "prefix created for the conflicting PR"; fi
[ "$(git rev-parse refs/gate/prefix/1^)" = "$BASE" ] || fail "prefix 1 not kept before the conflict"

# 3. A conflict in the first PR is refused by that PR's number too.
begin "the_first_conflicting_pr_is_refused_by_its_number"
reset_repo
mkdir -p "$STUB_PULLS/7"
jq -n --arg t "Conflict with the base" --arg b "$BASE_BRANCH" \
  '{title: $t, state: "open", base: {ref: $b}}' > "$STUB_PULLS/7/pr.json"
git checkout -q -B pr7 "$OLD"
printf 'pr change\n' > shared.txt
git add -A
git commit -q -m "pr 7"
git diff -M --name-only "$OLD" pr7 \
  | jq -R -s 'split("\n") | map(select(length > 0)) | map({filename: .})' > "$STUB_PULLS/7/files.json"
git diff -M "$OLD" pr7 > "$STUB_PULLS/7/diff"
git checkout -q "$BASE"
run_assemble "$BASE" 7
[ "$status" -eq 2 ] || fail "exit $status, want 2"
grep -q 'PR 7' "$T/out" || fail "refusal does not name PR 7"
grep -qF 'the diff does not apply' "$T/out" || fail "refusal does not say the diff does not apply"
if git rev-parse --verify --quiet refs/gate/prefix/1 > /dev/null; then fail "prefix created for the conflicting first PR"; fi

# 4. A PR that changes .github/workflows/ is refused with the local gate reason.
begin "a_workflow_file_change_is_refused"
reset_repo
new_pr 1 "Touch the workflow"
printf 'changed\n' >> .github/workflows/ci.yml
finish_pr 1
run_assemble "$BASE" 1
[ "$status" -eq 2 ] || fail "exit $status, want 2"
grep -q 'PR 1' "$T/out" || fail "refusal does not name PR 1"
grep -qF 'workflow file change: use the local gate' "$T/out" || fail "exact reason missing"
if git rev-parse --verify --quiet refs/gate/prefix/1 > /dev/null; then fail "prefix created for a refused workflow PR"; fi

# 5. A workflow change is caught from the applied tree even when the PR file list is empty.
begin "a_workflow_change_with_an_empty_file_list_is_refused_from_the_tree"
reset_repo
new_pr 1 "Hide the workflow change"
printf 'changed\n' >> .github/workflows/ci.yml
finish_pr 1
printf '[]\n' > "$STUB_PULLS/1/files.json"
run_assemble "$BASE" 1
[ "$status" -eq 2 ] || fail "exit $status, want 2"
grep -q 'PR 1' "$T/out" || fail "refusal does not name PR 1"
grep -qF 'workflow file change: use the local gate' "$T/out" || fail "exact reason missing"
if git rev-parse --verify --quiet refs/gate/prefix/1 > /dev/null; then fail "prefix created for a refused workflow PR"; fi

# 6. Deleting or renaming a workflow file out of .github/workflows/ is refused too.
begin "a_workflow_deletion_or_rename_is_refused"
reset_repo
new_pr 1 "Delete the workflow"
git rm -q .github/workflows/ci.yml
finish_pr 1
run_assemble "$BASE" 1
[ "$status" -eq 2 ] || fail "deletion: exit $status, want 2"
grep -qF 'workflow file change: use the local gate' "$T/out" || fail "deletion: exact reason missing"
reset_repo
new_pr 2 "Rename the workflow"
git mv .github/workflows/ci.yml ci.yml
finish_pr 2
run_assemble "$BASE" 2
[ "$status" -eq 2 ] || fail "rename: exit $status, want 2"
grep -qF 'workflow file change: use the local gate' "$T/out" || fail "rename: exact reason missing"
if git rev-parse --verify --quiet refs/gate/prefix/1 > /dev/null; then fail "prefix created for a renamed workflow PR"; fi

# 7. A binary change gets its own reason and exit 2.
begin "a_binary_change_is_refused_as_a_binary_change"
reset_repo
new_pr 1 "Add a binary file"
printf '\000\001\002\003binary\n' > blob.bin
finish_pr 1
grep -q '^Binary files ' "$STUB_PULLS/1/diff" || fail "fixture is not a binary diff"
run_assemble "$BASE" 1
[ "$status" -eq 2 ] || fail "exit $status, want 2"
grep -q 'PR 1' "$T/out" || fail "refusal does not name PR 1"
grep -qF 'binary change' "$T/out" || fail "refusal does not say binary change"
if git rev-parse --verify --quiet refs/gate/prefix/1 > /dev/null; then fail "prefix created for a binary PR"; fi

# 8. An empty diff is refused and creates no empty commit.
begin "an_empty_diff_is_refused"
reset_repo
new_pr 1 "Empty PR"
printf '[]\n' > "$STUB_PULLS/1/files.json"
: > "$STUB_PULLS/1/diff"
git checkout -q "$BASE"
run_assemble "$BASE" 1
[ "$status" -eq 2 ] || fail "exit $status, want 2"
grep -q 'PR 1' "$T/out" || fail "refusal does not name PR 1"
grep -qi 'empty' "$T/out" || fail "refusal does not say the diff is empty"
if git rev-parse --verify --quiet refs/gate/prefix/1 > /dev/null; then fail "prefix created for an empty diff"; fi

# 9. A PR that is closed or based on another branch is refused by its number.
begin "a_closed_or_wrongly_based_pr_is_refused"
reset_repo
new_pr 1 "Closed PR" closed
printf 'one\n' > f1.txt
finish_pr 1
run_assemble "$BASE" 1
[ "$status" -eq 2 ] || fail "closed PR: exit $status, want 2"
grep -q 'PR 1' "$T/out" || fail "closed PR: refusal does not name PR 1"
grep -qi 'not open' "$T/out" || fail "closed PR: refusal does not say the PR is not open"
if git rev-parse --verify --quiet refs/gate/prefix/1 > /dev/null; then fail "prefix created for a closed PR"; fi
reset_repo
new_pr 2 "Wrong base" open main
printf 'two\n' > f2.txt
finish_pr 2
run_assemble "$BASE" 2
[ "$status" -eq 2 ] || fail "wrong base: exit $status, want 2"
grep -q 'PR 2' "$T/out" || fail "wrong base: refusal does not name PR 2"
grep -qi 'not based on' "$T/out" || fail "wrong base: refusal does not say the base is wrong"
if git rev-parse --verify --quiet refs/gate/prefix/1 > /dev/null; then fail "prefix created for a wrongly based PR"; fi

# 10. An empty PR title is refused by number and creates no prefix.
begin "an_empty_pr_title_is_refused"
reset_repo
new_pr 1 "   "
printf 'one\n' > f1.txt
finish_pr 1
run_assemble "$BASE" 1
[ "$status" -eq 2 ] || fail "exit $status, want 2"
grep -q 'PR 1' "$T/out" || fail "refusal does not name PR 1"
grep -qi 'title' "$T/out" || fail "refusal does not say the title is empty"
if git rev-parse --verify --quiet refs/gate/prefix/1 > /dev/null; then fail "prefix created for an empty title PR"; fi

# 11. Every prefix is kept as a local ref, so the last PR can be dropped from the gate.
begin "prefixes_are_kept_for_drop_last"
reset_repo
new_pr 1 "Add one"
printf 'one\n' > f1.txt
finish_pr 1
new_pr 2 "Add two"
printf 'two\n' > f2.txt
finish_pr 2
new_pr 3 "Add three"
printf 'three\n' > f3.txt
finish_pr 3
run_assemble "$BASE" 1 2 3
[ "$status" -eq 0 ] || fail "exit $status, want 0"
for k in 0 1 2 3; do
  git rev-parse --verify --quiet "refs/gate/prefix/$k^{commit}" > /dev/null || fail "missing prefix $k"
done
[ "$(git rev-parse refs/gate/prefix/0)" = "$BASE" ] || fail "prefix 0 is not the base"
[ "$(git rev-list --count "$BASE..refs/gate/prefix/2")" -eq 2 ] || fail "drop-last prefix is not two commits"
[ "$(git show refs/gate/prefix/2:f1.txt)" = "one" ] || fail "drop-last prefix lacks PR 1"
[ "$(git show refs/gate/prefix/2:f2.txt)" = "two" ] || fail "drop-last prefix lacks PR 2"
if git cat-file -e "refs/gate/prefix/2:f3.txt" 2> /dev/null; then fail "drop-last prefix has PR 3"; fi
[ "$(git show refs/gate/prefix/3:f3.txt)" = "three" ] || fail "final prefix lacks PR 3"

# 12. A later, shorter assembly clears stale prefix refs from an earlier run.
begin "a_shorter_assembly_clears_stale_prefixes"
reset_repo
new_pr 1 "Add one"
printf 'one\n' > f1.txt
finish_pr 1
new_pr 2 "Add two"
printf 'two\n' > f2.txt
finish_pr 2
run_assemble "$BASE" 1 2
[ "$status" -eq 0 ] || fail "first assembly failed"
run_assemble "$BASE" 1
[ "$status" -eq 0 ] || fail "second assembly failed"
if git rev-parse --verify --quiet refs/gate/prefix/2 > /dev/null; then fail "stale prefix 2 kept after a shorter assembly"; fi
git rev-parse --verify --quiet "refs/gate/prefix/1^{commit}" > /dev/null || fail "prefix 1 missing after the shorter assembly"

# 13. No PR code or git hook runs and the title is data rather than a command.
begin "never_runs_code_or_hooks_from_a_pr"
reset_repo
new_pr 1 "Title \$(touch $T/pwned)"
printf '#!/bin/sh\ntouch %s/pr-ran\n' "$T" > evil.sh
chmod +x evil.sh
finish_pr 1
mkdir -p .git/hooks
printf '#!/bin/sh\ntouch %s/hook-ran\n' "$T" > .git/hooks/post-commit
chmod +x .git/hooks/post-commit
run_assemble "$BASE" 1
[ "$status" -eq 0 ] || fail "exit $status, want 0"
[ ! -e "$T/hook-ran" ] || fail "post-commit hook ran"
[ ! -e "$T/pwned" ] || fail "PR title was executed"
[ ! -e "$T/pr-ran" ] || fail "PR code ran"
[ ! -e "$T/repo/evil.sh" ] || fail "PR file was written to the working tree"
[ "$(git log -1 --format=%s refs/gate/prefix/1)" = "Title \$(touch $T/pwned) (PR 1)" ] || fail "title not kept verbatim"
rm -f .git/hooks/post-commit

# 14. Missing PR data is an internal failure (exit 1), names that PR and creates no prefix.
begin "missing_pr_data_is_an_internal_failure"
for missing in pr.json files.json diff; do
  reset_repo
  new_pr 1 "Good PR"
  printf 'one\n' > f1.txt
  finish_pr 1
  rm -f "$STUB_PULLS/1/$missing"
  run_assemble "$BASE" 1
  [ "$status" -eq 1 ] || fail "missing $missing: exit $status, want 1"
  grep -q 'PR 1' "$T/out" || fail "missing $missing: failure does not name PR 1"
  if git rev-parse --verify --quiet refs/gate/prefix/1 > /dev/null; then fail "prefix created with missing $missing"; fi
done

# 15. Bad arguments are refused before anything is assembled and a leading zero is not a PR number.
begin "invalid_arguments_are_refused"
reset_repo
run_assemble
[ "$status" -eq 2 ] || fail "no arguments exit $status, want 2"
run_assemble "$BASE"
[ "$status" -eq 2 ] || fail "missing PR list exit $status, want 2"
run_assemble "$BASE" abc
[ "$status" -eq 2 ] || fail "non-numeric PR exit $status, want 2"
run_assemble "$BASE" 0
[ "$status" -eq 2 ] || fail "PR 0 exit $status, want 2"
run_assemble "$BASE" 01
[ "$status" -eq 2 ] || fail "leading zero PR 01 exit $status, want 2"
run_assemble "$BASE" 007
[ "$status" -eq 2 ] || fail "leading zero PR 007 exit $status, want 2"
run_assemble "$BASE" "1;touch"
[ "$status" -eq 2 ] || fail "shell text in PR exit $status, want 2"
run_assemble no-such-base 1
[ "$status" -eq 1 ] || fail "unknown base exit $status, want 1"
if git rev-parse --verify --quiet refs/gate/prefix/1 > /dev/null; then fail "prefix created for invalid arguments"; fi

begin ""
if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s) in $scenario_total scenario(s)" >&2
  exit 1
fi
echo "test-gate-assemble: all $scenario_total scenarios passed"
