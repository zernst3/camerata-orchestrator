#!/usr/bin/env bash
# Shell test for agent-build-check.sh and agent-build-publish.sh. A throwaway "origin" (bare repo)
# and a clone stand in for GitHub; `gh` is stubbed and logs its calls. Covers: a good bundle
# pushes only agent/<issue>-<run> and opens a DRAFT PR, then comments; refuses a bundle that
# carries main, a feat/ branch, another agent branch name, a non fast-forward history (history
# not on top of base), a protected path, an empty bundle; and the report text. Leaves the temp
# folder.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
CHECK="$here/agent-build-check.sh"
PUBLISH="$here/agent-build-publish.sh"
REPORT="$here/agent-build-report.sh"
base="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/agent-publish-test.XXXXXX")" && pwd -P)"
fail() { echo "FAIL: $1" >&2; exit 1; }
BASE=feat/audit-report-export

mkdir "$base/bin"
cat > "$base/bin/gh" <<'STUB'
#!/usr/bin/env bash
{ printf 'gh'; for a in "$@"; do printf ' [%s]' "$a"; done; echo; } >> "$STUB_GH_LOG"
case "$1 $2" in
  "pr create") echo "https://github.com/o/r/pull/99" ;;
esac
STUB
chmod +x "$base/bin/gh"
export PATH="$base/bin:$PATH"
export STUB_GH_LOG="$base/gh.log"

git init -q --bare -b main "$base/origin.git"
git clone -q "$base/origin.git" "$base/repo" 2>/dev/null
cd "$base/repo"
git config user.email t@example.test; git config user.name t
echo a > f; mkdir -p .github/workflows scripts; echo w > .github/workflows/x.yml
git add -A; git commit -q -m one
git branch -M main
git push -q origin main
git checkout -q -b "$BASE"; echo b >> f; git commit -q -am base; git push -q origin "$BASE"
git fetch -q origin
BASE_TIP="$(git rev-parse "origin/$BASE")"

# make_bundle <ref-name> <file> -- commits one change on top of base on that ref, bundles base..ref
make_bundle() {
  git checkout -q -B "$1" "origin/$BASE"
  mkdir -p "$(dirname "${3:-f}")"
  echo "$2" >> "${3:-f}"
  git add -A; git commit -q -m "agent change"
  rm -f "$base/a.bundle"
  git bundle create "$base/a.bundle" "origin/$BASE..$1" 2>/dev/null
  git checkout -q "$BASE"; git branch -q -D "$1"
}
cat > "$base/summary.md" <<'MD'
Did the thing.

Smoke test: ran it.

🤖 Generated with [Claude Code](https://claude.com/claude-code)
MD
cat > "$base/result.json" <<'JSON'
{"type":"result","subtype":"success","is_error":false,"num_turns":12,"total_cost_usd":1.2345,
 "usage":{"input_tokens":100,"output_tokens":200,"cache_read_input_tokens":300,"cache_creation_input_tokens":400},
 "modelUsage":{"claude-sonnet-5-5":{"inputTokens":1000,"outputTokens":2000,"cacheReadInputTokens":3000,"cacheCreationInputTokens":4000,"costUSD":1.2345}}}
JSON
check() { "$CHECK" "$base/a.bundle" "origin/$BASE" 7 555 > "$base/out" 2>&1; }
publish() {
  REPO=o/r ISSUE=7 RUN_ID=555 BASE="$BASE" MODEL=claude-sonnet-5-5 BUNDLE="$base/a.bundle" \
    SUMMARY="$base/summary.md" RESULT_JSON="$base/result.json" "$PUBLISH" > "$base/out" 2>&1
}

# good bundle: checks pass, push lands only agent/7-555, origin main and base untouched
make_bundle agent/7-555 x
check || fail "good bundle refused: $(cat "$base/out")"
: > "$base/gh.log"
publish || fail "good publish failed: $(cat "$base/out")"
[ "$(git -C "$base/origin.git" for-each-ref --format='%(refname)' | sort | tr '\n' ' ')" = "refs/heads/agent/7-555 refs/heads/$BASE refs/heads/main " ] || fail "unexpected refs on origin"
[ "$(git -C "$base/origin.git" rev-parse "refs/heads/$BASE")" = "$BASE_TIP" ] || fail "base moved"
grep -q '\[pr\] \[create\]' "$base/gh.log" || fail "no pr create"
grep -q '\[--draft\]' "$base/gh.log" || fail "PR is not a draft"
grep -q "\[--base\] \[$BASE\]" "$base/gh.log" || fail "PR base wrong"
grep -q '\[--head\] \[agent/7-555\]' "$base/gh.log" || fail "PR head wrong"
grep -q '\[issue\] \[comment\] \[7\]' "$base/gh.log" || fail "no issue comment"

# the report: tokens, model, turns and cost; per model totals (subagents included)
"$REPORT" "$base/result.json" claude-sonnet-5-5 > "$base/report.md"
for want in 'Input tokens: 1000' 'Output tokens: 2000' 'Cache read tokens: 3000' 'Cache write tokens: 4000' 'Model: claude-sonnet-5-5' 'Turns: 12' 'Cost (USD, client estimate): 1.2345'; do
  grep -qF "$want" "$base/report.md" || fail "report lacks '$want'"
done
"$REPORT" "$base/missing.json" claude-sonnet-5-5 | grep -q 'no result' || fail "missing result not reported"

# refusals: nothing may be pushed or opened
for bad in main feat/other release/x agent/8-555 agent/7-556 agent/7-555/extra; do
  make_bundle "$bad" y
  if check; then fail "bundle on '$bad' accepted"; fi
  : > "$base/gh.log"
  if publish; then fail "publish of '$bad' succeeded"; fi
  if grep -q '\[pr\] \[create\]' "$base/gh.log"; then fail "PR opened for refused bundle '$bad'"; fi
  grep -q '\[issue\] \[comment\]' "$base/gh.log" || fail "no usage comment for refused bundle '$bad'"
done
[ -z "$(git -C "$base/origin.git" for-each-ref 'refs/heads/agent/8-555' 'refs/heads/agent/7-556' 'refs/heads/feat/other')" ] || fail "a refused ref reached origin"

# non fast-forward: a bundle whose history is not on top of base (base was rewritten)
git checkout -q -B agent/7-555 "$BASE~1"
echo z >> f; git commit -q -am "rewritten base"; echo q >> f; git commit -q -am "agent"
rm -f "$base/a.bundle"; git bundle create "$base/a.bundle" "$BASE~1..agent/7-555" 2>/dev/null
git checkout -q "$BASE"; git branch -q -D agent/7-555
if check; then fail "non fast-forward bundle accepted"; fi
grep -qi 'fast-forward\|on top of' "$base/out" || fail "non fast-forward: no reason printed"

# protected paths: workflows, the agent-build scripts and prompt, and the scratch folder
for path in .github/workflows/x.yml scripts/agent-build-gate.sh ci/agent-build/prompt.md .agent-out/pr-summary.md; do
  make_bundle agent/7-555 p "$path"
  if check; then fail "bundle touching $path accepted"; fi
  grep -q 'protected' "$base/out" || fail "$path: no protected-path reason"
done

# an empty bundle (no new commits) is refused by the check
git bundle create "$base/a.bundle" "origin/$BASE..origin/$BASE" 2>/dev/null && fail_empty=0 || fail_empty=1
[ "$fail_empty" -eq 1 ] || { if check; then fail "empty bundle accepted"; fi; }

echo "agent-build-publish tests passed in $base"
