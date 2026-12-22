#!/usr/bin/env bash
# script-test-runner: linux
# Tests for scripts/agent-spend-strip.sh: no cost field, at any depth, in anything the upload steps of agent-build.yml and
# agent-review.yml would upload, and the in-job readers still work from the uncleaned copy. Kept to bash 3.2.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
. "$here/test-agent-spend-common.sh"
STRIP="$here/agent-spend-strip.sh"
base="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/agent-spend-strip.XXXXXX")" && pwd -P)"
COSTY='{"type":"result","subtype":"success","total_cost_usd":0.4321,"num_turns":3,"usage":{"input_tokens":5,"output_tokens":6},"modelUsage":{"claude-sonnet-5-5":{"inputTokens":1000,"outputTokens":2000,"costUSD":7.8912,"nested":{"Cost_USD":1.5}}}}'
# scan_dir <dir>: a cost key anywhere, or a dollar amount in a value, fails
scan_dir() {
  grep -rIiE '"[A-Za-z_]*cost[A-Za-z_]*"[[:space:]]*:' "$1" > "$base/hits" 2>&1 && fail "$2: a cost key is in $1: $(head -c 300 "$base/hits")"
  grep -rIE '\$[0-9]+(\.[0-9]+)?' "$1" > "$base/hits" 2>&1 && fail "$2: a dollar amount is in $1: $(head -c 300 "$base/hits")"
  return 0
}

# agent-out as the build job leaves it: a merged result, a stream line file, per-pass files, a spend folder, notes
o="$base/agent-out"; mkdir -p "$o/spend"
printf '%s\n' "$COSTY" > "$o/result.json"
printf '%s\n%s\n' "$COSTY" '{"type":"assistant","message":{"content":[]}}' > "$o/stream.jsonl"
printf '%s\n' "$COSTY" > "$o/result.json.pass1"
echo '{"modelUsage":{"m":{"inputTokens":4}}}' > "$o/spend/build-1.json"
echo "Builder passes: 1." > "$o/loop-notes.md"; echo 0 > "$o/exit-code.txt"; printf 'BUNDLE\000BYTES total_cost_usd' > "$o/agent.bundle"
cp -R "$o" "$base/agent-out-raw"
"$STRIP" "$o" > "$base/strip.out" 2>&1 || fail "the strip failed on clean-able files: $(cat "$base/strip.out")"
scan_dir "$o" "agent-out"
[ "$(jq -r '.usage.output_tokens, .modelUsage["claude-sonnet-5-5"].outputTokens, .num_turns' "$o/result.json" | tr '\n' ' ')" = "6 2000 3 " ] || fail "tokens were lost: $(cat "$o/result.json")"
[ "$(wc -l < "$o/stream.jsonl" | tr -d ' ')" = 2 ] || fail "a stream line was lost"
[ "$(jq -r '.modelUsage.m.inputTokens' "$o/spend/build-1.json")" = 4 ] || fail "the spend file changed"
[ -f "$o/agent.bundle" ] || fail "the bundle was touched"
# the uncleaned copy inside the job still has the cost (the in-job budget and the ledger read the raw files)
[ "$(jq -r '.total_cost_usd' "$base/agent-out-raw/result.json")" = 0.4321 ] || fail "the raw copy was changed"
pass "no cost field at any depth in agent-out, tokens kept"

# review-out as the review job leaves it
r="$base/review-out"; mkdir -p "$r"
printf '%s\n' "$COSTY" > "$r/result-1.json"; printf '%s\n' "$COSTY" > "$r/result-2.json"
echo "## PR 1" > "$r/review.md"; echo "VERDICT: APPROVE" >> "$r/review.md"; echo 0 > "$r/exit-code.txt"
"$STRIP" "$r" > "$base/strip.out" 2>&1 || fail "the strip failed on review-out: $(cat "$base/strip.out")"
scan_dir "$r" "review-out"
"$here/agent-review-usage.sh" "$r" claude-opus-5-5 | grep -q 'Input tokens: 2000' || fail "the usage comment cannot read the cleaned results"
pass "no cost field in review-out, the usage comment still reads it"

# a file that cannot be cleaned is not uploaded, and the run says so (fail closed): a text file holding a cost key
f="$base/bad"; mkdir -p "$f"; echo "note total_cost_usd=3 here" > "$f/notes.txt"; echo ok > "$f/fine.txt"
if "$STRIP" "$f" > "$base/strip.out" 2>&1; then fail "a file that could not be cleaned passed"; fi
[ ! -e "$f/notes.txt" ] || fail "an unclean file is still in the folder to upload"
[ -f "$f/fine.txt" ] || fail "a clean file was removed"
grep -q '^::error::' "$base/strip.out" || fail "the run does not say it: $(cat "$base/strip.out")"
grep -q '3' "$base/strip.out" && fail "the message carries the value"
# a folder that is missing fails too; an empty one is fine
if "$STRIP" "$base/nonexistent" > /dev/null 2>&1; then fail "a missing folder passed"; fi
mkdir "$base/empty"; "$STRIP" "$base/empty" > /dev/null 2>&1 || fail "an empty folder failed"
pass "a file that cannot be cleaned is removed and the run says so"

# a text file that only NAMES a cost field is kept as it is, and so is a review that does (it is never lost)
f="$base/names"; mkdir -p "$f"
echo "the gate no longer reads total_cost_usd, costUSD or cost_usd from result.json" > "$f/review.md"
echo "Renamed the cost_usd column handling." > "$f/pr-summary.md"
echo "the stderr mentions total_cost_usd" > "$f/stderr-1.txt"
cp -R "$f" "$base/names-before"
"$STRIP" "$f" > "$base/strip.out" 2>&1 || fail "a file that only names a cost field failed the strip: $(cat "$base/strip.out")"
diff -r "$base/names-before" "$f" > /dev/null || fail "a file that only names a cost field was changed or deleted"
pass "a text file that only names a cost field is kept untouched"

# prose a reviewer or developer writes: a cost field with a value or a dollar amount is masked in place, the file and the rest of
# its text stay, and the step does not fail (a review is never lost). A product price in a review is masked too.
f="$base/prose"; mkdir -p "$f"
printf 'VERDICT: APPROVE\nThe test asserts the price is $19.99 and then $1,250 for the pack.\nNote: total_cost_usd: 0.4321 was seen, "costUSD": "7.89" and cost_usd=3 too.\nTotal cost: 12 is not a field of the run but is masked.\nThe field total_cost_usd stays named.\n' > "$f/review.md"
cp "$f/review.md" "$f/review-2.md"; cp "$f/review.md" "$f/reply-1.md"; cp "$f/review.md" "$f/pr-summary.md"; cp "$f/review.md" "$f/loop-notes.md"
"$STRIP" "$f" > "$base/strip.out" 2>&1 || fail "masking prose failed the step: $(cat "$base/strip.out")"
for n in review.md review-2.md reply-1.md pr-summary.md loop-notes.md; do
  [ -f "$f/$n" ] || fail "prose file $n was deleted"
  grep -q 'VERDICT: APPROVE' "$f/$n" || fail "prose file $n lost its text"
  grep -q 'The field total_cost_usd stays named' "$f/$n" || fail "prose file $n lost a name-only sentence: $(cat "$f/$n")"
  grep -Eq '19\.99|1,250|0\.4321|7\.89|cost_usd=3|cost: 12' "$f/$n" && fail "prose file $n still carries an amount: $(cat "$f/$n")"
  grep -q '\[amount removed\]' "$f/$n" || fail "prose file $n was not masked: $(cat "$f/$n")"
done
grep -q '^::error::' "$base/strip.out" && fail "masking prose raised an error: $(cat "$base/strip.out")"
pass "prose is masked in place and never deleted, a product price included"

# shell code in review text is not money: "$1", "$2" and $10 as a parameter stay as written, a real amount and a cost field go,
# in prose files and in the strings inside JSON (the quoted reply of a result file)
f="$base/shell"; mkdir -p "$f"
printf 'Must-fix: [ "$2" = null ] and echo "$1" and ${10} and $10 are wrong.\nThe run said total_cost_usd: 0.4321 and a price of $19.99.\n' > "$f/review.md"
cp "$f/review.md" "$f/pr-summary.md"
jq -n --rawfile t "$f/review.md" '{type:"result", result:$t, total_cost_usd:0.4321}' > "$f/result-1.json"
"$STRIP" "$f" > "$base/strip.out" 2>&1 || fail "stripping shell text failed: $(cat "$base/strip.out")"
for n in review.md pr-summary.md; do
  grep -qF 'Must-fix: [ "$2" = null ] and echo "$1" and ${10} and $10 are wrong.' "$f/$n" || fail "$n: shell code was changed: $(cat "$f/$n")"
  grep -Eq '0\.4321|19\.99' "$f/$n" && fail "$n still carries an amount: $(cat "$f/$n")"
  grep -qF 'a price of $[amount removed].' "$f/$n" || fail "$n: the real amount was not masked: $(cat "$f/$n")"
done
jq -e '.result | contains("echo \"$1\" and ${10} and $10 are wrong") and (contains("0.4321") | not) and (contains("19.99") | not) and contains("[amount removed]")' "$f/result-1.json" > /dev/null \
  || fail "the string inside the JSON file was not cleaned the same way: $(cat "$f/result-1.json")"
jq -e 'has("total_cost_usd") | not' "$f/result-1.json" > /dev/null || fail "the cost key is still in the JSON file"
pass "shell code in review text is kept, money is removed, in prose and inside JSON strings"

# a stderr or other file with a cost value is still deleted (it cannot be masked safely) and the step fails red
f="$base/other"; mkdir -p "$f"; echo "api said cost_usd: 0.5" > "$f/stderr-1.txt"; echo "price \$4.50" > "$f/notes.txt"; echo ok > "$f/exit-code.txt"
if "$STRIP" "$f" > "$base/strip.out" 2>&1; then fail "files with a cost value passed"; fi
[ ! -e "$f/stderr-1.txt" ] && [ ! -e "$f/notes.txt" ] || fail "a non-prose file with a cost value was uploaded"
[ -f "$f/exit-code.txt" ] || fail "a clean file was removed"
grep -q '0\.5' "$base/strip.out" && fail "the message carries the value"
pass "a non-prose file with a cost value is removed and the run says so"

# only *.json and *.jsonl are ever parsed and rewritten: an all digit sha is not turned into a number
f="$base/shas"; mkdir -p "$f"; echo 1234567890123456789012345678901234567890 > "$f/start-sha.txt"; echo 0 > "$f/exit-code.txt"; echo '{"a":1, "total_cost_usd": 2}' > "$f/x.json"
"$STRIP" "$f" > /dev/null 2>&1 || fail "the strip failed on a sha file"
[ "$(cat "$f/start-sha.txt")" = 1234567890123456789012345678901234567890 ] || fail "a sha file was reparsed as JSON: $(cat "$f/start-sha.txt")"
[ "$(cat "$f/x.json")" = '{"a":1}' ] || fail "a json file was not stripped"
pass "only json and jsonl files are rewritten"

# the in-job readers keep their cost: the warm loop budget reads the pass result before the strip, and the collect output is what is stripped
c="$base/collect"; mkdir -p "$c/loop" "$c/work"
printf 'build 1\n' > "$c/loop/sessions.txt"; printf '%s\n' "$COSTY" > "$c/agent-result.json.pass1"; printf '%s\n' "$COSTY" > "$c/agent-result.json"
( cd "$c/work" && git init -q . && git config user.name t && git config user.email t@e.invalid && git commit -q --allow-empty -m s \
  && env ISSUE=1 RUN_ID=2 START_SHA="$(git rev-parse HEAD)" OUT="$c/out" RESULT_JSON="$c/agent-result.json" LOOP_DIR="$c/loop" "$here/agent-build-collect.sh" > /dev/null 2>&1 ) || fail "collect failed"
"$STRIP" "$c/out" > /dev/null 2>&1 || fail "strip of a collected folder failed"
scan_dir "$c/out" "collected agent-out"
[ "$(jq -r '.total_cost_usd' "$c/agent-result.json")" = 0.4321 ] || fail "the in-job result lost its cost"
pass "the in-job result keeps its cost, the collected copy has none"

# the workflows: the strip step runs before the upload step, always, in both
for w in agent-build agent-review; do
  f="$repo_root/.github/workflows/$w.yml"
  s="$(grep -n 'agent-spend-strip.sh' "$f" | head -n 1 | cut -d: -f1)"; u="$(grep -n 'actions/upload-artifact' "$f" | sed -n 2p | cut -d: -f1)"
  [ -n "$s" ] || fail "$w has no strip step"
  [ -n "$u" ] && [ "$s" -lt "$u" ] || fail "$w: the strip step is not before the agent output upload ($s, $u)"
  awk -v s="$s" 'NR < s && /- name:/ {n=$0} NR == s {print n}' "$f" > "$base/stepname"
  sed -n "$((s - 12)),${s}p" "$f" | grep -q 'if: \${{ always() }}' || fail "$w: the strip step does not always run"
done
pass "both workflows strip before they upload"
echo "agent-spend-strip tests: all passed"
