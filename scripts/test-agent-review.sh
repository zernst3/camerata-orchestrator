#!/usr/bin/env bash
# script-test-runner: linux
# Shell test for the agent-review scripts. `gh` is stubbed on PATH: reads come from fixture files,
# writes are logged and the comment bodies kept. Covers:
#   - the gate: 5 PRs, a closed PR, a fork, a repeated number, review-alone mixed into a group,
#     the model ids, a wrong actor, and the all-good case that saves the brief and the history;
#   - the review.md splitter: three sections become three files, a missing section fails closed;
#   - the label choice (approve, changes, and the verdicts that must earn no label);
#   - the masking (an @ never pings) and the publish comments: start, footer, labels, usage comment;
#   - the usage sum over several agent sessions.
# Leaves the temp folder.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
GATE="$here/agent-review-gate.sh"
SPLIT="$here/agent-review-split.sh"
VERDICT="$here/agent-review-verdict.sh"
PUBLISH="$here/agent-review-publish.sh"
USAGE="$here/agent-review-usage.sh"
base="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/agent-review-test.XXXXXX")" && pwd -P)"
fail() { echo "FAIL: $1" >&2; exit 1; }
pass() { echo "ok: $1"; }
for s in "$GATE" "$SPLIT" "$VERDICT" "$PUBLISH" "$USAGE"; do
  [ -x "$s" ] || fail "missing script $s"
done

mkdir "$base/bin" "$base/stub"
cat > "$base/bin/gh" <<'STUB'
#!/usr/bin/env bash
echo "$*" >> "$STUB_GH_LOG"
if [ "$1" = pr ]; then # gh pr view <n> --repo o/r --json closingIssuesReferences --jq ...
  f="$STUB_DIR/closing-$3.txt"
  [ ! -f "$f" ] || cat "$f"
  exit 0
fi
[ "$1" = api ] || { echo "stub gh: unexpected call: $*" >&2; exit 9; }
shift
method=GET; path=""; body=""
while [ $# -gt 0 ]; do
  case "$1" in
    -X) method="$2"; shift 2 ;;
    --paginate) shift ;;
    -F) body="${2#body=@}"; shift 2 ;;
    -f) shift 2 ;;
    *) path="$1"; shift ;;
  esac
done
if [ "$method" = GET ]; then
  f="$STUB_DIR/$(printf '%s' "$path" | tr '/' '_').json"
  [ -f "$f" ] || { echo "Not Found: $path" >&2; exit 1; }
  cat "$f"
else
  case "$path" in
    */issues/*/comments)
      n="${path#*issues/}"; n="${n%%/*}"
      [ -z "${STUB_FAIL_COMMENT_ON:-}" ] || [ "$STUB_FAIL_COMMENT_ON" != "$n" ] || exit 1
      cat "$body" >> "$STUB_DIR/posted-$n.md"
      ;;
  esac
fi
STUB
chmod +x "$base/bin/gh"
export PATH="$base/bin:$PATH"
export STUB_GH_LOG="$base/gh.log"
export STUB_DIR="$base/stub"

sha_of() { printf '%040d' "$1"; }
# pr <n> [state] [head-repo] [labels-json] [created]  -> the PR fixture, plus empty comments and checks
pr() {
  local n="$1" state="${2:-open}" repo="${3:-o/r}" labels="${4:-[]}" created="${5:-2099-01-01T00:00:00Z}" sha
  sha="$(sha_of "$n")"
  printf '{"number":%s,"state":"%s","title":"Title %s","body":"Does the thing. Refs #%s","created_at":"%s","labels":%s,"head":{"ref":"agent/%s-1","sha":"%s","repo":{"full_name":"%s"}},"base":{"ref":"feat/audit-report-export"}}\n' \
    "$n" "$state" "$n" "$((n + 100))" "$created" "$labels" "$n" "$sha" "$repo" > "$STUB_DIR/repos_o_r_pulls_${n}.json"
  echo '[]' > "$STUB_DIR/repos_o_r_issues_${n}_comments.json"
  echo '{"check_runs":[{"name":"Format gate","conclusion":"success"},{"name":"Tests","conclusion":"failure"}]}' \
    > "$STUB_DIR/repos_o_r_commits_${sha}_check-runs.json"
  issue "$((n + 100))"
}
# issue <n> [labels-json] [state]
issue() {
  local n="$1" labels="${2:-[]}" state="${3:-open}"
  printf '{"number":%s,"state":"%s","labels":%s,"body":"Brief of issue %s.\\nDone when X."}\n' "$n" "$state" "$labels" "$n" \
    > "$STUB_DIR/repos_o_r_issues_${n}.json"
  echo '[{"user":{"login":"zernst3"},"created_at":"2026-12-10T00:00:00Z","body":"Round 1 verdict: CHANGES 2"}]' \
    > "$STUB_DIR/repos_o_r_issues_${n}_comments.json"
}
run_gate() { # leaves the exit status; output in $base/out
  rm -rf "$base/outdir"
  ( cd "$base" && env REPO=o/r PRS="$1" MODEL="${MODEL:-opus}" GROUP="${GROUP:-true}" MAX_TURNS=120 MAX_BUDGET_USD="${BUDGET:-10}" \
      ACTOR="${ACTOR:-zernst3}" TRIGGERING_ACTOR="${TRIGGERING:-zernst3}" OUT_DIR="$base/outdir" "$GATE" ) > "$base/out" 2>&1
}

# ---- the gate: all good, one PR
pr 7
run_gate 7 || fail "all good case refused: $(cat "$base/out")"
[ "$(cat "$base/outdir/model-id.txt")" = claude-opus-5-5 ] || fail "opus is not mapped to claude-opus-5-5"
[ "$(cat "$base/outdir/prs.txt")" = 7 ] || fail "prs.txt wrong"
grep -q '^Brief of issue 107' "$base/outdir/pr-7/brief-107.md" || fail "the linked issue's body is not saved as the brief"
grep -q 'Round 1 verdict' "$base/outdir/pr-7/issue-107-comments.md" || fail "the issue's comments (round history) are not saved"
grep -q 'Tests: failure' "$base/outdir/pr-7/ci.txt" || fail "CI conclusions are not saved"
grep -q 'older than 10 days: no' "$base/outdir/pr-7/meta.txt" || fail "a new PR is marked old"
[ -s "$base/outdir/pr-7/comments.md" ] || [ -e "$base/outdir/pr-7/comments.md" ] || fail "PR comments file missing"
[ "$(cat "$base/outdir/pr-7/head-sha.txt")" = "$(sha_of 7)" ] || fail "head sha not saved"
pass "gate: good case saves brief, history and CI"

MODEL=fable run_gate 7 || fail "fable refused"
[ "$(cat "$base/outdir/model-id.txt")" = claude-fable-5-2 ] || fail "fable is not mapped to claude-fable-5-2"
if MODEL=sonnet run_gate 7; then fail "a model outside opus and fable accepted"; fi
pass "gate: model ids mapped in one place; others refused"

pr 8 open o/r '[]' 2020-01-01T00:00:00Z
run_gate 8 || fail "old PR refused"
grep -q 'older than 10 days: yes' "$base/outdir/pr-8/meta.txt" || fail "an old PR is not marked old"
pass "gate: old PR is marked"

# ---- the gate refusals
for n in 1 2 3 4 5; do pr "$n"; done
run_gate "1 2 3 4" || fail "4 PRs refused: $(cat "$base/out")"
if run_gate "1 2 3 4 5"; then fail "5 PRs accepted"; fi
grep -q 'at most 4' "$base/out" || fail "5 PRs: no reason printed"
pass "gate: 4 PRs pass, 5 refused"

pr 9 closed
if run_gate 9; then fail "a closed PR accepted"; fi
grep -q 'not open' "$base/out" || fail "closed PR: no reason printed"
if run_gate "1 9"; then fail "a closed PR in a group accepted"; fi
pass "gate: closed PR refused"

pr 10 open someone-else/r
if run_gate 10; then fail "a fork PR accepted"; fi
grep -q 'fork' "$base/out" || fail "fork: no reason printed"
pass "gate: fork PR refused"

if run_gate "1 1"; then fail "a repeated number accepted"; fi
grep -q 'twice' "$base/out" || fail "duplicate: no reason printed"
if run_gate "1 01"; then fail "a repeated number with a leading zero accepted"; fi
if run_gate "1 x"; then fail "a non-number accepted"; fi
if run_gate ""; then fail "no PRs accepted"; fi
pass "gate: duplicate and odd numbers refused"

pr 11 open o/r '[{"name":"review-alone"}]'
if run_gate "1 11"; then fail "review-alone PR mixed into a group accepted"; fi
grep -q 'review-alone' "$base/out" || fail "review-alone: no reason printed"
run_gate 11 || fail "a review-alone PR on its own refused: $(cat "$base/out")"
pr 12
issue 112 '[{"name":"review-alone"}]'
if run_gate "1 12"; then fail "review-alone issue mixed into a group accepted"; fi
GROUP=false run_gate 12 || fail "review-alone issue on its own refused"
if GROUP=false run_gate "1 12"; then fail "review-alone issue accepted with group=false but two PRs"; fi
pass "gate: review-alone only reviewed alone"

pr 13
if ACTOR=someone run_gate 13; then fail "wrong actor accepted"; fi
if TRIGGERING=someone run_gate 13; then fail "wrong triggering actor accepted"; fi
pass "gate: only the owner dispatches"

# ---- the splitter
review="$base/review.md"
cat > "$review" <<'R'
## PR 21

All good.
VERDICT: APPROVE

## PR 22

1. a.rs:3: scenario, fix.
VERDICT: CHANGES 1

## PR 23

Fine.
VERDICT: APPROVE
R
rm -rf "$base/sec"
"$SPLIT" "$review" "$base/sec" 21 22 23 || fail "three sections did not split"
for n in 21 22 23; do [ -s "$base/sec/pr-$n.md" ] || fail "no file for PR $n"; done
grep -q 'a.rs:3' "$base/sec/pr-22.md" || fail "PR 22 section lost its text"
grep -q 'a.rs:3' "$base/sec/pr-21.md" && fail "PR 21 got PR 22's text"
grep -q '^## PR' "$base/sec/pr-21.md" && fail "heading left in the section"
[ "$(ls "$base/sec" | wc -l | tr -d ' ')" -eq 3 ] || fail "not exactly three files"
pass "splitter: three sections become three files"

rm -rf "$base/sec"
if "$SPLIT" "$review" "$base/sec" 21 22 23 24 2> "$base/err"; then fail "a missing section did not fail"; fi
grep -q 'PR 24' "$base/err" || fail "the missing PR is not named"
[ ! -e "$base/sec/pr-24.md" ] || fail "a file exists for the missing PR"
[ -s "$base/sec/pr-21.md" ] || fail "the good sections were dropped too"
printf '## PR 21\n\nno verdict here\n' > "$base/nov.md"
if "$SPLIT" "$base/nov.md" "$base/sec2" 21 2> /dev/null; then fail "a section with no verdict passed"; fi
[ ! -e "$base/sec2/pr-21.md" ] || fail "a section with no verdict got a file"
: > "$base/empty.md"
if "$SPLIT" "$base/empty.md" "$base/sec3" 21 2> /dev/null; then fail "an empty review passed"; fi
if "$SPLIT" "$base/nonexistent.md" "$base/sec4" 21 2> /dev/null; then fail "a missing review file passed"; fi
printf '## PR 99\n\nVERDICT: APPROVE\n' > "$base/extra.md"
if "$SPLIT" "$base/extra.md" "$base/sec5" 21 2> /dev/null; then fail "an unrequested section stood in for a requested one"; fi
[ ! -e "$base/sec5/pr-99.md" ] || fail "an unrequested PR got a file"
pass "splitter: a missing section fails closed"

# ---- the label choice
lbl() { printf '%b' "$1" > "$base/sec.md"; "$VERDICT" "$base/sec.md" 2> /dev/null; }
[ "$(lbl 'x\nVERDICT: APPROVE\n')" = review:approve ] || fail "APPROVE is not review:approve"
[ "$(lbl 'x\nVERDICT: CHANGES 3\n')" = review:changes ] || fail "CHANGES 3 is not review:changes"
if lbl 'x\nVERDICT: CHANGES 0\n' > /dev/null; then fail "CHANGES 0 earned a label"; fi
if lbl 'no verdict\n' > /dev/null; then fail "no verdict earned a label"; fi
if lbl 'VERDICT: APPROVE\nVERDICT: CHANGES 1\n' > /dev/null; then fail "two verdicts earned a label"; fi
if lbl 'VERDICT: APPROVE but also\n' > /dev/null; then fail "a verdict with extra words earned a label"; fi
pass "label: approve, changes, and nothing for a bad verdict"

# ---- publish: comments, labels, masking, usage
cat > "$base/review2.md" <<'R'
## PR 31

Thanks @zernst3, all checks pass.
VERDICT: APPROVE

## PR 32

1. a.rs:3: scenario, fix.
VERDICT: CHANGES 1

## PR 33

Fine.
VERDICT: APPROVE
R
mkdir -p "$base/results"
echo '{"subtype":"success","num_turns":10,"total_cost_usd":1.5,"modelUsage":{"m":{"inputTokens":100,"outputTokens":50,"cacheReadInputTokens":10,"cacheCreationInputTokens":5}}}' > "$base/results/result-all.json"
run_publish() { # extra env as args
  rm -f "$STUB_DIR"/posted-*.md "$base/gh.log"
  ( cd "$base" && env REPO=o/r PRS="31 32 33" MODEL=opus MODEL_ID=claude-opus-5-5 RUN_ID=555 REVIEW="$base/review2.md" \
      RESULTS_DIR="$base/results" "$@" "$PUBLISH" ) > "$base/pub.out" 2>&1
}
run_publish || fail "publish failed: $(cat "$base/pub.out")"
for n in 31 32 33; do
  head -n1 "$STUB_DIR/posted-$n.md" | grep -qx 'Automated review (opus, API)' || fail "PR $n comment does not start right"
done
tail -n1 "$STUB_DIR/posted-32.md" | grep -qx '🤖 Generated with \[Claude Code\](https://claude.com/claude-code)' || fail "comment does not end with the footer"
grep -q 'a.rs:3' "$STUB_DIR/posted-32.md" || fail "PR 32 comment lacks its section"
grep -q 'a.rs:3' "$STUB_DIR/posted-31.md" && fail "PR 31 got PR 32's section"
grep -q 'Agent review usage' "$STUB_DIR/posted-31.md" || fail "the usage comment is not on the first PR"
grep -q 'Input tokens: 100' "$STUB_DIR/posted-31.md" || fail "the usage comment has no token line"
grep -q 'Cost (USD' "$STUB_DIR/posted-31.md" || fail "the usage comment has no cost line"
grep -q 'Agent review usage' "$STUB_DIR/posted-32.md" && fail "the usage comment is on another PR too"
grep -q 'issues/31/labels -f labels\[\]=review:approve' "$base/gh.log" || fail "PR 31 not labeled approve"
grep -q 'issues/32/labels -f labels\[\]=review:changes' "$base/gh.log" || fail "PR 32 not labeled changes"
grep -q 'DELETE repos/o/r/issues/32/labels/review%3Aapprove' "$base/gh.log" || fail "approve not removed from PR 32"
grep -q 'DELETE repos/o/r/issues/31/labels/review%3Achanges' "$base/gh.log" || fail "changes not removed from PR 31"
pass "publish: comments, labels and the usage comment"

zw="$(printf '\342\200\213')"
grep -q "@${zw}zernst3" "$STUB_DIR/posted-31.md" || fail "an @ in model text was not masked"
grep -E '@[A-Za-z]' "$STUB_DIR/posted-31.md" > /dev/null && fail "a bare @name is left"
pass "masking: an @ in model text pings nobody"

# a missing section: no comment and no label for it, the others and the usage comment still post, run is red
printf '## PR 31\n\nok\nVERDICT: APPROVE\n\n## PR 33\n\nok\nVERDICT: APPROVE\n' > "$base/review3.md"
if run_publish REVIEW="$base/review3.md"; then fail "a missing section did not turn the run red"; fi
[ ! -e "$STUB_DIR/posted-32.md" ] || fail "a comment was posted for the PR with no section"
grep -q 'issues/32/labels' "$base/gh.log" && fail "a label was set for the PR with no section"
grep -q '#32' "$STUB_DIR/posted-31.md" || fail "the usage comment does not name the missing PR"
[ -s "$STUB_DIR/posted-33.md" ] || fail "the good PR 33 was not posted"
pass "publish: a missing section fails closed, the rest still posts"

# withheld output: no review comment at all, usage comment still on the first PR
if run_publish WITHHELD=true; then fail "withheld output did not turn the run red"; fi
[ ! -e "$STUB_DIR/posted-32.md" ] || fail "a review was posted from withheld output"
grep -q 'withheld' "$STUB_DIR/posted-31.md" || fail "the usage comment does not say the output was withheld"
pass "publish: withheld output posts only the usage comment"

# the agent died: usage comment says so
if run_publish AGENT_EXIT=124; then fail "an agent exit code of 124 did not turn the run red"; fi
grep -q 'exit code 124' "$STUB_DIR/posted-31.md" || fail "exit code not in the usage comment"
pass "publish: a dead agent is reported"

# ---- usage over several sessions
rm -rf "$base/results2"; mkdir "$base/results2"
echo '{"subtype":"success","num_turns":3,"total_cost_usd":0.5,"modelUsage":{"m":{"inputTokens":10,"outputTokens":5,"cacheReadInputTokens":1,"cacheCreationInputTokens":2}}}' > "$base/results2/result-a.json"
echo '{"subtype":"error_max_turns","num_turns":4,"total_cost_usd":"1.25","modelUsage":{"m":{"inputTokens":20,"outputTokens":"x","cacheReadInputTokens":3,"cacheCreationInputTokens":4}}}' > "$base/results2/result-b.json"
u="$("$USAGE" "$base/results2" claude-opus-5-5)"
printf '%s\n' "$u" | grep -q '^Agent review usage$' || fail "usage heading wrong"
printf '%s\n' "$u" | grep -q 'Input tokens: 30' || fail "input tokens not summed: $u"
printf '%s\n' "$u" | grep -q 'Output tokens: 5$' || fail "a non-number was not coerced to 0: $u"
printf '%s\n' "$u" | grep -q 'Turns: 7' || fail "turns not summed"
printf '%s\n' "$u" | grep -q 'USD, client estimate): 1.75' || fail "cost not summed: $u"
printf '%s\n' "$u" | grep -q 'Result: error_max_turns' || fail "the odd subtype is not shown"
"$USAGE" "$base/nothing" claude-opus-5-5 | grep -q 'no result JSON' || fail "no results: no honest line"
pass "usage: summed over sessions, untrusted numbers coerced"

echo "all agent-review tests passed ($base)"
