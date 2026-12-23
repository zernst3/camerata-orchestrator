#!/usr/bin/env bash
# Shell test for agent-build-collect.sh, agent-build-check.sh, agent-build-publish.sh and
# agent-build-report.sh. A throwaway "origin" (bare repo) and a clone stand in for GitHub; `gh` is
# stubbed and logs its calls. The good path builds its bundle with the collect script, the exact
# code the workflow runs. Covers: a good bundle pushes only agent/<issue>-<run> and opens a DRAFT
# PR, then comments; base moving during the run still publishes; refuses a bundle that carries
# main, a feat/ branch or another agent name, history that does not descend from the start commit,
# a protected path (plain, renamed away, non-ASCII, added then removed); failure paths (push
# rejected, PR creation fails, agent exit code, no result, smoke) still post the usage comment;
# the report treats the result JSON as untrusted; one PR per story (a fix round fast-forwards the
# story's branch and comments on its one bot PR; a moved branch or an unreadable lookup stops; an
# untrusted or missing PR is a first round); an empty change (empty commit, add then revert, empty fix
# round) publishes nothing and the empty check runs before the round is decided; an empty or unknown
# START_SHA falls back to origin/<BASE> (through a copy with a stub check; the real check refuses it);
# a base that gained the identical change publishes nothing for a first round but not for a fix round;
# a mode-only or one-line change still publishes. Leaves the temp folder.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
CHECK="$here/agent-build-check.sh"
PUBLISH="$here/agent-build-publish.sh"
REPORT="$here/agent-build-report.sh"
COLLECT="$here/agent-build-collect.sh"
base="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/agent-publish-test.XXXXXX")" && pwd -P)"
fail() { echo "FAIL: $1" >&2; exit 1; }
BASE=feat/audit-report-export

mkdir "$base/bin"
cat > "$base/bin/gh" <<'STUB'
#!/usr/bin/env bash
{ printf 'gh'; for a in "$@"; do printf ' [%s]' "$a"; done; echo; } >> "$STUB_GH_LOG"
case "$1 $2" in
  "issue comment")
    while [ "$#" -gt 0 ]; do
      if [ "$1" = --body-file ]; then cat "$2" >> "$STUB_COMMENT_LOG"; echo "=====" >> "$STUB_COMMENT_LOG"; fi
      shift
    done ;;
  "pr create")
    [ -z "${STUB_FAIL_PR:-}" ] || { echo "stub: pr create failed" >&2; exit 1; }
    while [ "$#" -gt 0 ]; do
      if [ "$1" = --body-file ]; then cat "$2" >> "$STUB_PR_BODY_LOG"; fi
      shift
    done
    echo "https://github.com/o/r/pull/99" ;;
  "pr comment")
    [ -z "${STUB_FAIL_PR_COMMENT:-}" ] || { echo "stub: pr comment failed" >&2; exit 1; }
    while [ "$#" -gt 0 ]; do
      if [ "$1" = --body-file ]; then cat "$2" >> "$STUB_PR_COMMENT_LOG"; echo "=====" >> "$STUB_PR_COMMENT_LOG"; fi
      shift
    done ;;
  "api repos/"*"/pulls?"*)
    # The open-PR lookup of a fix round: the answer is the file STUB_PULLS_FILE (none: an empty answer).
    [ -z "${STUB_FAIL_PULLS:-}" ] || { echo "stub: pulls lookup refused" >&2; exit 1; }
    [ -z "${STUB_PULLS_FILE:-}" ] || cat "$STUB_PULLS_FILE" ;;
  "api repos/"*)
    [ -z "${STUB_FAIL_API:-}" ] || { echo "stub: api call refused" >&2; exit 1; } ;;
  "workflow run")
    case " $* " in *" scope=light "*) [ -z "${STUB_REFUSE_LIGHT:-}" ] || { echo "stub: Unexpected inputs provided: [scope]" >&2; exit 1; } ;; esac
    case "$3" in "${STUB_FAIL_DISPATCH:-@none@}") echo "stub: dispatch failed" >&2; exit 1 ;; esac ;;
esac
STUB
chmod +x "$base/bin/gh"
export PATH="$base/bin:$PATH"
export STUB_GH_LOG="$base/gh.log"
export STUB_COMMENT_LOG="$base/comments.log"
export STUB_PR_BODY_LOG="$base/prbody.log"
export STUB_PR_COMMENT_LOG="$base/prcomment.log"

git init -q --bare -b main "$base/origin.git"
git clone -q "$base/origin.git" "$base/repo" 2>/dev/null
cd "$base/repo"
git config user.email t@example.test; git config user.name t
echo a > f; mkdir -p .github/workflows scripts; echo w > .github/workflows/x.yml
echo g > scripts/agent-build-gate.sh
git add -A; git commit -q -m one
git branch -M main
git push -q origin main
git checkout -q -b "$BASE"; echo b >> f; git commit -q -am base; git push -q origin "$BASE"
git fetch -q origin
START="$(git rev-parse "origin/$BASE")"

# make_bundle <ref-name> <text> [file] -- one commit on top of START on that ref, bundled by name
make_bundle() {
  git checkout -q -B "$1" "$START"
  mkdir -p "$(dirname "${3:-f}")"
  echo "$2" >> "${3:-f}"
  # AEMAIL and CEMAIL set the author and committer address (default t@example.test, the repo's own).
  git add -A; GIT_AUTHOR_EMAIL="${AEMAIL:-t@example.test}" GIT_COMMITTER_EMAIL="${CEMAIL:-t@example.test}" git commit -q -m "agent change" -m "${TRAILER:-Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>}"
  rm -f "$base/a.bundle"
  git bundle create "$base/a.bundle" "$START..$1" 2>/dev/null
  git checkout -q "$BASE"; git branch -q -D "$1"
}
cat > "$base/summary.md" <<'MD'
Did the thing.

Smoke test: ran it. Thanks @name for the idea.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
MD
cat > "$base/result.json" <<'JSON'
{"type":"result","subtype":"success","is_error":false,"num_turns":12,"total_cost_usd":1.2345,
 "usage":{"input_tokens":100,"output_tokens":200,"cache_read_input_tokens":300,"cache_creation_input_tokens":400},
 "modelUsage":{"claude-sonnet-5-5":{"inputTokens":1000,"outputTokens":2000,"cacheReadInputTokens":3000,"cacheCreationInputTokens":4000,"costUSD":1.2345}}}
JSON
check() { "$CHECK" "$base/a.bundle" "origin/$BASE" 7 555 "${1:-$START}" > "$base/out" 2>&1; }
publish() {
  REPO=o/r ISSUE=7 RUN_ID=555 BASE="$BASE" MODEL="${MODEL_ID:-claude-sonnet-5-5}" PROVIDER="${PROV:-anthropic}" BUNDLE="$base/a.bundle" \
    START_SHA="${START_SHA-$START}" AGENT_EXIT="${AGENT_EXIT:-0}" SMOKE="${SMOKE:-false}" WITHHELD="${WITHHELD:-false}" WITHHELD_CAUSE="${WITHHELD_CAUSE:-found}" OUTPUT_MISSING="${OUTPUT_MISSING:-false}" \
    SUMMARY="${SUMMARY_FILE:-$base/summary.md}" RESULT_JSON="${RESULT_JSON:-$base/result.json}" "$PUBLISH" > "$base/out" 2>&1
}
reset_origin() { # drop agent branches on origin
  git -C "$base/origin.git" for-each-ref --format='%(refname)' 'refs/heads/agent' | while read -r r; do git -C "$base/origin.git" update-ref -d "$r"; done
}

# the workflow's own collect step: branch name bundle, not HEAD (the agent may sit on another branch)
git checkout -q -B agent/7-555 "$START"; echo x >> f; git commit -q -am "agent" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
git checkout -q -b scratch-other-branch   # HEAD is NOT the agent branch
mkdir "$base/ws-out"
ISSUE=7 RUN_ID=555 START_SHA="$START" OUT="$base/ws-out" RESULT_JSON="$base/result.json" \
  STDERR_FILE="$base/stderr.txt" EXIT_CODE_FILE="$base/exit.txt" BRANCH_DIR="$base/repo" \
  "$COLLECT" > "$base/out" 2>&1 || fail "collect failed: $(cat "$base/out")"
[ "$(git bundle list-heads "$base/ws-out/agent.bundle" | awk '{print $2}')" = "refs/heads/agent/7-555" ] || fail "collect bundle ref is not the branch name"
cp "$base/ws-out/agent.bundle" "$base/a.bundle"
# The loop's notes: with LOOP_DIR set, notes.md is copied (cut at 20000 bytes); without it, no loop-notes.md.
mkdir "$base/loopdir"; head -c 30000 /dev/zero | tr '\0' 'n' > "$base/loopdir/notes.md"
for withloop in yes no; do
  rm -rf "$base/ws-out2"; mkdir "$base/ws-out2"
  if [ "$withloop" = yes ]; then loopvar="$base/loopdir"; else loopvar=""; fi
  ( unset LOOP_DIR; [ -z "$loopvar" ] || export LOOP_DIR="$loopvar"
    ISSUE=7 RUN_ID=555 START_SHA="$START" OUT="$base/ws-out2" RESULT_JSON="$base/result.json" \
    STDERR_FILE="$base/stderr.txt" EXIT_CODE_FILE="$base/exit.txt" BRANCH_DIR="$base/repo" \
    "$COLLECT" ) > "$base/out" 2>&1 || fail "collect (loop $withloop) failed: $(cat "$base/out")"
  if [ "$withloop" = yes ]; then
    [ -f "$base/ws-out2/loop-notes.md" ] || fail "collect: LOOP_DIR set but no loop-notes.md"
    [ "$(wc -c < "$base/ws-out2/loop-notes.md" | tr -d ' ')" -eq 20000 ] || fail "collect: loop-notes.md is not cut at 20000 bytes"
  else
    [ ! -e "$base/ws-out2/loop-notes.md" ] || fail "collect: loop-notes.md exists without LOOP_DIR"
  fi
done
git checkout -q "$BASE"; git branch -q -D scratch-other-branch agent/7-555

# the base moves during the run: still checked and published
git checkout -q -B moved "origin/$BASE"; echo moved >> f; git commit -q -am "other work"; git push -q origin "moved:$BASE"
git checkout -q "$BASE"; git branch -q -D moved; git fetch -q origin; git reset -q --hard "origin/$BASE"
NEW_TIP="$(git rev-parse "origin/$BASE")"
[ "$NEW_TIP" != "$START" ] || fail "test setup: base did not move"
check || fail "work refused after base moved: $(cat "$base/out")"
: > "$base/gh.log"
publish || fail "publish failed after base moved: $(cat "$base/out")"
[ "$(git -C "$base/origin.git" for-each-ref --format='%(refname)' | sort | tr '\n' ' ')" = "refs/heads/agent/7-555 refs/heads/$BASE refs/heads/main " ] || fail "unexpected refs on origin"
[ "$(git -C "$base/origin.git" rev-parse "refs/heads/$BASE")" = "$NEW_TIP" ] || fail "base moved by publish"
grep -q '\[--draft\]' "$base/gh.log" || fail "PR is not a draft"
grep -q "\[--base\] \[$BASE\]" "$base/gh.log" || fail "PR base wrong"
grep -q '\[--head\] \[agent/7-555\]' "$base/gh.log" || fail "PR head wrong"
grep -q '\[--body-file\]' "$base/gh.log" || fail "PR body not passed by file"
grep -q '\[issue\] \[comment\] \[7\]' "$base/gh.log" || fail "no issue comment"
# The warm loop's verdict (PR_READY): ready only when the critic approved AND the precheck is clean;
# the critic is advisory, so a blocking precheck or a missing flag keeps the PR a draft. The loop's
# notes (open must-fix items) go into the body either way.
printf '#!/usr/bin/env bash\nexit 0\n' > "$base/bin/precheck-ok"; chmod +x "$base/bin/precheck-ok"
printf '#!/usr/bin/env bash\necho "check 7: merge conflict"\nexit 1\n' > "$base/bin/precheck-hit"; chmod +x "$base/bin/precheck-hit"
printf '#!/usr/bin/env bash\necho "check 3: only warnings"\nexit 3\n' > "$base/bin/precheck-warn"; chmod +x "$base/bin/precheck-warn"
printf 'In-job critic: draft.\nOpen must-fix items from the last critic run:\n- a.rs:3 ping @someone\n' > "$base/loop-notes.md"
reset_origin; : > "$base/gh.log"; : > "$base/prbody.log"; : > "$base/comments.log"
PR_READY=true LOOP_NOTES="$base/loop-notes.md" PRECHECK="$base/bin/precheck-ok" publish || fail "a ready publish failed: $(cat "$base/out")"
grep -q '\[pr\] \[create\]' "$base/gh.log" || fail "ready: no PR was opened"
grep -q '\[--draft\]' "$base/gh.log" && fail "ready: PR_READY=true with a clean precheck still opened a draft"
grep -q 'Ready pull request: https' "$base/comments.log" || fail "ready: the issue comment does not name the pull request as ready"
grep -q 'Draft pull request' "$base/comments.log" && fail "ready: the issue comment calls the pull request a draft"
grep -q 'in-job critic approved it' "$base/prbody.log" || fail "ready: the body does not say the critic approved and that it is advisory"
grep -q 'only when the precheck is clean' "$base/prbody.log" || fail "ready: the body does not state the precheck condition"
grep -q 'must-fix items' "$base/prbody.log" || fail "the loop notes are not in the body"
grep -q "@someone" "$base/prbody.log" && fail "an at sign of the loop notes pings someone"
reset_origin; : > "$base/gh.log"; : > "$base/comments.log"; : > "$base/prbody.log"
PR_READY=true PRECHECK="$base/bin/precheck-hit" publish || fail "a ready publish with a blocking hit failed: $(cat "$base/out")"
grep -q '\[--draft\]' "$base/gh.log" || fail "a blocking precheck hit did not keep the PR a draft"
grep -q 'Ready for the independent review: the in-job critic' "$base/prbody.log" && fail "hit: a draft body says it is ready for the independent review"
grep -q 'in-job critic approved it' "$base/prbody.log" || fail "hit: the body does not say the critic approved"
# precheck exit 3 (warnings only) is not clean either: the PR stays a draft
reset_origin; : > "$base/gh.log"; : > "$base/comments.log"; : > "$base/prbody.log"
PR_READY=true PRECHECK="$base/bin/precheck-warn" publish || fail "a ready publish with precheck warnings failed: $(cat "$base/out")"
grep -q '\[--draft\]' "$base/gh.log" || fail "precheck exit 3 did not keep the PR a draft"
grep -q 'Ready for the independent review: the in-job critic' "$base/prbody.log" && fail "warn: a draft body says it is ready for the independent review"
grep -q 'in-job critic approved it' "$base/prbody.log" || fail "warn: the body does not say the critic approved"
grep -q 'Draft pull request: https' "$base/comments.log" || fail "a draft PR is not named a draft in the issue comment"
reset_origin; : > "$base/gh.log"; : > "$base/prbody.log"
PR_READY=false PRECHECK="$base/bin/precheck-ok" publish || fail "a draft publish failed: $(cat "$base/out")"
grep -q '\[--draft\]' "$base/gh.log" || fail "PR_READY=false opened a ready PR"
grep -q 'A draft: review it' "$base/prbody.log" || fail "PR_READY=false: the body does not say it is a draft"
grep -q 'in-job critic approved' "$base/prbody.log" && fail "PR_READY=false: the body claims a critic approval"
reset_origin; : > "$base/gh.log"; : > "$base/comments.log"
unset PR_READY
publish || fail "a plain publish failed: $(cat "$base/out")"
grep -q '\[--draft\]' "$base/gh.log" || fail "no PR_READY at all opened a ready PR"
# the draft PR gets a CI run: ci.yml is dispatched on the agent branch, after the PR exists
for wf in ci.yml script-tests.yml; do
  grep -qF "[workflow] [run] [$wf] [--repo] [o/r] [--ref] [agent/7-555]" "$base/gh.log" || fail "$wf was not dispatched on the agent branch"
done
# Red first (#1395) is dispatched on a trusted grader ref picked by a fixed rule (main for a main base,
# feat/audit-report-export otherwise), never the agent branch and never the build's base input, with
# the PR number and the head sha the publish job pushed. This base is feat, so the ref is feat.
PUSHED="$(git -C "$base/origin.git" rev-parse refs/heads/agent/7-555)"
grep -qF "[workflow] [run] [red-first.yml] [--repo] [o/r] [--ref] [feat/audit-report-export] [-f] [pr=99] [-f] [head=$PUSHED]" "$base/gh.log" || fail "red-first.yml was not dispatched on the trusted grader ref (feat/audit-report-export) with pr and head"
if grep -F '[red-first.yml]' "$base/gh.log" | grep -qF '[agent/7-555]'; then fail "red-first.yml was dispatched on the agent branch"; fi
# UI checks wait for an approving pre-review (owner, 2026-12-18): publish never dispatches them
if grep -qF '[ui-checks.yml]' "$base/gh.log"; then fail "ui-checks.yml was dispatched by publish (it runs after the pre-review approves)"; fi
[ "$(grep -c 'workflow\] \[run' "$base/gh.log")" -eq 3 ] || fail "expected exactly three dispatches"
# #1448: only ci.yml asks for the light set, and only with the exact input scope=light
grep -qF "[workflow] [run] [ci.yml] [--repo] [o/r] [--ref] [agent/7-555] [-f] [scope=light]" "$base/gh.log" || fail "ci.yml was not dispatched with scope=light: $(grep 'workflow\] \[run' "$base/gh.log")"
[ "$(grep -c 'scope=' "$base/gh.log")" -eq 1 ] || fail "only the ci.yml dispatch may carry a scope input"
[ "$(grep -n 'workflow\] \[run' "$base/gh.log" | head -1 | cut -d: -f1)" -gt "$(grep -n 'pr\] \[create' "$base/gh.log" | head -1 | cut -d: -f1)" ] || fail "CI dispatched before the PR"
START="$NEW_TIP"   # later bundles are cut from the new tip

# The ref Red first is dispatched on comes from a fixed rule (#1395, ruling 1 amended): main when the
# PR's base is main, feat/audit-report-export otherwise. It is never the build's base input (a round
# build's base is the previous agent branch, whose copy of red-first.py would grade its own PR) and
# never the agent branch.
red_first_ref() { grep -F '[red-first.yml]' "$base/gh.log" | sed -n 's/.*\[--ref\] \[\([^]]*\)\].*/\1/p'; }
# a feat base dispatches on feat
[ "$(red_first_ref)" = "$BASE" ] || fail "a feat base did not dispatch red-first.yml on feat: $(red_first_ref)"
# an agent-branch base (a round build) dispatches on feat, not on that agent branch
reset_origin; git push -q origin "$START:refs/heads/agent/6-444"; git fetch -q origin
make_bundle agent/7-555 round; : > "$base/gh.log"
BASE=agent/6-444 publish || fail "publish on an agent base failed: $(cat "$base/out")"
[ "$(red_first_ref)" = "$BASE" ] || fail "an agent-branch base did not dispatch red-first.yml on feat: $(red_first_ref)"
[ "$(red_first_ref)" != agent/6-444 ] || fail "red-first.yml was dispatched on the build's base input"
[ "$(red_first_ref)" != agent/7-555 ] || fail "red-first.yml was dispatched on the agent branch"
grep -qF '[--base] [agent/6-444]' "$base/gh.log" || fail "test setup: the PR was not based on the agent branch"
# a main base dispatches on main
reset_origin
MAIN_START="$(git rev-parse origin/main)"; FEAT_START="$START"; START="$MAIN_START"
make_bundle agent/7-555 mainwork; : > "$base/gh.log"
BASE=main publish || fail "publish on a main base failed: $(cat "$base/out")"
[ "$(red_first_ref)" = main ] || fail "a main base did not dispatch red-first.yml on main: $(red_first_ref)"
START="$FEAT_START"; reset_origin
# The precheck's merge check (check 7): a round based on an earlier agent round merges into feat, where
# the merge gate lands the story; any other base never inherits a PRECHECK_MERGE_BASE.
printf '#!/usr/bin/env bash\necho "${PRECHECK_MERGE_BASE-unset}" > "%s/precheck-merge.txt"\nexit 0\n' "$base" > "$base/bin/precheck-merge"; chmod +x "$base/bin/precheck-merge"
git push -q origin "$START:refs/heads/agent/6-444"; git fetch -q origin
make_bundle agent/7-555 chained; rm -f "$base/precheck-merge.txt"
BASE=agent/6-444 PRECHECK="$base/bin/precheck-merge" publish || fail "publish of a chained round failed: $(cat "$base/out")"
[ "$(cat "$base/precheck-merge.txt" 2> /dev/null)" = origin/feat/audit-report-export ] \
  || fail "a chained round's precheck merge base is $(cat "$base/precheck-merge.txt" 2> /dev/null), not origin/feat/audit-report-export"
reset_origin; make_bundle agent/7-555 featround; rm -f "$base/precheck-merge.txt"
PRECHECK_MERGE_BASE=origin/main PRECHECK="$base/bin/precheck-merge" publish || fail "publish with an inherited merge base failed: $(cat "$base/out")"
[ "$(cat "$base/precheck-merge.txt" 2> /dev/null)" = unset ] || fail "an inherited PRECHECK_MERGE_BASE reached a feat round's precheck: $(cat "$base/precheck-merge.txt" 2> /dev/null)"
reset_origin

# @mentions in the summary ping nobody: a zero-width space follows every @ in the PR body
grep -q '@name' "$base/prbody.log" && fail "a raw @name reached the PR body"
grep -q "@$(printf '\342\200\213')name" "$base/prbody.log" || fail "the @ was not broken with a zero-width space"
grep -q 'Did the thing' "$base/prbody.log" || fail "summary text lost"

# report: tokens, model, turns, cost; whole-run totals
"$REPORT" "$base/result.json" claude-sonnet-5-5 > "$base/report.md"
for want in 'Input tokens: 1000' 'Output tokens: 2000' 'Cache read tokens: 3000' 'Cache write tokens: 4000' 'Model: claude-sonnet-5-5' 'Turns: 12' 'Cost (USD, client estimate): 1.2345'; do
  grep -qF "$want" "$base/report.md" || fail "report lacks '$want'"
done
"$REPORT" "$base/missing.json" claude-sonnet-5-5 | grep -q 'no result' || fail "missing result not reported"
# untrusted fields: strings in number fields become 0, a hostile subtype becomes unknown
cat > "$base/hostile.json" <<'JSON'
{"subtype":"x\n@everyone [click](http://evil)","num_turns":"@mallory","total_cost_usd":"$$$","usage":{"input_tokens":"<img>","output_tokens":5}}
JSON
"$REPORT" "$base/hostile.json" claude-sonnet-5-5 > "$base/report.md"
grep -q '@' "$base/report.md" && fail "hostile text reached the report"
grep -qF 'Turns: 0' "$base/report.md" || fail "hostile turns not coerced"
grep -qF 'Result: unknown' "$base/report.md" || fail "hostile subtype not replaced"
grep -qF 'Output tokens: 5' "$base/report.md" || fail "good number lost"

# report, openrouter: the slug is shown, and the comment says the cost may be wrong and where the money cap is
"$REPORT" "$base/result.json" deepseek/deepseek-v4 openrouter > "$base/report.md"
grep -qF 'Model: deepseek/deepseek-v4 (via OpenRouter)' "$base/report.md" || fail "openrouter slug not shown"
grep -qi 'may be wrong' "$base/report.md" || fail "openrouter report lacks the cost warning"
grep -qi 'credit limit' "$base/report.md" || fail "openrouter report lacks the money cap note"
grep -qi 'dashboard' "$base/report.md" || fail "openrouter report lacks the dashboard note"
"$REPORT" "$base/result.json" 'deepseek/x;rm -rf' openrouter | grep -qF 'Model: unknown' || fail "a hostile openrouter slug reached the report"
"$REPORT" "$base/result.json" claude-sonnet-5-5 anthropic | grep -qi 'may be wrong' && fail "anthropic report carries the openrouter warning" || true
"$REPORT" "$base/result.json" deepseek/deepseek-v4 | grep -qF 'Model: unknown' || fail "a slug passed without the openrouter provider"
"$REPORT" "$base/result.json" claude-sonnet-5-5 bedrock | grep -qF 'Model: claude-sonnet-5-5' || fail "unknown provider broke the report"

# refusals: no push, no PR, but still the usage comment
for bad in main feat/other release/x agent/8-555 agent/7-556 agent/7-555/extra; do
  make_bundle "$bad" y
  if check; then fail "bundle on '$bad' accepted"; fi
  reset_origin; : > "$base/gh.log"
  if publish; then fail "publish of '$bad' succeeded"; fi
  if grep -q '\[pr\] \[create\]' "$base/gh.log"; then fail "PR opened for refused bundle '$bad'"; fi
  grep -q '\[issue\] \[comment\]' "$base/gh.log" || fail "no usage comment for refused bundle '$bad'"
done
[ -z "$(git -C "$base/origin.git" for-each-ref 'refs/heads/agent' 'refs/heads/feat/other')" ] || fail "a refused ref reached origin"

# history that does not descend from the start commit (the agent rebased onto something else)
git checkout -q -B agent/7-555 "$START~1"
echo z >> f; git commit -q -am "rewritten"; echo q >> f; git commit -q -am "agent"
rm -f "$base/a.bundle"; git bundle create "$base/a.bundle" "$START~1..agent/7-555" 2>/dev/null
git checkout -q "$BASE"; git branch -q -D agent/7-555
if check; then fail "history not on top of the start commit accepted"; fi
grep -qi 'start commit' "$base/out" || fail "no start-commit reason printed"
# a start commit that is not in the base's history is refused too
make_bundle agent/7-555 s
git checkout -q --orphan fake-start; git commit -q --allow-empty -m fake; FAKE="$(git rev-parse HEAD)"; git checkout -q -f "$BASE"; git branch -q -D fake-start
if check "$FAKE"; then fail "start commit outside base history accepted"; fi

# protected paths: plain, renamed away, renamed into, non-ASCII, added then removed
mkname() { mkdir -p "$(dirname "$1")"; echo p > "$1"; }
protected() { # label  setup-commands...
  git checkout -q -B agent/7-555 "$START"
  eval "$2"
  rm -f "$base/a.bundle"; git bundle create "$base/a.bundle" "$START..agent/7-555" 2>/dev/null
  git checkout -q -f "$BASE"; git branch -q -D agent/7-555
  if check; then fail "$1 accepted"; fi
  grep -q 'protected' "$base/out" || fail "$1: no protected-path reason"
}
protected "plain workflow edit" 'echo p >> .github/workflows/x.yml; git commit -qam c'
protected "agent-build script edit" 'echo p >> scripts/agent-build-gate.sh; git commit -qam c'
protected "prompt path" 'mkdir -p ci/agent-build; echo p > ci/agent-build/prompt.md; git add -A; git commit -qm c'
protected "scratch folder" 'mkdir -p .agent-out; echo p > .agent-out/pr-summary.md; git add -A; git commit -qm c'
protected "rename out of a protected path" 'git mv scripts/agent-build-gate.sh scripts/moved.sh; git commit -qm c'
protected "rename into a protected path" 'git mv f .github/f; git commit -qm c'
protected "non-ASCII name under .github" 'echo p > ".github/é.yml"; git add -A; git commit -qm c'
protected "double quote in the name" 'mkname ".github/a\"b.yml"; git add -A; git commit -qm c'
protected "tab in the name" 'mkname "$(printf ".github/a\tb.yml")"; git add -A; git commit -qm c'
protected "newline in the name" 'mkname "$(printf ".github/a\nb.yml")"; git add -A; git commit -qm c'
protected "backslash in the name" 'mkname "scripts/agent-build\\x.sh"; git add -A; git commit -qm c'
protected "root CODEOWNERS" 'mkname CODEOWNERS; git add -A; git commit -qm c'
protected "in-test-image script" 'mkdir -p scripts; echo p >> scripts/in-test-image.sh; git add -A; git commit -qm c'
protected "free-disk script" 'echo p >> scripts/ci-free-disk.sh; git add -A; git commit -qm c'
protected "test image folder" 'mkname ci/test-image/Dockerfile; git add -A; git commit -qm c'
protected "added then removed" 'echo p > .github/tmp.yml; git add -A; git commit -qm a; git rm -q .github/tmp.yml; git commit -qm b'

# letter case: the check lowercases each path, so a case variant of a protected path is refused.
# This disk may ignore letter case, so the variants go straight into the index, never onto disk.
git config core.ignorecase false
in_index() { # path: add a one-line file under exactly that name, no working-tree file
  git update-index --add --cacheinfo "100644,$(echo p | git hash-object -w --stdin),$1"
}
protected_idx() { # label path
  protected "$1" "in_index '$2'; git commit -qm c"
}
protected_idx "upper-case .GitHub" '.GitHub/x'
protected_idx "upper-case Scripts agent-build" 'Scripts/agent-build-x.sh'
protected_idx "upper-case CI/agent-build" 'CI/agent-build/x'
protected_idx "review prompt path" 'ci/agent-review/prompt.md'
protected_idx "review script" 'scripts/agent-review-gate.sh'
protected_idx "review test" 'scripts/Test-Agent-Review.sh'
protected_idx ".claude settings" '.claude/settings.json'
protected_idx "upper-case .CLAUDE" '.CLAUDE/x'
protected_idx "the guard's own tests" 'scripts/test-agent-build-x.sh'
protected_idx "the red-first script (#1395)" 'scripts/red-first.py'
protected_idx "the red-first runner (#1395)" 'scripts/red-first-run.sh'
protected_idx "the GitHub autopilot" 'scripts/agent-autopilot.sh'
protected_idx "the GitHub autopilot test" 'scripts/test-agent-autopilot.sh'
protected_idx "upper-case red-first script (#1395)" 'Scripts/Red-First.py'
protected_idx "upper-case red-first runner (#1395)" 'Scripts/Red-First-Run.sh'
protected_idx "mixed-case Codeowners" 'Codeowners'
protected_idx "docs/CODEOWNERS" 'docs/CODEOWNERS'
protected_idx "lower-case .github (no regression)" '.github/x'
# Claude Code instruction and config files (#1531): a later run without --bare would load any of them
# (AGENTS.md too, when no CLAUDE.md sits beside it), so each is refused at the root and at any depth,
# in any letter case.
for name in CLAUDE.md CLAUDE.local.md AGENTS.md .mcp.json; do
  protected_idx "$name at the root (#1531)" "$name"
  protected_idx "$name in a subfolder (#1531)" "crates/core/$name"
  protected_idx "$name deep in a subfolder (#1531)" "a/b/c/d/$name"
done
protected_idx "lower-case claude.md (#1531)" 'claude.md'
protected_idx "mixed-case Claude.Md (#1531)" 'docs/Claude.Md'
protected_idx "upper-case CLAUDE.LOCAL.MD (#1531)" 'CLAUDE.LOCAL.MD'
protected_idx "mixed-case .MCP.json (#1531)" 'ui/.MCP.json'
protected_idx "upper-case .MCP.JSON (#1531)" '.MCP.JSON'
protected_idx "mixed-case Agents.md (#1531)" 'crates/x/Agents.md'
protected_idx "lower-case agents.md (#1531)" 'agents.md'
# a nested .claude folder: Claude Code finds skills in .claude/skills of the folders it works in
protected_idx "nested .claude skill (#1531)" 'crates/core/.claude/skills/x/SKILL.md'
protected_idx "nested .claude settings (#1531)" 'ui/.Claude/settings.json'
protected_idx "a file named .claude in a subfolder (#1531)" 'docs/.claude'
# a symlink under the name is a path like any other: refused by the name, whatever it points at
protected "symlink named CLAUDE.md (#1531)" 'ln -s AGENTS.md CLAUDE.md; git add -A; git commit -qm c'
protected "symlink named .mcp.json in a subfolder (#1531)" 'mkdir -p sub; ln -s ../f sub/.mcp.json; git add -A; git commit -qm c'
# renamed into the name, or added then removed: still refused
protected "rename into CLAUDE.md (#1531)" 'mkdir -p d; git mv f d/CLAUDE.md; git commit -qm c'
protected "CLAUDE.local.md added then removed (#1531)" 'echo p > CLAUDE.local.md; git add -A; git commit -qm a; git rm -q CLAUDE.local.md; git commit -qm b'
# a name that only contains one of them still passes: Claude Code loads none of these
lookalike() { # path
  git checkout -q -B agent/7-555 "$START"
  in_index "$1"; git commit -qm c
  rm -f "$base/a.bundle"; git bundle create "$base/a.bundle" "$START..agent/7-555" 2>/dev/null
  git checkout -q -f "$BASE"; git branch -q -D agent/7-555
  check || fail "$1 refused: $(cat "$base/out")"
}
for p in claude.md.txt docs/claude.md.txt CLAUDE.md.bak docs/myCLAUDE.md notCLAUDE.local.md \
  docs/claude-md-notes.md x.mcp.json .mcp.json.example docs/mcp.json CLAUDE.mdx docs/.claude-notes.md \
  docs/my.claude/x docs/agents.md.txt docs/myAGENTS.md CONVENTIONS.md docs/AGENTS.md.bak; do
  lookalike "$p"
done
# a protected name with a carriage return is refused, and the log line carries no CR byte
git checkout -q -B agent/7-555 "$START"
in_index "$(printf '.github/a\rb')"; git commit -qm c
rm -f "$base/a.bundle"; git bundle create "$base/a.bundle" "$START..agent/7-555" 2>/dev/null
git checkout -q -f "$BASE"; git branch -q -D agent/7-555
if check; then fail "protected name with CR accepted"; fi
grep -q 'protected' "$base/out" || fail "CR name: no protected-path reason"
if grep -q "$(printf '\r')" "$base/out"; then fail "a CR byte reached the refusal output"; fi
# non-ASCII names are refused whole (the disk folds long s and the Kelvin sign onto ASCII letters)
nonascii_idx() { # label printf-escaped-path
  git checkout -q -B agent/7-555 "$START"
  in_index "$(printf "$2")"; git commit -qm c
  rm -f "$base/a.bundle"; git bundle create "$base/a.bundle" "$START..agent/7-555" 2>/dev/null
  git checkout -q -f "$BASE"; git branch -q -D agent/7-555
  if check; then fail "$1 accepted"; fi
  grep -q 'outside plain ASCII' "$base/out" || fail "$1: no ASCII reason"
}
nonascii_idx "long s in scripts" '\305\277cripts/agent-build-check.sh'
nonascii_idx "Kelvin sign in ci-free-disK" 'scripts/ci-free-dis\342\204\252.sh'
nonascii_idx "harmless accent" 'docs/caf\303\251.md'
# a path that only contains the word still passes
git checkout -q -B agent/7-555 "$START"
in_index 'docs/github-notes.md'; git commit -qm c
rm -f "$base/a.bundle"; git bundle create "$base/a.bundle" "$START..agent/7-555" 2>/dev/null
git checkout -q -f "$BASE"; git branch -q -D agent/7-555
check || fail "docs/github-notes.md refused: $(cat "$base/out")"

# the agent-precheck commit status (#1416): failure plus the hits for a body without the sections,
# success for a clean body, failure when the precheck itself errors; never a blocked push
cat > "$base/summary-clean.md" <<'MD'
Did the thing.

## How it was tested
```
scripts/test-x.sh
PASS: all 3 cases
```

Smoke test: ran it by hand.

## Self-check
Done.

## Not done
Nothing.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
MD
printf '#!/usr/bin/env bash\necho boom >&2\nexit 2\n' > "$base/bin/precheck-error"; chmod +x "$base/bin/precheck-error"
printf '#!/usr/bin/env bash\necho "check 7: head does not merge cleanly into base: CONFLICT (content)"\nexit 1\n' > "$base/bin/precheck-blocking"; chmod +x "$base/bin/precheck-blocking"
make_bundle agent/7-555 ok
# a body without the sections: prose and proof format only, so warnings (owner, 2026-12-18): the
# status is success, and the warnings are listed in the usage comment
reset_origin; : > "$base/gh.log"; : > "$base/comments.log"
publish || fail "a precheck with warnings failed the publish: $(cat "$base/out")"
grep -qF '[api] [repos/o/r/statuses/' "$base/gh.log" || fail "no commit status was recorded"
grep -qF '[context=agent-precheck]' "$base/gh.log" || fail "the status is not named agent-precheck"
grep -qF '[state=success]' "$base/gh.log" || fail "warnings only did not record success"
grep -qF 'warnings, not blocking' "$base/gh.log" || fail "the status does not say the hits are warnings"
grep -qF 'check 4:' "$base/comments.log" || fail "the warnings are not in the usage comment"
grep -q '\[pr\] \[create\]' "$base/gh.log" || fail "a precheck with warnings blocked the PR"
# a blocking hit (check 3, 6 or 7): failure, the hits in the comment, the PR still opened
reset_origin; : > "$base/gh.log"; : > "$base/comments.log"
PRECHECK="$base/bin/precheck-blocking" publish || fail "a failed precheck failed the publish: $(cat "$base/out")"
grep -qF '[state=failure]' "$base/gh.log" || fail "a blocking hit did not record a failure"
grep -qF 'check 7:' "$base/comments.log" || fail "the blocking hits are not in the usage comment"
grep -q '\[pr\] \[create\]' "$base/gh.log" || fail "a failed precheck blocked the PR"
reset_origin; : > "$base/gh.log"
SUMMARY_FILE="$base/summary-clean.md" publish || fail "a clean publish failed: $(cat "$base/out")"
grep -qF '[state=success]' "$base/gh.log" || fail "a clean body did not record success: $(cat "$base/comments.log" | tail -n 8)"
grep -qF '[state=failure]' "$base/gh.log" && fail "a clean body also recorded a failure" || true
reset_origin; : > "$base/gh.log"
SUMMARY_FILE="$base/summary-clean.md" PRECHECK="$base/bin/precheck-error" publish || fail "an erroring precheck failed the publish"
grep -qF '[state=failure]' "$base/gh.log" || fail "an erroring precheck did not record a failure"
grep -qF '[state=success]' "$base/gh.log" && fail "an erroring precheck recorded success" || true
# a status call that GitHub refuses (for example no statuses permission): the run is not failed by
# it, the PR is still opened and the usage comment says the status was not recorded
reset_origin; : > "$base/gh.log"; : > "$base/comments.log"
STUB_FAIL_API=1 SUMMARY_FILE="$base/summary-clean.md" publish || fail "a refused status call failed the publish: $(cat "$base/out")"
grep -q '\[pr\] \[create\]' "$base/gh.log" || fail "a refused status call blocked the PR"
grep -qF 'agent-precheck status could not be recorded' "$base/comments.log" || fail "the usage comment does not say the status was not recorded"

# attribution (#1399): the PR body footer names the model on every run, under the Claude Code line
make_bundle agent/7-555 ok
reset_origin; : > "$base/gh.log"; : > "$base/prbody.log"
publish || fail "anthropic publish failed: $(cat "$base/out")"
tail -n 2 "$base/prbody.log" | head -n 1 | grep -qxF '🤖 Generated with [Claude Code](https://claude.com/claude-code)' || fail "the footer line is not second to last in the PR body"
tail -n 1 "$base/prbody.log" | grep -qxF 'Model: claude-sonnet-5-5 via Anthropic' || fail "the PR body does not end with the model line: $(tail -n 3 "$base/prbody.log")"
# a model line the agent wrote itself is dropped, so the line appears once
printf 'Model: made up via nowhere\n' >> "$base/summary.md"
reset_origin; : > "$base/prbody.log"
publish || fail "publish with an agent-written model line failed"
grep -q 'made up' "$base/prbody.log" && fail "an agent-written Model line reached the PR body" || true
[ "$(grep -c '^Model: ' "$base/prbody.log")" -eq 1 ] || fail "the PR body has not exactly one Model line"
# a non-Anthropic run: the Model trailer passes, the footer names the slug and no Anthropic address is shown
DSM=deepseek/deepseek-v4.1-flash-1214
NAMED=agent-build@camerata.invalid
AEMAIL=$NAMED CEMAIL=$NAMED TRAILER="Model: $DSM via OpenRouter" make_bundle agent/7-555 ok2
reset_origin; : > "$base/gh.log"; : > "$base/prbody.log"
MODEL_ID="$DSM" PROV=openrouter publish || fail "an openrouter run with the Model trailer was refused: $(cat "$base/out")"
tail -n 1 "$base/prbody.log" | grep -qxF "Model: $DSM via OpenRouter" || fail "the openrouter PR body does not end with its model line"
grep -q 'noreply@anthropic.com' "$base/prbody.log" && fail "an Anthropic address reached an openrouter PR body" || true
# a non-Anthropic run whose commit carries the Anthropic address is refused: no push, no PR, still a comment
make_bundle agent/7-555 ok3
reset_origin; : > "$base/gh.log"
MODEL_ID="$DSM" PROV=openrouter publish && fail "an Anthropic address on an openrouter run was published"
if grep -q '\[pr\] \[create\]' "$base/gh.log"; then fail "a PR was opened for an Anthropic address on an openrouter run"; fi
[ -z "$(git -C "$base/origin.git" for-each-ref 'refs/heads/agent')" ] || fail "that bundle was pushed"
grep -q '\[issue\] \[comment\]' "$base/gh.log" || fail "no usage comment for the refused trailer"
# a non-Anthropic run whose author or committer address is not the named one is refused at publish
# (#1399 ruling 6): any other address, and an anthropic.com address, on either side
refused_address() { # <label> <author email> <committer email>
  AEMAIL="$2" CEMAIL="$3" TRAILER="Model: $DSM via OpenRouter" make_bundle agent/7-555 addr
  reset_origin; : > "$base/gh.log"
  MODEL_ID="$DSM" PROV=openrouter publish && fail "$1: published"
  if grep -q '\[pr\] \[create\]' "$base/gh.log"; then fail "$1: a PR was opened"; fi
  [ -z "$(git -C "$base/origin.git" for-each-ref 'refs/heads/agent')" ] || fail "$1: the bundle was pushed"
}
refused_address "another author address" someone@example.test $NAMED
refused_address "another committer address" $NAMED someone@example.test
refused_address "an Anthropic author address" noreply@anthropic.com $NAMED
refused_address "an Anthropic committer address" $NAMED noreply@anthropic.com
# a Co-Authored-By line with any address above the right Model line on a non-Anthropic run is refused
# at publish (#1431 ruling 2): no push, no PR, still a usage comment
AEMAIL=$NAMED CEMAIL=$NAMED TRAILER="$(printf 'Co-Authored-By: Someone <someone@example.test>\nModel: %s via OpenRouter' "$DSM")" make_bundle agent/7-555 coauth
reset_origin; : > "$base/gh.log"
MODEL_ID="$DSM" PROV=openrouter publish && fail "a Co-Authored-By line on an openrouter run was published"
if grep -q '\[pr\] \[create\]' "$base/gh.log"; then fail "a PR was opened for a Co-Authored-By line on an openrouter run"; fi
[ -z "$(git -C "$base/origin.git" for-each-ref 'refs/heads/agent')" ] || fail "that Co-Authored-By bundle was pushed"
grep -q '\[issue\] \[comment\]' "$base/gh.log" || fail "no usage comment for the refused Co-Authored-By line"
# a model id that cannot become a trailer: nothing is published
TRAILER="Model: bad id via OpenRouter" make_bundle agent/7-555 ok4
reset_origin; : > "$base/gh.log"
MODEL_ID='deepseek/a b' PROV=openrouter publish && fail "a bad model id was published"
if grep -q '\[pr\] \[create\]' "$base/gh.log"; then fail "a PR was opened for a bad model id"; fi
grep -q '\[issue\] \[comment\]' "$base/gh.log" || fail "no usage comment for a bad model id"
: > "$base/prbody.log"

# One PR per story (owner, 2026-12-18). A fix round is a build whose base is this issue's own agent
# branch with exactly one open PR on it, opened by the Actions bot from this repository, whose base is
# not an agent branch. It pushes onto that branch as a fast-forward and comments on that PR; it never
# opens a second PR. Anything else is a first round.
FIX=agent/7-444
# pulls_answer <login> <head repo> <pr base> [head ref]: one open PR on FIX, written to pulls.json
pulls_answer() {
  printf '[{"number":42,"state":"open","user":{"login":"%s"},"head":{"ref":"%s","repo":{"full_name":"%s"}},"base":{"ref":"%s"},"body":"EXISTING PR BODY\\n\\nRefs #7."}]\n' \
    "$1" "${4:-$FIX}" "$2" "$3" > "$base/pulls.json"
}
printf '#!/usr/bin/env bash\ncat "$3" > "%s/precheck-body.txt"\necho "$1" > "%s/precheck-base.txt"\nexit 0\n' "$base" "$base" > "$base/bin/precheck-copy"; chmod +x "$base/bin/precheck-copy"
fix_setup() { # FIX on origin is one commit past START; the bundle is one more commit on top of it
  reset_origin
  git checkout -q -B fixbase "$START"; echo first >> f; git commit -q -am "first round" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
  git push -q origin "fixbase:refs/heads/$FIX"
  git checkout -q "$BASE"; git branch -q -D fixbase; git fetch -q --prune origin
  FIX_START="$(git rev-parse "origin/$FIX")"
  FEAT_SAVE="$START"; START="$FIX_START"; make_bundle agent/7-555 "fix round"; START="$FEAT_SAVE"
  FIX_TIP="$(git bundle list-heads "$base/a.bundle" | awk '{print $1}')"
  : > "$base/gh.log"; : > "$base/comments.log"; : > "$base/prcomment.log"; : > "$base/prbody.log"; rm -f "$base/precheck-body.txt"
}
fix_publish() { BASE="$FIX" START_SHA="${1-$FIX_START}" STUB_PULLS_FILE="$base/pulls.json" PRECHECK="$base/bin/precheck-copy" publish; }
origin_ref() { git -C "$base/origin.git" rev-parse --verify --quiet "refs/heads/$1" || echo none; }

# (a) a fix round onto the existing bot PR: one fast-forward push onto FIX, no new PR, a comment on PR
# 42, CI (light) and Script tests on FIX, Red first on feat with pr=42 and the new head
fix_setup; pulls_answer 'github-actions[bot]' o/r "$BASE"
fix_publish || fail "fix round: publish failed: $(cat "$base/out")"
[ "$(origin_ref "$FIX")" = "$FIX_TIP" ] || fail "fix round: $FIX was not moved to the new tip"
[ "$(origin_ref agent/7-555)" = none ] || fail "fix round: a new branch agent/7-555 was pushed"
grep -q '\[pr\] \[create\]' "$base/gh.log" && fail "fix round: a second PR was opened"
grep -qF "[api] [repos/o/r/pulls?head=o:$FIX&state=open]" "$base/gh.log" || fail "fix round: the open PR on $FIX was not looked up: $(grep api "$base/gh.log")"
grep -qF '[pr] [comment] [42] [--repo] [o/r] [--body-file]' "$base/gh.log" || fail "fix round: no comment on the existing PR"
grep -qF "$FIX_TIP" "$base/prcomment.log" || fail "fix round: the PR comment does not name the new head"
grep -qF 'run 555' "$base/prcomment.log" || fail "fix round: the PR comment does not name the run"
grep -qF "[workflow] [run] [ci.yml] [--repo] [o/r] [--ref] [$FIX] [-f] [scope=light]" "$base/gh.log" || fail "fix round: ci.yml light was not dispatched on $FIX"
grep -qF "[workflow] [run] [script-tests.yml] [--repo] [o/r] [--ref] [$FIX]" "$base/gh.log" || fail "fix round: script-tests.yml was not dispatched on $FIX"
grep -qF "[workflow] [run] [red-first.yml] [--repo] [o/r] [--ref] [feat/audit-report-export] [-f] [pr=42] [-f] [head=$FIX_TIP]" "$base/gh.log" || fail "fix round: red-first.yml was not dispatched with pr=42 and the new head"
[ "$(grep -c 'workflow\] \[run' "$base/gh.log")" -eq 3 ] || fail "fix round: expected exactly three dispatches"
grep -qF '[ui-checks.yml]' "$base/gh.log" && fail "fix round: ui-checks.yml was dispatched"
grep -qF "[api] [repos/o/r/statuses/$FIX_TIP]" "$base/gh.log" || fail "fix round: no agent-precheck status on the new tip"
grep -qF 'EXISTING PR BODY' "$base/precheck-body.txt" || fail "fix round: the precheck did not read the existing PR's body"
# the whole PR is checked: this round's summary follows the existing body, and the base is the PR's own
grep -qF 'Built by the agent-build workflow, run 555' "$base/precheck-body.txt" || fail "fix round: the precheck body lacks this round's summary"
[ "$(cat "$base/precheck-base.txt")" = "origin/$BASE" ] || fail "fix round: the precheck base is $(cat "$base/precheck-base.txt"), not the PR's base origin/$BASE"
grep -q '\[issue\] \[comment\] \[7\]' "$base/gh.log" || fail "fix round: no usage comment"
grep -qF 'pull request 42' "$base/comments.log" || fail "fix round: the usage comment does not name the existing PR"

# (a2) a story from before one PR per story: the open PR on FIX is the newest link of a chain, its base
# an earlier round of the same story (agent/7-333). The round still updates that PR: a fast-forward
# onto FIX, no new PR, a comment on PR 42, the precheck against the PR's own base, Red first on feat.
fix_setup; git push -q origin "$START:refs/heads/agent/7-333"; git fetch -q origin
pulls_answer 'github-actions[bot]' o/r agent/7-333
fix_publish || fail "chained fix round: publish failed: $(cat "$base/out")"
[ "$(origin_ref "$FIX")" = "$FIX_TIP" ] || fail "chained fix round: $FIX was not moved to the new tip"
[ "$(origin_ref agent/7-555)" = none ] || fail "chained fix round: a new branch agent/7-555 was pushed"
grep -q '\[pr\] \[create\]' "$base/gh.log" && fail "chained fix round: a second PR was opened"
grep -qF '[pr] [comment] [42] [--repo] [o/r] [--body-file]' "$base/gh.log" || fail "chained fix round: no comment on the existing PR"
[ "$(cat "$base/precheck-base.txt")" = "origin/agent/7-333" ] || fail "chained fix round: the precheck base is $(cat "$base/precheck-base.txt"), not the PR's base origin/agent/7-333"
grep -qF "[workflow] [run] [red-first.yml] [--repo] [o/r] [--ref] [feat/audit-report-export] [-f] [pr=42] [-f] [head=$FIX_TIP]" "$base/gh.log" || fail "chained fix round: red-first.yml was not dispatched on feat for PR 42"
reset_origin

# (b) FIX moved since the build started: the fast-forward push is rejected, nothing else is pushed,
# no PR, no comment on the PR, no dispatch, a note, a red run. Once with a stale clone (the push is the
# only guard) and once with the move fetched.
for fetched in no yes; do
  fix_setup; pulls_answer 'github-actions[bot]' o/r "$BASE"
  git checkout -q -B mover "$FIX_START"; echo moved >> f; git commit -q -am "someone else"; git push -q origin "mover:refs/heads/$FIX"
  MOVED="$(git rev-parse mover)"; git checkout -q "$BASE"; git branch -q -D mover
  [ "$fetched" = no ] || git fetch -q origin
  fix_publish && fail "moved base ($fetched fetched): publish ended green"
  [ "$(origin_ref "$FIX")" = "$MOVED" ] || fail "moved base ($fetched fetched): $FIX was changed"
  [ "$(origin_ref agent/7-555)" = none ] || fail "moved base ($fetched fetched): a new branch was pushed"
  grep -q '\[pr\] \[create\]' "$base/gh.log" && fail "moved base ($fetched fetched): a PR was opened"
  grep -q '\[pr\] \[comment\]' "$base/gh.log" && fail "moved base ($fetched fetched): the PR was commented"
  grep -q '\[workflow\] \[run\]' "$base/gh.log" && fail "moved base ($fetched fetched): a workflow was dispatched"
  grep -qF 'moved' "$base/comments.log" || fail "moved base ($fetched fetched): the note does not say the branch moved"
done

# (c) the PR lookup cannot be read (refused or not a list): stop, nothing pushed or opened, a note
for how in refused object; do
  fix_setup
  if [ "$how" = refused ]; then
    BASE="$FIX" START_SHA="$FIX_START" STUB_FAIL_PULLS=1 PRECHECK="$base/bin/precheck-copy" publish && fail "unreadable lookup ($how): publish ended green"
  else
    echo '{"message":"Not Found"}' > "$base/pulls.json"
    fix_publish && fail "unreadable lookup ($how): publish ended green"
  fi
  [ "$(origin_ref "$FIX")" = "$FIX_START" ] || fail "unreadable lookup ($how): $FIX was changed"
  [ "$(origin_ref agent/7-555)" = none ] || fail "unreadable lookup ($how): a new branch was pushed"
  grep -q '\[pr\] \[create\]' "$base/gh.log" && fail "unreadable lookup ($how): a PR was opened"
  grep -q '\[workflow\] \[run\]' "$base/gh.log" && fail "unreadable lookup ($how): a workflow was dispatched"
  grep -q '\[issue\] \[comment\]' "$base/gh.log" || fail "unreadable lookup ($how): no usage comment"
  grep -qF 'could not be read' "$base/comments.log" || fail "unreadable lookup ($how): the note does not say the lookup failed"
done

# (d) no open PR on FIX (a readable empty answer): a first round with a new branch and a new PR; the
# note says why
fix_setup; echo '[]' > "$base/pulls.json"
fix_publish || fail "no open PR: publish failed: $(cat "$base/out")"
[ "$(origin_ref "$FIX")" = "$FIX_START" ] || fail "no open PR: $FIX was changed"
[ "$(origin_ref agent/7-555)" = "$FIX_TIP" ] || fail "no open PR: the new branch was not pushed"
grep -qF "[pr] [create] [--repo] [o/r] [--draft] [--base] [$FIX] [--head] [agent/7-555]" "$base/gh.log" || fail "no open PR: no new draft PR"
grep -q '\[pr\] \[comment\]' "$base/gh.log" && fail "no open PR: a PR was commented"
grep -qF "No open pull request on $FIX" "$base/comments.log" || fail "no open PR: the note does not say why a new PR was opened"

# (e) never pushed onto: a PR on FIX by someone other than the bot, from a fork, on an agent base or
# on another head; two open PRs; a base that belongs to another issue (no lookup at all)
not_fix() { # <label>: a first round, FIX untouched, a new PR
  fix_publish || fail "$1: publish failed: $(cat "$base/out")"
  [ "$(origin_ref "$FIX")" = "$FIX_START" ] || fail "$1: $FIX was pushed onto"
  [ "$(origin_ref agent/7-555)" = "$FIX_TIP" ] || fail "$1: the new branch was not pushed"
  grep -q '\[pr\] \[create\]' "$base/gh.log" || fail "$1: no new PR"
  grep -q '\[pr\] \[comment\]' "$base/gh.log" && fail "$1: a PR was commented"
  grep -qF 'not a fix round' "$base/comments.log" || fail "$1: the note does not say why"
}
fix_setup; pulls_answer zernst3 o/r "$BASE"; not_fix "a PR by the owner, not the bot"
fix_setup; pulls_answer someone o/r "$BASE"; not_fix "a PR by a stranger"
fix_setup; pulls_answer 'github-actions[bot]' evil/r "$BASE"; not_fix "a PR from a fork"
fix_setup; pulls_answer 'github-actions[bot]' o/r agent/8-333; not_fix "a PR whose base is another story's agent branch"
fix_setup; pulls_answer 'github-actions[bot]' o/r agent/7-333/x; not_fix "a PR whose base is not a plain agent branch name"
fix_setup; pulls_answer 'github-actions[bot]' o/r "$FIX"; not_fix "a PR whose base is its own head"
fix_setup; pulls_answer 'github-actions[bot]' o/r agent/70-333; not_fix "a PR whose base is a prefix-near story's branch"
fix_setup; pulls_answer 'github-actions[bot]' o/r agent/7-abc; not_fix "a PR whose base has a non-numeric round"
fix_setup; pulls_answer 'github-actions[bot]' o/r "$BASE" agent/7-999; not_fix "a PR whose head is another branch"
fix_setup; pulls_answer 'github-actions[bot]' o/r "$BASE"
sed 's/^\[\(.*\)\]$/[\1,\1]/' "$base/pulls.json" > "$base/pulls2.json"; mv "$base/pulls2.json" "$base/pulls.json"
not_fix "two open PRs on the branch"
for other in agent/8-444 agent/77-444 agent/7-444/x; do
  reset_origin; git push -q origin "$START:refs/heads/$other"; git fetch -q --prune origin
  make_bundle agent/7-555 other; : > "$base/gh.log"; : > "$base/prcomment.log"
  pulls_answer 'github-actions[bot]' o/r "$BASE" "$other"
  BASE="$other" STUB_PULLS_FILE="$base/pulls.json" publish || fail "base $other: publish failed: $(cat "$base/out")"
  grep -q 'pulls?' "$base/gh.log" && fail "base $other: an open PR was looked up for another issue's branch"
  [ "$(origin_ref "$other")" = "$START" ] || fail "base $other: it was pushed onto"
  grep -q '\[pr\] \[create\]' "$base/gh.log" || fail "base $other: no new PR"
  grep -q '\[pr\] \[comment\]' "$base/gh.log" && fail "base $other: a PR was commented"
done
reset_origin; : > "$base/prbody.log"

# failure paths still comment, and the run ends red
make_bundle agent/7-555 ok
reset_origin; : > "$base/gh.log"
STUB_FAIL_PR=1 publish && fail "failed PR creation ended green"
grep -q '\[issue\] \[comment\]' "$base/gh.log" || fail "no comment after PR creation failed"
tail -n 20 "$base/comments.log" | grep -q 'could not be opened' || fail "PR failure not named in the comment"
# a failed dispatch of any one workflow warns, is named in the comment, does not fail the run and
# does not stop the other three
for bad in ci.yml script-tests.yml red-first.yml; do
  reset_origin; : > "$base/gh.log"
  STUB_FAIL_DISPATCH="$bad" publish || fail "a failed $bad dispatch failed the publish: $(cat "$base/out")"
  grep -qF "::warning::$bad could not be started" "$base/out" || fail "no warning for a failed $bad dispatch"
  tail -n 20 "$base/comments.log" | grep -qF "$bad could not be started" || fail "failed $bad dispatch not named in the comment"
  want_runs=3   # CI, Script tests and Red first
  [ "$bad" != ci.yml ] || want_runs=4   # the light dispatch and then the full fallback, both failing
  [ "$(grep -c 'workflow\] \[run' "$base/gh.log")" -eq "$want_runs" ] || fail "a failed $bad dispatch stopped the others"
done
# #1448: a base whose ci.yml has no scope input refuses the light dispatch; the full suite is
# dispatched instead and the step summary and the comment say so
reset_origin; : > "$base/gh.log"; : > "$base/summary.md"
GITHUB_STEP_SUMMARY="$base/summary.md" STUB_REFUSE_LIGHT=1 publish || fail "a refused light dispatch failed the publish: $(cat "$base/out")"
grep -qF "[workflow] [run] [ci.yml] [--repo] [o/r] [--ref] [agent/7-555] [-f] [scope=light]" "$base/gh.log" || fail "the light dispatch was not tried first"
grep -qF "[workflow] [run] [ci.yml] [--repo] [o/r] [--ref] [agent/7-555]" "$base/gh.log" || fail "no ci.yml dispatch at all"
[ "$(grep -c 'workflow\] \[run\] \[ci.yml\]' "$base/gh.log")" -eq 2 ] || fail "expected the light try and one full fallback for ci.yml"
[ "$(grep 'workflow\] \[run\] \[ci.yml\]' "$base/gh.log" | tail -n 1 | grep -c 'scope=')" -eq 0 ] || fail "the fallback dispatch still carried a scope input"
[ "$(grep -c 'workflow\] \[run' "$base/gh.log")" -eq 4 ] || fail "expected four dispatches with the fallback (two for ci.yml, then Script tests and Red first)"
grep -qi 'full suite' "$base/summary.md" || fail "the step summary does not say the full suite was dispatched: $(cat "$base/summary.md")"
grep -qF "::warning::" "$base/out" && fail "a fallback that worked must not warn: $(cat "$base/out")"
tail -n 20 "$base/comments.log" | grep -qi 'full suite' || fail "the comment does not say the full suite was dispatched"
# no dispatch when the PR was not opened
reset_origin; : > "$base/gh.log"
STUB_FAIL_PR=1 publish || true
if grep -q '\[workflow\] \[run\]' "$base/gh.log"; then fail "CI dispatched without a PR"; fi
# a push that is rejected (the branch exists on origin with other history)
reset_origin
git checkout -q -B agent/7-555 "$START"; echo other >> f; git commit -q -am other; git push -q origin agent/7-555; git checkout -q "$BASE"; git branch -q -D agent/7-555
: > "$base/gh.log"
publish && fail "rejected push ended green"
grep -q '\[issue\] \[comment\]' "$base/gh.log" || fail "no comment after push rejected"
if grep -q '\[pr\] \[create\]' "$base/gh.log"; then fail "PR opened after a rejected push"; fi
reset_origin
# agent exit code: nonzero fails the run after the PR and the comment, and names the code
: > "$base/gh.log"
AGENT_EXIT=124 publish && fail "agent timeout ended green"
grep -q '\[issue\] \[comment\]' "$base/gh.log" || fail "no comment after agent failure"
tail -n 20 "$base/comments.log" | grep -q 'exit code 124' || fail "exit code not in the comment"
grep -q '\[pr\] \[create\]' "$base/gh.log" || fail "work was dropped after agent failure"
cat "$base/gh.log" > /dev/null
# no bundle, no result (agent died early): comment says so, run ends red when the agent failed
: > "$base/gh.log"
BUNDLE_SAVE="$base/a.bundle"; mv "$base/a.bundle" "$base/gone.bundle"
AGENT_EXIT=1 RESULT_JSON="$base/missing.json" publish && fail "dead agent ended green"
grep -q 'no result' "$base/comments.log" || fail "no 'no result' note in the comment"
tail -n 20 "$base/comments.log" | grep -q 'no work' || fail "no 'no work' note in the comment"
# withheld by the key scan: no push, no PR, a comment that says so, a red run
mv "$base/gone.bundle" "$base/a.bundle"; reset_origin; : > "$base/gh.log"
WITHHELD=true publish && fail "withheld run ended green"
if grep -q '\[pr\] \[create\]' "$base/gh.log"; then fail "withheld run opened a PR"; fi
[ -z "$(git -C "$base/origin.git" for-each-ref 'refs/heads/agent')" ] || fail "withheld run pushed"
tail -n 20 "$base/comments.log" | grep -q 'withheld' || fail "withheld not named in the comment"
tail -n 20 "$base/comments.log" | grep -q 'Rotate the key' || fail "found case does not say to rotate"
: > "$base/comments.log"; WITHHELD=true WITHHELD_CAUSE=unfinished publish && fail "unfinished withhold ended green"
tail -n 20 "$base/comments.log" | grep -q 'could not finish' || fail "unfinished case not named"
tail -n 20 "$base/comments.log" | grep -q 'Rotate the key\.' && fail "unfinished case says rotate flatly" || true
mv "$base/a.bundle" "$base/gone.bundle"
# the upload was blocked: say so, not "no commits"; exit code 999 reads as unknown
: > "$base/comments.log"; : > "$base/gh.log"
OUTPUT_MISSING=true AGENT_EXIT=999 RESULT_JSON="$base/missing.json" BUNDLE="$base/none.bundle" publish && fail "blocked upload ended green"
tail -n 20 "$base/comments.log" | grep -q 'not uploaded' || fail "blocked upload not named"
tail -n 20 "$base/comments.log" | grep -q 'no commits' && fail "blocked upload says no commits" || true
tail -n 20 "$base/comments.log" | grep -q 'unknown' || fail "999 not shown as unknown"
tail -n 20 "$base/comments.log" | grep -q 'exit code 999' && fail "raw 999 shown" || true
# smoke: only the usage comment, even with a bundle present
mv "$base/gone.bundle" "$base/a.bundle"; reset_origin; : > "$base/gh.log"
SMOKE=true publish || fail "smoke publish failed: $(cat "$base/out")"
if grep -q '\[workflow\] \[run\]' "$base/gh.log"; then fail "smoke dispatched CI"; fi
if grep -q '\[pr\] \[create\]' "$base/gh.log"; then fail "smoke opened a PR"; fi
[ -z "$(git -C "$base/origin.git" for-each-ref 'refs/heads/agent')" ] || fail "smoke pushed a branch"
grep -q '\[issue\] \[comment\]' "$base/gh.log" || fail "smoke posted no comment"

# an empty change: the agent's tip has the same tree as the commit it started from. Nothing is pushed,
# no PR is opened, no workflow is dispatched; the run ends green like the "no commits" case and the
# usage comment says so in plain words. A mode-only change and a one-line change still publish.
make_change_bundle() { # <ref> <commands run on a branch at START>: one commit, bundled
  git checkout -q -B "$1" "$START"
  eval "$2"
  git add -A; git commit -q --allow-empty -m "agent change" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
  rm -f "$base/a.bundle"
  git bundle create "$base/a.bundle" "$START..$1" 2>/dev/null
  git checkout -q -f "$BASE"; git branch -q -D "$1"
}
expect_nothing_published() { # <label>
  if ! publish; then fail "$1: publish failed: $(cat "$base/out")"; fi
  [ -z "$(git -C "$base/origin.git" for-each-ref 'refs/heads/agent')" ] || fail "$1: a branch was pushed"
  grep -q '\[pr\] \[create\]' "$base/gh.log" && fail "$1: a PR was opened"
  grep -q '\[workflow\] \[run\]' "$base/gh.log" && fail "$1: a workflow was dispatched"
  grep -q '\[issue\] \[comment\] \[7\]' "$base/gh.log" || fail "$1: no usage comment"
  tail -n 20 "$base/comments.log" | grep -qF 'no file changes' || fail "$1: the comment does not say there were no file changes"
  tail -n 20 "$base/comments.log" | grep -qF 'nothing was published' || fail "$1: the comment does not say nothing was published"
}
make_change_bundle agent/7-555 'true'
reset_origin; : > "$base/gh.log"; : > "$base/comments.log"
expect_nothing_published "an empty commit"
# an add that is reverted in a second commit leaves no net change either
git checkout -q -B agent/7-555 "$START"; echo tmp > added.txt; git add -A; git commit -q -m one -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
git rm -q added.txt; git commit -q -m two -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
rm -f "$base/a.bundle"; git bundle create "$base/a.bundle" "$START..agent/7-555" 2>/dev/null; git checkout -q -f "$BASE"; git branch -q -D agent/7-555
reset_origin; : > "$base/gh.log"; : > "$base/comments.log"
expect_nothing_published "an add and its revert"
# a mode-only change publishes
make_change_bundle agent/7-555 'chmod +x f'
reset_origin; : > "$base/gh.log"; : > "$base/comments.log"
publish || fail "a mode-only change: publish failed: $(cat "$base/out")"
[ "$(origin_ref agent/7-555)" != none ] || fail "a mode-only change was not pushed"
grep -q '\[pr\] \[create\]' "$base/gh.log" || fail "a mode-only change opened no PR"
# a one-line change publishes
make_change_bundle agent/7-555 'echo one-line >> f'
reset_origin; : > "$base/gh.log"; : > "$base/comments.log"
publish || fail "a one-line change: publish failed: $(cat "$base/out")"
[ "$(origin_ref agent/7-555)" != none ] || fail "a one-line change was not pushed"
grep -q '\[pr\] \[create\]' "$base/gh.log" || fail "a one-line change opened no PR"
grep -qF 'no file changes' "$base/comments.log" && fail "a one-line change was called empty"
# an empty fix round: FIX stays where it was, no comment on the PR, no dispatch
fix_setup; pulls_answer 'github-actions[bot]' o/r "$BASE"
git checkout -q -B agent/7-555 "$FIX_START"; git commit -q --allow-empty -m "agent change" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
rm -f "$base/a.bundle"; git bundle create "$base/a.bundle" "$FIX_START..agent/7-555" 2>/dev/null; git checkout -q -f "$BASE"; git branch -q -D agent/7-555
: > "$base/gh.log"; : > "$base/comments.log"
fix_publish || fail "an empty fix round: publish failed: $(cat "$base/out")"
[ "$(origin_ref "$FIX")" = "$FIX_START" ] || fail "an empty fix round: $FIX was moved"
[ "$(origin_ref agent/7-555)" = none ] || fail "an empty fix round: a new branch was pushed"
grep -q '\[pr\] \[create\]' "$base/gh.log" && fail "an empty fix round: a PR was opened"
grep -q '\[pr\] \[comment\]' "$base/gh.log" && fail "an empty fix round: the PR was commented"
grep -q '\[workflow\] \[run\]' "$base/gh.log" && fail "an empty fix round: a workflow was dispatched"
grep -qF 'no file changes' "$base/comments.log" || fail "an empty fix round: the comment does not say there were no file changes"
reset_origin; : > "$base/gh.log"; : > "$base/comments.log"

# The fallback of no_net_change (START_SHA empty or not a commit here: compare with origin/<BASE>). The
# real check script refuses such a START_SHA before no_net_change runs, so the fallback is defense in
# depth; it is reached here through a copy of the publish scripts whose check script only imports the
# bundle (no START_SHA rules). The real script is also shown to refuse both values and publish nothing.
mkdir -p "$base/pubcopy"
cp "$here/agent-build-publish.sh" "$here/agent-build-report.sh" "$here/agent-build-trailer.sh" "$base/pubcopy/"
cat > "$base/pubcopy/agent-build-check.sh" <<'CHK'
#!/usr/bin/env bash
set -eu
git update-ref -d refs/agent-bundle/tip 2> /dev/null || true
git fetch --quiet "$1" "refs/heads/agent/${3}-${4}:refs/agent-bundle/tip"
git rev-parse --verify --quiet "refs/agent-bundle/tip^{commit}"
CHK
cp "$base/bin/precheck-copy" "$base/pubcopy/agent-build-precheck.sh"
chmod +x "$base/pubcopy/"*.sh
publish_nocheck() { PUBLISH="$base/pubcopy/agent-build-publish.sh" publish; }
fix_publish_nocheck() { PUBLISH="$base/pubcopy/agent-build-publish.sh" fix_publish "$@"; }
BOGUS_SHA=0123456789abcdef0123456789abcdef01234567
for startval in "" "$BOGUS_SHA"; do
  lbl="START_SHA='${startval:-empty}'"
  # the real check refuses it and nothing is published
  make_change_bundle agent/7-555 'true'
  reset_origin; : > "$base/gh.log"; : > "$base/comments.log"
  if START_SHA="$startval" publish; then fail "real check, $lbl: a refused start commit ended green"; fi
  grep -qF 'refused by the publish check' "$base/comments.log" || fail "real check, $lbl: the refusal is not in the usage comment"
  [ -z "$(git -C "$base/origin.git" for-each-ref 'refs/heads/agent')" ] || fail "real check, $lbl: a branch was pushed"
  grep -q '\[pr\] \[create\]' "$base/gh.log" && fail "real check, $lbl: a PR was opened" || true
  # first round, tip equals origin/<BASE>: nothing
  reset_origin; : > "$base/gh.log"; : > "$base/comments.log"
  START_SHA="$startval" PUBLISH="$base/pubcopy/agent-build-publish.sh" expect_nothing_published "first round, $lbl, tip equals origin/$BASE"
  make_change_bundle agent/7-555 'echo real-change >> f'
  reset_origin; : > "$base/gh.log"; : > "$base/comments.log"
  START_SHA="$startval" publish_nocheck || fail "first round, $lbl, real change: publish failed: $(cat "$base/out")"
  [ "$(origin_ref agent/7-555)" != none ] || fail "first round, $lbl: a real change was withheld"
  grep -q '\[pr\] \[create\]' "$base/gh.log" || fail "first round, $lbl: a real change opened no PR"
  # fix round, where only the branch head counts and the fallback is the only comparison: an empty commit
  fix_setup; pulls_answer 'github-actions[bot]' o/r "$BASE"
  git checkout -q -B agent/7-555 "$FIX_START"; git commit -q --allow-empty -m "agent change" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
  rm -f "$base/a.bundle"; git bundle create "$base/a.bundle" "$FIX_START..agent/7-555" 2>/dev/null; git checkout -q -f "$BASE"; git branch -q -D agent/7-555
  : > "$base/gh.log"; : > "$base/comments.log"
  fix_publish_nocheck "$startval" || fail "fix round, $lbl, empty: publish failed: $(cat "$base/out")"
  [ "$(origin_ref "$FIX")" = "$FIX_START" ] || fail "fix round, $lbl, empty: $FIX was moved"
  grep -q '\[pr\] \[comment\]' "$base/gh.log" && fail "fix round, $lbl, empty: the PR was commented"
  grep -q '\[workflow\] \[run\]' "$base/gh.log" && fail "fix round, $lbl, empty: a workflow was dispatched"
  grep -qF 'no file changes' "$base/comments.log" || fail "fix round, $lbl, empty: no 'no file changes' comment"
  # fix round: a real change still publishes
  fix_setup; pulls_answer 'github-actions[bot]' o/r "$BASE"
  fix_publish_nocheck "$startval" || fail "fix round, $lbl, real change: publish failed: $(cat "$base/out")"
  [ "$(origin_ref "$FIX")" = "$FIX_TIP" ] || fail "fix round, $lbl: a real change was withheld"
  grep -qF '[pr] [comment] [42]' "$base/gh.log" || fail "fix round, $lbl: a real change was not commented"
done
reset_origin; : > "$base/gh.log"; : > "$base/comments.log"

# The empty check runs before the round is decided: an empty fix round whose open PR lookup answers
# nothing opens no "a new pull request is opened" note and makes no pull request API call.
fix_setup; echo '[]' > "$base/pulls.json"
git checkout -q -B agent/7-555 "$FIX_START"; git commit -q --allow-empty -m "agent change" -m "Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>"
rm -f "$base/a.bundle"; git bundle create "$base/a.bundle" "$FIX_START..agent/7-555" 2>/dev/null; git checkout -q -f "$BASE"; git branch -q -D agent/7-555
: > "$base/gh.log"; : > "$base/comments.log"
fix_publish || fail "empty check before the round: publish failed: $(cat "$base/out")"
grep -qF 'a new pull request is opened' "$base/comments.log" && fail "an empty change's comment says a new pull request is opened"
grep -q '\[api\] \[repos/o/r/pulls' "$base/gh.log" && fail "an empty change made a pull request lookup"
grep -qF 'nothing was published' "$base/comments.log" || fail "an empty change's comment lacks 'nothing was published'"

# The base gains the identical change during the run: a first round whose tip tree equals the tree of the
# current origin/<BASE> (though not START) publishes nothing.
git checkout -q -f -B "$BASE" "origin/$BASE"; START="$(git rev-parse "origin/$BASE")"
make_change_bundle agent/7-555 'echo same > same-change.txt'
git checkout -q -f -B "$BASE" "$START"; echo same > same-change.txt; git add -A; git commit -q -m "the base gains the same change"
git push -q origin "$BASE"; git fetch -q origin
reset_origin; : > "$base/gh.log"; : > "$base/comments.log"
expect_nothing_published "the base gained the identical change"
# the note for this match is its own: true of the base, never "the commit it started from"
tail -n 20 "$base/comments.log" | grep -qF 'same files as the current' || fail "the base match: the note does not name the current base"
tail -n 20 "$base/comments.log" | grep -qF 'the commit it started from' && fail "the base match: the note says the agent's files equal the start commit"
# a different change on top of the moved base still publishes
make_change_bundle agent/7-555 'echo other > other-change.txt'
reset_origin; : > "$base/gh.log"; : > "$base/comments.log"
publish || fail "a different change on a moved base: publish failed: $(cat "$base/out")"
[ "$(origin_ref agent/7-555)" != none ] || fail "a different change on a moved base was withheld"
# a fix round: only the branch head counts. The story's own branch gains the tip's tree during the run
# (someone pushed the same files): publish must not read that as "no file changes", it must try the
# push, be rejected and end red with the moved-branch note. This is the one case that tells the guard
# in no_net_change (a fix round never compares with origin/<BASE>) apart: without it the second
# comparison reads the moved branch, matches the tip and the run ends green with "no file changes".
reset_origin; : > "$base/gh.log"; : > "$base/comments.log"
fix_setup; pulls_answer 'github-actions[bot]' o/r "$BASE"
MOVED="$(git commit-tree "$FIX_TIP^{tree}" -p "$FIX_START" -m "someone else pushed the same files")"
git push -q origin "$MOVED:refs/heads/$FIX"; git fetch -q origin
[ "$(git rev-parse "origin/$FIX^{tree}")" = "$(git rev-parse "$FIX_TIP^{tree}")" ] || fail "a fix round whose branch gained the tip's tree: the setup is wrong"
fix_publish && fail "a fix round whose branch gained the tip's tree: publish ended green"
[ "$(origin_ref "$FIX")" = "$MOVED" ] || fail "a fix round whose branch gained the tip's tree: $FIX was changed"
grep -q '\[pr\] \[comment\]' "$base/gh.log" && fail "a fix round whose branch gained the tip's tree: the PR was commented"
grep -q '\[workflow\] \[run\]' "$base/gh.log" && fail "a fix round whose branch gained the tip's tree: a workflow was dispatched"
grep -qF 'no file changes' "$base/comments.log" && fail "a fix round whose branch gained the tip's tree was read as no file changes"
grep -qF 'moved' "$base/comments.log" || fail "a fix round whose branch gained the tip's tree: the note does not say the branch moved"
reset_origin; : > "$base/gh.log"; : > "$base/comments.log"

# merge rounds: the agent starts from feat, which later gained a protected file (.github/w.yml), and
# brings in an old PR branch that forked before that. A plain merge commit is diffed by the check
# against each parent (-m), so it lists what feat changed since the fork and is REFUSED; the prompt
# therefore says `git merge --squash`, one ordinary commit whose diff against start is only the PR's
# own change. The prompt is not executable, so both forms are run here against the real check.
git checkout -q -f -B "$BASE" "origin/$BASE"
git checkout -q -b old-pr-ok "origin/main"; echo o > old-file; git add -A; git commit -q -m "old pr"
git checkout -q -b old-pr-bad "origin/main"; mkdir -p .github; echo o > .github/x.yml; git add -A; git commit -q -m "old pr changes a protected path"
git checkout -q "$BASE"; mkdir -p .github; echo w > .github/w.yml; git add -A; git commit -q -m "feat adds a protected file"
git push -q origin "$BASE"; git fetch -q origin
START="$(git rev-parse "origin/$BASE")"
merge_round() { # <old branch> <plain|squash>
  git checkout -q -f -B agent/7-555 "$START"
  if [ "$2" = squash ]; then
    git merge --squash "$1" > /dev/null 2>&1; git commit -q -m "merge round (squash)"
  else
    git merge --no-ff -q -m "merge round (plain)" "$1" > /dev/null 2>&1
  fi
  rm -f "$base/a.bundle"; git bundle create "$base/a.bundle" "$START..agent/7-555" 2>/dev/null
  git checkout -q -f "$BASE"; git branch -q -D agent/7-555
}
merge_round old-pr-ok plain
if check; then fail "merge round: a plain merge commit was accepted (the prompt reason for --squash is gone)"; fi
grep -q 'protected' "$base/out" || fail "merge round: the plain merge was refused for another reason: $(cat "$base/out")"
merge_round old-pr-ok squash
check || fail "merge round (a): a squash merge of a clean old branch was refused: $(cat "$base/out")"
merge_round old-pr-bad squash
if check; then fail "merge round (b): a branch that changes .github was accepted"; fi
grep -q 'protected' "$base/out" || fail "merge round (b): no protected-path reason"

echo "agent-build-publish tests passed in $base"
