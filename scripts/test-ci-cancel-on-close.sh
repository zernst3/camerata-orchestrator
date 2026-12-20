#!/usr/bin/env bash
# script-test-runner: linux
# Shell test for scripts/ci-cancel-on-close.sh, the shell of .github/workflows/cancel-on-close.yml.
# `gh` is stubbed on PATH: reads come from fixture files, cancels are logged. Covers: the protected
# branch names; a fork's run with the same branch name; a run created after the close; this run's
# own id; a reopened pull request; a second open pull request from the same head branch; and the
# plain case that cancels exactly the right runs. Bash 3.2. Leaves the temp folder.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
SCRIPT="$here/ci-cancel-on-close.sh"
base="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/ci-cancel-test.XXXXXX")" && pwd -P)"
fail() { echo "FAIL: $1" >&2; exit 1; }
pass() { echo "ok: $1"; }
[ -x "$SCRIPT" ] || fail "missing script $SCRIPT"

mkdir "$base/bin" "$base/stub"
cat > "$base/bin/gh" <<'STUB'
#!/usr/bin/env bash
# gh api [-X METHOD] <path> [-f k=v]... [--jq expr]: answers from $STUB_DIR, applies --jq with jq.
echo "$*" >> "$STUB_GH_LOG"
[ "$1" = api ] || { echo "stub gh: unexpected call: $*" >&2; exit 9; }
shift
method=GET; path=""; jq_expr="."; status=""
while [ $# -gt 0 ]; do
  case "$1" in
    -X) method="$2"; shift 2 ;;
    -f) case "$2" in status=*) status="${2#status=}" ;; esac; shift 2 ;;
    --jq) jq_expr="$2"; shift 2 ;;
    *) path="$1"; shift ;;
  esac
done
if [ "$method" = POST ]; then
  echo "CANCEL $path" >> "$STUB_DIR/cancels.log"
  exit 0
fi
case "$path" in
  */actions/runs) f="$STUB_DIR/runs-${status}.json" ;;
  */pulls/*) f="$STUB_DIR/pull.json" ;;
  */pulls) f="$STUB_DIR/pulls-open.json" ;;
  *) echo "stub gh: unexpected path $path" >&2; exit 9 ;;
esac
[ -f "$f" ] || { echo "stub gh: no fixture $f" >&2; exit 1; }
jq -r "$jq_expr" "$f"
STUB
chmod +x "$base/bin/gh"
export PATH="$base/bin:$PATH"
export STUB_GH_LOG="$base/gh.log" STUB_DIR="$base/stub"

CLOSED=2026-12-16T10:00:00Z
# run <id> <branch> <repo> <created>
# <event> is optional and defaults to pull_request
run_json() { printf '{"id":%s,"head_branch":"%s","head_repository":{"full_name":"%s"},"created_at":"%s","event":"%s"}' "$1" "$2" "$3" "$4" "${5:-pull_request}"; }
reset() {
  rm -f "$STUB_DIR"/*.json "$STUB_DIR/cancels.log" "$base/gh.log"
  echo '{"state":"closed"}' > "$STUB_DIR/pull.json"
  echo '[]' > "$STUB_DIR/pulls-open.json"
  for s in queued in_progress waiting pending requested; do echo '{"workflow_runs":[]}' > "$STUB_DIR/runs-$s.json"; done
}
run_script() { # branch; leaves the exit status, output in $base/out
  ( cd "$base" && env REPO=o/r HEAD_REF="$1" THIS_RUN="${THIS_RUN:-99}" CLOSED_AT="$CLOSED" PR_NUMBER=5 MERGED="${MERGED:-true}" "$SCRIPT" ) > "$base/out" 2>&1
}
cancelled() { [ -f "$STUB_DIR/cancels.log" ] && sed 's/.*runs\/\([0-9]*\)\/cancel/\1/' "$STUB_DIR/cancels.log" | sort -n | tr '\n' ' ' || true; }

# protected names: nothing is read and nothing is cancelled
reset
printf '{"workflow_runs":[%s]}' "$(run_json 1 main o/r 2026-12-16T09:00:00Z)" > "$STUB_DIR/runs-queued.json"
for b in main feat/audit-report-export feat/gate-one; do
  run_script "$b" || fail "a protected branch failed the script: $(cat "$base/out")"
  [ -z "$(cancelled)" ] || fail "a run of protected branch $b was cancelled"
done
[ ! -s "$base/gh.log" ] || fail "a protected branch still called gh: $(cat "$base/gh.log")"
pass "protected branch names are never touched"

# the plain case: only this repository's runs of the branch, created at or before the close
reset
printf '{"workflow_runs":[%s,%s,%s,%s,%s,%s]}' \
  "$(run_json 1 agent/x o/r 2026-12-16T09:00:00Z)" \
  "$(run_json 2 agent/x fork/r 2026-12-16T09:00:00Z)" \
  "$(run_json 3 agent/x o/r 2026-12-16T10:00:05Z)" \
  "$(run_json 99 agent/x o/r 2026-12-16T09:30:00Z)" \
  "$(run_json 4 agent/other o/r 2026-12-16T09:00:00Z)" \
  "$(run_json 6 agent/x o/r 2026-12-16T10:00:00Z)" > "$STUB_DIR/runs-in_progress.json"
run_script agent/x || fail "the plain case failed: $(cat "$base/out")"
[ "$(cancelled)" = "1 6 " ] || fail "wrong runs cancelled: '$(cancelled)' (want 1 and 6 only)"
pass "cancels only this repository's runs created at or before the close, not its own run"

# a fork run with the same branch name is not cancelled (checked alone)
reset
printf '{"workflow_runs":[%s]}' "$(run_json 2 agent/x fork/r 2026-12-16T09:00:00Z)" > "$STUB_DIR/runs-queued.json"
run_script agent/x || fail "the fork case failed"
[ -z "$(cancelled)" ] || fail "a fork's run with the same branch name was cancelled: $(cancelled)"
pass "a fork run with the same branch name is left alone"

# a run created after the close (a reopened or re-pushed branch) is not cancelled (checked alone)
reset
printf '{"workflow_runs":[%s]}' "$(run_json 3 agent/x o/r 2026-12-16T10:00:01Z)" > "$STUB_DIR/runs-queued.json"
run_script agent/x || fail "the late run case failed"
[ -z "$(cancelled)" ] || fail "a run created after the close was cancelled: $(cancelled)"
pass "a run created after the close is left alone"

# a reopened pull request: nothing is cancelled
reset
echo '{"state":"open"}' > "$STUB_DIR/pull.json"
printf '{"workflow_runs":[%s]}' "$(run_json 1 agent/x o/r 2026-12-16T09:00:00Z)" > "$STUB_DIR/runs-queued.json"
run_script agent/x || fail "the reopened case failed"
[ -z "$(cancelled)" ] || fail "runs of a reopened pull request were cancelled: $(cancelled)"
pass "a reopened pull request keeps its runs"

# another open pull request from the same head branch: nothing is cancelled
reset
echo '[{"number":8}]' > "$STUB_DIR/pulls-open.json"
printf '{"workflow_runs":[%s]}' "$(run_json 1 agent/x o/r 2026-12-16T09:00:00Z)" > "$STUB_DIR/runs-queued.json"
run_script agent/x || fail "the second open PR case failed"
[ -z "$(cancelled)" ] || fail "runs were cancelled while another open pull request has that head: $(cancelled)"
pass "another open pull request from the same branch keeps the runs"

# a read that fails cancels nothing and fails the script
reset
rm "$STUB_DIR/pull.json"
printf '{"workflow_runs":[%s]}' "$(run_json 1 agent/x o/r 2026-12-16T09:00:00Z)" > "$STUB_DIR/runs-queued.json"
if run_script agent/x; then fail "an unreadable pull request did not fail the script"; fi
[ -z "$(cancelled)" ] || fail "runs were cancelled although the pull request could not be read"
pass "an unreadable pull request cancels nothing"

# closed WITHOUT merge: a push run is left alone (a PR into the integration branch gets its full
# suite from the branch push, and a reopen would not restart it); pull_request runs are cancelled
reset
printf '{"workflow_runs":[%s,%s]}' \
  "$(run_json 1 agent/x o/r 2026-12-16T09:00:00Z pull_request)" \
  "$(run_json 2 agent/x o/r 2026-12-16T09:00:00Z push)" > "$STUB_DIR/runs-in_progress.json"
MERGED=false run_script agent/x || fail "the unmerged close case failed: $(cat "$base/out")"
[ "$(cancelled)" = "1 " ] || fail "unmerged close: '$(cancelled)' cancelled (want only the pull_request run 1)"
pass "a close without merge leaves push runs alone"

# merged: a merged PR cannot be reopened, so every run of the branch is cancelled, push included
reset
printf '{"workflow_runs":[%s,%s]}' \
  "$(run_json 1 agent/x o/r 2026-12-16T09:00:00Z pull_request)" \
  "$(run_json 2 agent/x o/r 2026-12-16T09:00:00Z push)" > "$STUB_DIR/runs-in_progress.json"
MERGED=true run_script agent/x || fail "the merged case failed: $(cat "$base/out")"
[ "$(cancelled)" = "1 2 " ] || fail "merged: '$(cancelled)' cancelled (want 1 and 2)"
pass "a merged pull request has every run of its branch cancelled"

# MERGED must be given as true or false
reset
if MERGED=maybe run_script agent/x; then fail "a bad MERGED value did not fail the script"; fi
pass "a bad MERGED value fails"

# workflow wiring: the trigger and the fields the script needs
WF="$here/../.github/workflows/cancel-on-close.yml"
grep -q '^  pull_request:$' "$WF" || fail "workflow is not on pull_request"
grep -q 'types: \[closed\]' "$WF" || fail "workflow is not on closed only"
if grep -v '^ *#' "$WF" | grep -q 'pull_request_target'; then fail "pull_request_target is not allowed in this repo"; fi
grep -q 'MERGED: ${{ github.event.pull_request.merged }}' "$WF" || fail "workflow does not pass MERGED"
pass "the workflow is wired to pull_request closed and passes MERGED"

# the doc and the workflow header both state that a conflicting closed PR gets no run
grep -q 'merge conflict' "$WF" || fail "workflow header does not state the merge conflict limit"
grep -q 'merge conflict' "$here/../docs/NEXTEST_GATE.md" || fail "NEXTEST_GATE.md does not state the merge conflict limit"
pass "the merge conflict limit is stated in the header and the doc"

echo "all ci-cancel-on-close tests passed ($base)"
