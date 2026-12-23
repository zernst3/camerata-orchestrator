#!/usr/bin/env bash
# Shell test for agent-build-gate.sh: wrong author, missing label, wrong actor, a pull request,
# a closed issue, bad inputs and the all-good case. `gh` is stubbed on PATH: it prints the issue
# JSON named by $STUB_ISSUE_JSON and records that it was only asked for the issue itself, never
# for comments. Leaves the temp folder.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
S="$here/agent-build-gate.sh"
base="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/agent-gate-test.XXXXXX")" && pwd -P)"
fail() { echo "FAIL: $1" >&2; exit 1; }
# The spend cap is the gate's last check (scripts/agent-spend-check.sh): a local bare repository stands in for the private
# ledger, with made-up caps, so every case below also passes the cap. Cases for a refusal are at the end.
. "$here/test-agent-spend-common.sh"
spend_ledger_env "$base"

mkdir "$base/bin"
cat > "$base/bin/gh" <<'STUB'
#!/usr/bin/env bash
echo "$*" >> "$STUB_GH_LOG"
case "$*" in
  "api repos/o/r/issues/7") cat "$STUB_ISSUE_JSON" ;;
  "api repos/o/r/git/ref/heads/feat/audit-report-export") echo '{"ref":"refs/heads/feat/audit-report-export"}' ;;
  "api repos/o/r/git/ref/heads/main") echo '{"ref":"refs/heads/main"}' ;;
  "api repos/o/r/git/ref/heads/claude/old-pr") echo '{"ref":"refs/heads/claude/old-pr"}' ;;
  "api repos/o/r/git/ref/heads/claude/old-base") echo '{"ref":"refs/heads/claude/old-base"}' ;;
  # the base's test image script: present unless the test says this base predates it (#1449)
  "api repos/o/r/contents/scripts/in-test-image.sh?ref=claude/old-base") echo "Not Found" >&2; exit 1 ;;
  "api repos/o/r/contents/scripts/in-test-image.sh?ref="*) echo '{"type":"file"}' ;;
  "api repos/o/r/git/ref/heads/"*) echo "Not Found" >&2; exit 1 ;;
  *) echo "stub gh: unexpected call: $*" >&2; exit 9 ;;
esac
STUB
chmod +x "$base/bin/gh"
export PATH="$base/bin:$PATH"
export STUB_GH_LOG="$base/gh.log"

issue() { # author labels-json state [pr]
  local extra=''
  [ "${4:-}" = pr ] && extra=',"pull_request":{"url":"x"}'
  printf '{"number":7,"state":"%s","user":{"login":"%s"},"labels":%s,"body":"%s"%s}\n' \
    "$3" "$1" "$2" "${BRIEF:-Build the thing.\nSecond line.}" "$extra" > "$base/issue.json"
  export STUB_ISSUE_JSON="$base/issue.json"
}
run_gate() { # leaves exit status in $?; output in $base/out
  rm -rf "$base/outdir"
  ( cd "$base" && env REPO=o/r ISSUE="${ISSUE:-7}" ACTOR="${ACTOR:-zernst3}" TRIGGERING_ACTOR="${TRIGGERING:-zernst3}" \
      MODEL="${MODEL:-claude-sonnet-5-5}" BASE="${BASE:-feat/audit-report-export}" MAX_TURNS="${MAX_TURNS:-200}" \
      MAX_BUDGET_USD="${BUDGET:-15}" SMOKE="${SMOKE:-false}" PROVIDER="${PROVIDER-anthropic}" OPENROUTER_MODEL="${OR_MODEL:-}" OUT_DIR="$base/outdir" "$S" ) > "$base/out" 2>&1
}
LABELS='[{"name":"agent-build"},{"name":"refined"},{"name":"bug"}]'

# all good: passes, writes the issue body and nothing else as the brief
issue zernst3 "$LABELS" open
run_gate || fail "all good case refused: $(cat "$base/out")"
[ "$(head -n1 "$base/outdir/brief.md")" = "Build the thing." ] || fail "brief is not the issue body"
[ "$(wc -l < "$base/outdir/brief.md" | tr -d ' ')" -eq 2 ] || fail "brief has extra lines"
grep -q 'comments' "$base/gh.log" && fail "gate asked for issue comments"
grep -c 'issues/7' "$base/gh.log" | grep -qx 1 || fail "gate read the issue more than once"
grep -q 'comments' "$base/gh.log" && fail "gate asked for comments"

# wrong author
issue someone-else "$LABELS" open
if run_gate; then fail "wrong author accepted"; fi
grep -q 'author' "$base/out" || fail "wrong author: no reason printed"
[ ! -e "$base/outdir/brief.md" ] || fail "wrong author: brief written"

# missing label
issue zernst3 '[{"name":"bug"}]' open
if run_gate; then fail "missing label accepted"; fi
grep -q 'agent-build' "$base/out" || fail "missing label: no reason printed"
[ ! -e "$base/outdir/brief.md" ] || fail "missing label: brief written"

# agent-build without refined: the PO has not refined the body yet, so it is refused
issue zernst3 '[{"name":"agent-build"},{"name":"bug"}]' open
if run_gate; then fail "missing refined label accepted"; fi
grep -q 'refined' "$base/out" || fail "missing refined: no reason printed"
grep -q 'refines' "$base/out" || fail "missing refined: reason does not say the PO refines the body"
[ ! -e "$base/outdir/brief.md" ] || fail "missing refined: brief written"

# refined without agent-build is still refused
issue zernst3 '[{"name":"refined"}]' open
if run_gate; then fail "refined without agent-build accepted"; fi

# both labels pass
issue zernst3 '[{"name":"agent-build"},{"name":"refined"}]' open
run_gate || fail "both labels refused: $(cat "$base/out")"

# wrong actor (dispatcher), and a wrong triggering actor (a re-run by someone else)
issue zernst3 "$LABELS" open
ACTOR=mallory run_gate && fail "wrong actor accepted"
grep -q 'actor' "$base/out" || fail "wrong actor: no reason printed"
TRIGGERING=mallory run_gate && fail "wrong triggering actor accepted"

# a pull request is not an issue; a closed issue is refused
issue zernst3 "$LABELS" open pr
run_gate && fail "pull request accepted"
issue zernst3 "$LABELS" closed
run_gate && fail "closed issue accepted"

# inputs: bad issue number, model outside the list, odd base, huge budget, non numeric turns
issue zernst3 "$LABELS" open
ISSUE='7;rm' run_gate && fail "bad issue number accepted"
MODEL=claude-opus-9 run_gate && fail "unlisted model accepted"
BASE='main' run_gate && fail "main accepted as base"
BASE='../x' run_gate && fail "dotdot base accepted"
BASE='a b' run_gate && fail "base with a space accepted"
BUDGET=500 run_gate && fail "budget over the hard cap accepted"
MAX_TURNS=abc run_gate && fail "non numeric turns accepted"
MODEL=claude-haiku-5-5 run_gate || fail "haiku refused: $(cat "$base/out")"

# strict whole-string inputs: multi-line values, refs spellings of main, a base that is no branch
BASE=$'feat/x\n--evil' run_gate && fail "multi-line base accepted"
BUDGET=$'15\n9999' run_gate && fail "multi-line budget accepted"
BUDGET=50.01 run_gate && fail "budget over 50 accepted"
BUDGET=0 run_gate && fail "zero budget accepted"
BUDGET=50 run_gate || fail "budget 50 refused"
MAX_TURNS=$'5\n6' run_gate && fail "multi-line turns accepted"
BASE=refs/heads/main run_gate && fail "refs/heads/main accepted"
BASE=refs/heads/feat/audit-report-export run_gate && fail "refs/ prefix accepted"
BASE=heads/main run_gate && fail "heads/ prefix accepted"
BASE=feat/not-a-branch run_gate && fail "nonexistent base accepted"
SMOKE=maybe run_gate && fail "bad smoke value accepted"
SMOKE=true run_gate || fail "smoke true refused"

# provider: anthropic (the default) takes the allowed list and no openrouter_model; openrouter takes
# only a deepseek/ slug. Every other combination refuses.
PROVIDER=anthropic run_gate || fail "provider anthropic refused: $(cat "$base/out")"
PROVIDER=anthropic OR_MODEL=deepseek/deepseek-v4 run_gate && fail "anthropic with an openrouter_model accepted"
PROVIDER=anthropic MODEL=deepseek/deepseek-v4 run_gate && fail "anthropic with a non-listed model accepted"
PROVIDER=bedrock run_gate && fail "unknown provider accepted"
PROVIDER= run_gate && fail "empty provider accepted"
PROVIDER=openrouter OR_MODEL=deepseek/deepseek-v4.1-flash-1214 run_gate || fail "openrouter with a deepseek slug refused: $(cat "$base/out")"
# a slug with colon and dots passes the pattern; only the price table (#1611) stops one that has no row
PROVIDER=openrouter OR_MODEL=deepseek/deepseek-chat-v3.1:free run_gate && fail "openrouter slug with no price row accepted"
grep -q 'no price row' "$base/out" || fail "openrouter slug with colon and dots was refused by the pattern, not by the price table: $(cat "$base/out")"
PROVIDER=openrouter OR_MODEL= run_gate && fail "openrouter with no model accepted"
PROVIDER=openrouter OR_MODEL=openai/gpt-5 run_gate && fail "openrouter with a non-deepseek slug accepted"
PROVIDER=openrouter OR_MODEL=anthropic/claude-sonnet-5-5 run_gate && fail "openrouter with an anthropic slug accepted"
PROVIDER=openrouter OR_MODEL=deepseek/ run_gate && fail "openrouter with an empty name accepted"
PROVIDER=openrouter OR_MODEL=deepseek/-x run_gate && fail "openrouter slug starting with a dash accepted"
PROVIDER=openrouter OR_MODEL='deepseek/x y' run_gate && fail "openrouter slug with a space accepted"
PROVIDER=openrouter OR_MODEL='deepseek/x;rm' run_gate && fail "openrouter slug with a semicolon accepted"
PROVIDER=openrouter OR_MODEL=$'deepseek/x\nfoo' run_gate && fail "multi-line openrouter slug accepted"
PROVIDER=openrouter OR_MODEL="deepseek/$(printf 'a%.0s' $(seq 1 82))" run_gate && fail "overlong openrouter slug accepted"
PROVIDER=openrouter OR_MODEL=DeepSeek/V4 run_gate && fail "uppercase slug accepted"
PROVIDER=openrouter OR_MODEL=deepseek/deepseek-v4 MODEL=claude-opus-9 run_gate && fail "openrouter with a bad model input accepted"

# the critic model: sonnet and opus pass; anything else, an empty value and a second line are refused; unset means sonnet
CRITIC_MODEL=claude-sonnet-5-5 run_gate || fail "critic sonnet refused: $(cat "$base/out")"
CRITIC_MODEL=claude-opus-5-5 run_gate || fail "critic opus refused: $(cat "$base/out")"
CRITIC_MODEL=claude-haiku-5-5 run_gate && fail "critic haiku accepted"
CRITIC_MODEL=claude-opus-9 run_gate && fail "unlisted critic model accepted"
CRITIC_MODEL= run_gate && fail "empty critic model accepted"
CRITIC_MODEL=$'claude-opus-5-5\nfoo' run_gate && fail "multi-line critic model accepted"
# a base that predates the test container (no scripts/in-test-image.sh) is refused before anything runs,
# with the way out in the message; a smoke run builds no image, so it is not asked
issue zernst3 "$LABELS" open
BASE=claude/old-base run_gate && fail "a base with no in-test-image.sh was accepted"
grep -q 'predates the test container' "$base/out" || fail "an old base: the message does not say it predates the test container: $(cat "$base/out")"
grep -q 'dispatch from feat/audit-report-export' "$base/out" || fail "an old base: the message does not say to dispatch from feat"
grep -q 'MERGE ROUND' "$base/out" || fail "an old base: the message does not name the MERGE ROUND brief"
[ ! -e "$base/outdir/brief.md" ] || fail "an old base: the brief was written"
SMOKE=true BASE=claude/old-base run_gate || fail "a smoke run on an old base was refused: $(cat "$base/out")"
run_gate || fail "a base with the script was refused: $(cat "$base/out")"

# a MERGE ROUND brief must name the branch to merge, as the prompt reads it: the first line, a heading
merge_ok() { # brief-first-line
  BRIEF="$1\nThe rest of the brief." issue zernst3 "$LABELS" open
  run_gate || fail "a merge round brief was refused: '$1': $(cat "$base/out")"
}
merge_bad() { # label first-line
  BRIEF="$2\nThe rest of the brief." issue zernst3 "$LABELS" open
  run_gate && fail "a merge round brief was accepted: $1 ('$2')"
  grep -q 'MERGE ROUND' "$base/out" || fail "$1: the message does not mention MERGE ROUND: $(cat "$base/out")"
  [ ! -e "$base/outdir/brief.md" ] || fail "$1: the brief was written"
}
merge_ok '# MERGE ROUND claude/old-pr'
merge_ok 'MERGE ROUND: origin/claude/old-pr'
merge_ok '## MERGE ROUND (`claude/old-pr`)'
merge_ok 'merge round claude/old-pr.'
merge_bad "no branch at all" '# MERGE ROUND'
merge_bad "only the PR number" '# MERGE ROUND #1133'
merge_bad "words, no branch" '# MERGE ROUND of the old PR'
merge_bad "a branch that does not exist" '# MERGE ROUND claude/not-there'
merge_bad "the base itself" '# MERGE ROUND feat/audit-report-export'
# only the FIRST line is read: a later mention is an ordinary brief, as the prompt says
BRIEF='Build the thing.\nMERGE ROUND later in the text' issue zernst3 "$LABELS" open
run_gate || fail "a brief that mentions MERGE ROUND on a later line was refused: $(cat "$base/out")"
# an ordinary brief that merely starts with the word merge is not a merge round
BRIEF='Merge the two tables.\nDetails.' issue zernst3 "$LABELS" open
run_gate || fail "an ordinary brief starting with Merge was refused: $(cat "$base/out")"
issue zernst3 "$LABELS" open

# an empty body is refused (no brief)
printf '{"number":7,"state":"open","user":{"login":"zernst3"},"labels":%s,"body":null}\n' "$LABELS" > "$base/issue.json"
run_gate && fail "empty body accepted"

# The spend cap (#1611): a build is refused when the rolling day would pass the Claude cap, before the brief is written, and
# the refusal names the cap and the reset time but no amount. Cap 50 dollars; 4000 cents so far and the largest run 4000.
issue zernst3 "$LABELS" open
add_entry anthropic api 4000 3600 801
tip="$(ledger_tip)"
if run_gate; then fail "the build gate passed with the day cap about to be passed"; fi
grep -q '^spend cap reached: anthropic day, resets at ' "$base/out" || fail "the gate did not name the cap and the reset: $(cat "$base/out")"
grep -Eq '\$|[0-9]+\.[0-9]{2}' "$base/out" && fail "the refusal carries an amount: $(cat "$base/out")"
[ ! -e "$base/outdir/brief.md" ] || fail "a spend refusal wrote the brief"
[ "$(ledger_tip)" = "$tip" ] || fail "a spend refusal wrote to the ledger"
# DeepSeek spend does not stop a Claude build; a DeepSeek build is checked against its own caps
add_entry openrouter api 900000 60 802
if PROVIDER=openrouter OR_MODEL=deepseek/deepseek-v4.1-flash-1214 run_gate; then fail "a DeepSeek build passed with the DeepSeek day cap passed"; fi
grep -q '^spend cap reached: openrouter day' "$base/out" || fail "the DeepSeek cap was not named: $(cat "$base/out")"
# a model with no price row is refused before any session (the critic is checked too)
if PROVIDER=openrouter OR_MODEL=deepseek/not-in-the-table run_gate; then fail "a DeepSeek slug with no price row passed"; fi
grep -q 'no price row' "$base/out" || fail "the missing price row is not the reason: $(cat "$base/out")"
# an unreadable ledger refuses
if SPEND_LEDGER_REMOTE="$base/nonexistent.git" run_gate; then fail "an unreadable ledger passed the build gate"; fi

echo "agent-build-gate tests passed in $base"
