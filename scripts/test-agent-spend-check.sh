#!/usr/bin/env bash
# script-test-runner: linux
# Tests for the spend check (scripts/agent-spend-check.sh) and the alert (scripts/agent-spend-alert.sh).
# The ledger is a local bare repository; every cap and amount is made up. Kept to bash 3.2.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
. "$here/test-agent-spend-common.sh"
CHECK="$here/agent-spend-check.sh"
ALERT="$here/agent-spend-alert.sh"
spend_fixture

# run_check <provider> <models>: leaves the status in $? and the output in $base/out
run_check() {
  ( env PROVIDER="$1" MODELS="$2" "$CHECK" ) > "$base/out" 2>&1
}
no_amounts() { # the output names the cap and the time, never an amount
  grep -q '\$' "$base/out" && fail "$1: a dollar sign in the output: $(cat "$base/out")"
  grep -Eq '[0-9]+\.[0-9]{2}|cents' "$base/out" && fail "$1: an amount in the output: $(cat "$base/out")"
  return 0
}

# nothing in the ledger: both providers pass
run_check anthropic claude-sonnet-5-5 || fail "an empty ledger refused: $(cat "$base/out")"
run_check openrouter deepseek/deepseek-v4.1-flash-1214 || fail "an empty ledger refused openrouter: $(cat "$base/out")"

# a build is refused when the rolling day would pass the Claude cap (day cap 50 dollars = 5000 cents):
# 4000 so far + the largest run 4000 = 8000 > 5000. Mutant caught: a check that compares only the total with the cap.
add_entry anthropic api 4000 3600 101
if run_check anthropic "claude-sonnet-5-5 claude-opus-5-5"; then fail "a build is refused when the rolling day would pass the Claude cap: it passed"; fi
grep -q '^spend cap reached: anthropic day, resets at ' "$base/out" || fail "the day refusal line is wrong: $(cat "$base/out")"
no_amounts "day refusal"
pass "a build is refused when the rolling day would pass the Claude cap"

# the day total alone is under the cap, but the next run (the largest so far) would pass it: 3000 + 3000 > 5000 is a refusal,
# 2000 + 2000 <= 5000 is not. Mutant caught: a check that ignores the largest single run (ruling 3).
spend_fixture; add_entry anthropic api 3000 3600 102
if run_check anthropic claude-sonnet-5-5; then fail "the largest single run was not added to the day total"; fi
spend_fixture; add_entry anthropic api 2000 3600 103
run_check anthropic claude-sonnet-5-5 || fail "a day total under the cap with room for the largest run was refused: $(cat "$base/out")"
pass "the window total plus the largest single run is compared with the cap"

# a review is refused when the rolling week would pass the DeepSeek cap (week cap 60 dollars = 6000 cents, day cap 20 = 2000):
# three runs of 2000 over three days: the day holds none (all older than 24 hours), the week holds 6000 + 2000 > 6000.
spend_fixture
add_entry openrouter api 2000 100000 111; add_entry openrouter api 2000 150000 112; add_entry openrouter api 2000 200000 113
if run_check openrouter deepseek/deepseek-v4.1-flash-1214; then fail "a review is refused when the rolling week would pass the DeepSeek cap: it passed"; fi
grep -q '^spend cap reached: openrouter week, resets at ' "$base/out" || fail "the week refusal line is wrong: $(cat "$base/out")"
grep -q 'openrouter day' "$base/out" && fail "the day cap was named although the day window is empty"
no_amounts "week refusal"
pass "a review is refused when the rolling week would pass the DeepSeek cap"

# DeepSeek spend does not count against the Claude cap, and the reverse
spend_fixture
add_entry openrouter api 900000 60 121
run_check anthropic claude-sonnet-5-5 || fail "DeepSeek spend does not count against the Claude cap: it was refused: $(cat "$base/out")"
spend_fixture
add_entry anthropic api 900000 60 122
run_check openrouter deepseek/deepseek-v4.1-flash-1214 || fail "Claude spend counted against the DeepSeek cap: $(cat "$base/out")"
pass "DeepSeek spend does not count against the Claude cap"

# an entry older than 24 hours leaves the day window but stays in the week: one run of 4500 cents, 30 hours old.
# day: 0 + 4500 <= 5000 passes. week (cap 120 dollars = 12000): 4500 + 4500 <= 12000 passes; with the week cap 60 dollars: refused.
spend_fixture
add_entry anthropic api 4500 108000 131
run_check anthropic claude-sonnet-5-5 || fail "an entry older than 24 hours still counted in the day: $(cat "$base/out")"
if AGENT_SPEND_CAP_ANTHROPIC_WEEK=60 run_check anthropic claude-sonnet-5-5; then fail "an entry older than 24 hours left the week as well"; fi
grep -q 'anthropic week' "$base/out" || fail "the week was not named: $(cat "$base/out")"
grep -q 'anthropic day' "$base/out" && fail "the day was named for an entry that left it"
# an entry older than 7 days is in no window
spend_fixture; add_entry anthropic api 900000 700000 132
run_check anthropic claude-sonnet-5-5 || fail "an entry older than 7 days still counted: $(cat "$base/out")"
pass "an entry older than 24 hours leaves the day window but stays in the week"

# the reset time is when the window drops back under the cap: entries of 2000 at 20 hours and at 10 hours old, day cap 5000:
# 4000 + 2000 > 5000; without the older one 2000 + 2000 <= 5000. It leaves the day 20 hours after it was written, 4 hours from now.
spend_fixture
add_entry anthropic api 2000 72000 141; add_entry anthropic api 2000 36000 142
if run_check anthropic claude-sonnet-5-5; then fail "the reset case was not refused"; fi
want="$(iso $((SPEND_NOW + 14400)))"
grep -qF "spend cap reached: anthropic day, resets at ${want}" "$base/out" || fail "the reset time is when the window drops back under the cap: wanted ${want}, got: $(cat "$base/out")"
pass "the reset time is when the window drops back under the cap"

# an unreadable ledger refuses: no such repository, and an entry that is not valid
spend_fixture
if SPEND_LEDGER_REMOTE="$base/nonexistent.git" run_check anthropic claude-sonnet-5-5; then fail "an unreadable ledger refuses: a missing repository passed"; fi
grep -q 'ledger' "$base/out" || fail "the unreadable ledger reason is not named: $(cat "$base/out")"
w="$base/corrupt"; git clone -q "$ledger" "$w" 2> /dev/null
echo '{"ts":"soon","cost_cents":"lots"}' > "$w/entries/bad.json"
( cd "$w" && git config user.name t && git config user.email t@e.invalid && git add -A && git commit -q -m bad && git push -q origin HEAD:main )
if run_check anthropic claude-sonnet-5-5; then fail "an unreadable ledger refuses: a corrupt entry passed"; fi
grep -q 'ledger' "$base/out" || fail "the corrupt entry reason is not named: $(cat "$base/out")"
pass "an unreadable ledger refuses"

# an unset cap secret refuses, and a cap that is not a positive number refuses (no dollar default in the code)
spend_fixture
for var in AGENT_SPEND_CAP_ANTHROPIC_DAY AGENT_SPEND_CAP_ANTHROPIC_WEEK; do
  if env "$var=" PROVIDER=anthropic MODELS=claude-sonnet-5-5 "$CHECK" > "$base/out" 2>&1; then fail "an unset cap secret refuses: $var empty passed"; fi
  grep -q "$var" "$base/out" || fail "the unset cap is not named: $(cat "$base/out")"
done
if ( unset AGENT_SPEND_CAP_OPENROUTER_WEEK; PROVIDER=openrouter MODELS=deepseek/deepseek-v4.1-flash-1214 "$CHECK" ) > "$base/out" 2>&1; then fail "an unset cap secret refuses: a variable that is not set at all passed"; fi
pass "an unset cap secret refuses"
for bad in abc 0 0.00 -5 1e3 "5 5" "5,5" "0x10" "12.345" "$(printf '5\n6')"; do
  if env AGENT_SPEND_CAP_ANTHROPIC_DAY="$bad" PROVIDER=anthropic MODELS=claude-sonnet-5-5 "$CHECK" > "$base/out" 2>&1; then fail "a cap that is not a positive number refuses: '$bad' passed"; fi
done
env AGENT_SPEND_CAP_ANTHROPIC_DAY=12.5 PROVIDER=anthropic MODELS=claude-sonnet-5-5 "$CHECK" > "$base/out" 2>&1 || fail "a cap of 12.5 was refused: $(cat "$base/out")"
pass "a cap that is not a positive number refuses"

# a model missing from the price table refuses before a session starts, and before the ledger is read
spend_fixture
if SPEND_LEDGER_REMOTE="$base/nonexistent.git" run_check anthropic "claude-sonnet-5-5 claude-nonesuch-1"; then fail "a model missing from the price table passed"; fi
grep -q 'claude-nonesuch-1' "$base/out" || fail "the unpriced model is not named: $(cat "$base/out")"
grep -q 'price' "$base/out" || fail "the missing price is not the reason: $(cat "$base/out")"
grep -qi 'could not read the ledger' "$base/out" && fail "the ledger was read before the price lookup"
if run_check openrouter "deepseek/not-in-the-table"; then fail "an unpriced slug passed"; fi
if run_check anthropic "deepseek/deepseek-v4.1-flash-1214"; then fail "a DeepSeek slug was priced from the Claude table"; fi
if run_check bing claude-sonnet-5-5; then fail "an unknown provider passed"; fi
pass "a model missing from the price table refuses before a session starts"

# a missing deploy key refuses; a failed clone refuses
spend_fixture
if env SPEND_LEDGER_DEPLOY_KEY= PROVIDER=anthropic MODELS=claude-sonnet-5-5 "$CHECK" > "$base/out" 2>&1; then fail "a missing deploy key refuses: an empty key passed"; fi
grep -q 'SPEND_LEDGER_DEPLOY_KEY' "$base/out" || fail "the missing key is not named: $(cat "$base/out")"
if ( unset SPEND_LEDGER_DEPLOY_KEY; PROVIDER=anthropic MODELS=claude-sonnet-5-5 "$CHECK" ) > "$base/out" 2>&1; then fail "an unset deploy key passed"; fi
pass "a missing deploy key refuses"
if SPEND_LEDGER_REMOTE="$base/nope.git" run_check anthropic claude-sonnet-5-5; then fail "a failed clone refuses: it passed"; fi
grep -q 'ledger' "$base/out" || fail "the failed clone is not named"
pass "a failed clone refuses"
# the key never reaches the output, and the key file does not outlive the check
grep -q 'made-up-key-text' "$base/out" && fail "the deploy key was printed"
[ -z "$(find "$RUNNER_TEMP" -type f 2> /dev/null | head -n 1)" ] || fail "the key file outlived the check: $(find "$RUNNER_TEMP" -type f)"

# subscription: the 25th paid review runs and the 26th is refused (count cap 25 in the rolling 24 hours)
spend_fixture
export SUBSCRIPTION_AUTH_PRESENT=true
i=0; while [ "$i" -lt 24 ]; do i=$((i + 1)); add_entry anthropic subscription 0 $((i * 60)) $((200 + i)) paid-review; done
run_check anthropic claude-opus-5-5 || fail "subscription: the 25th paid review was refused: $(cat "$base/out")"
add_entry anthropic subscription 0 1500 300 paid-review
if run_check anthropic claude-opus-5-5; then fail "subscription: the 26th paid review ran"; fi
grep -q '^spend cap reached: subscription count, resets at ' "$base/out" || fail "the count refusal line is wrong: $(cat "$base/out")"
# the oldest of the 25 (written 1500 seconds ago) leaves the 24 hour window 24 hours after it was written
grep -qF "resets at $(iso $((SPEND_NOW - 1500 + 86400)))" "$base/out" || fail "the count reset is not when the oldest review leaves: $(cat "$base/out")"
no_amounts "count refusal"
pass "subscription: the 25th paid review runs and the 26th is refused"
# the cap is a repository variable: empty means 25; a value that is not a whole number above 0 refuses
if env AGENT_SUBSCRIPTION_REVIEW_CAP=0 PROVIDER=anthropic MODELS=claude-opus-5-5 "$CHECK" > "$base/out" 2>&1; then fail "a count cap of 0 passed"; fi
env AGENT_SUBSCRIPTION_REVIEW_CAP= PROVIDER=anthropic MODELS=claude-opus-5-5 "$CHECK" > "$base/out" 2>&1 && fail "an empty count cap did not default to 25"
env AGENT_SUBSCRIPTION_REVIEW_CAP=30 PROVIDER=anthropic MODELS=claude-opus-5-5 "$CHECK" > "$base/out" 2>&1 || fail "a count cap of 30 refused 25 reviews: $(cat "$base/out")"

# subscription runs are not capped in dollars: dollar caps unset, an enormous api spend in the ledger, the run still passes
spend_fixture; export SUBSCRIPTION_AUTH_PRESENT=true
add_entry anthropic api 99999999 60 401
( unset AGENT_SPEND_CAP_ANTHROPIC_DAY AGENT_SPEND_CAP_ANTHROPIC_WEEK; PROVIDER=anthropic MODELS=claude-opus-5-5 "$CHECK" ) > "$base/out" 2>&1 || fail "subscription runs are not capped in dollars: refused: $(cat "$base/out")"
# and subscription entries do not count in dollars for an api run
spend_fixture; export SUBSCRIPTION_AUTH_PRESENT=false
add_entry anthropic subscription 99999999 60 402
run_check anthropic claude-sonnet-5-5 || fail "a subscription entry counted against the dollar cap: $(cat "$base/out")"
# DeepSeek is never a subscription run, whatever the flag says
spend_fixture; export SUBSCRIPTION_AUTH_PRESENT=true
add_entry openrouter api 900000 60 403
if run_check openrouter deepseek/deepseek-v4.1-flash-1214; then fail "an openrouter run was treated as a subscription run"; fi
export SUBSCRIPTION_AUTH_PRESENT=false
pass "subscription runs are not capped in dollars"

# a refusal writes nothing else: the ledger tip does not move, no output file appears except the alert titles
spend_fixture
add_entry anthropic api 4000 3600 501
tip="$(ledger_tip)"
export GITHUB_OUTPUT="$base/gh-output"; : > "$GITHUB_OUTPUT"
if run_check anthropic claude-sonnet-5-5; then fail "a refusal writes nothing else: not refused"; fi
[ "$(ledger_tip)" = "$tip" ] || fail "a refusal writes nothing else: the ledger moved"
[ "$(cat "$GITHUB_OUTPUT")" = "spend_alerts=Spend cap reached: anthropic day" ] || fail "a refusal wrote more than the alert title to the output: $(cat "$GITHUB_OUTPUT")"
[ -z "$(find "$RUNNER_TEMP" -type f 2> /dev/null | head -n 1)" ] || fail "a refusal left files behind"
unset GITHUB_OUTPUT
pass "a refusal writes nothing else"
# both caps reached: both are named, one alert title each
spend_fixture; add_entry anthropic api 6000 3600 502
export GITHUB_OUTPUT="$base/gh-output"; : > "$GITHUB_OUTPUT"
AGENT_SPEND_CAP_ANTHROPIC_WEEK=50 run_check anthropic claude-sonnet-5-5 && fail "both caps case passed"
grep -q 'anthropic day' "$base/out" && grep -q 'anthropic week' "$base/out" || fail "both caps were not named: $(cat "$base/out")"
[ "$(cat "$GITHUB_OUTPUT")" = "spend_alerts=Spend cap reached: anthropic day;Spend cap reached: anthropic week" ] || fail "alert titles: $(cat "$GITHUB_OUTPUT")"
unset GITHUB_OUTPUT

# two refused runs raise one alert: gh is a stub that keeps the issues in a file
mkdir "$base/bin"
cat > "$base/bin/gh" <<'STUB'
#!/usr/bin/env bash
echo "$*" >> "$STUB_GH_LOG"
case "$*" in
  "issue list "*) cat "$STUB_ISSUES" ;;
  "label create "*) exit 0 ;;
  "issue create "*)
    title=""; labels=""; body=""
    while [ $# -gt 0 ]; do case "$1" in --title) title="$2"; shift 2 ;; --label) labels="$2"; shift 2 ;; --body) body="$2"; shift 2 ;; *) shift ;; esac; done
    jq --arg t "$title" --arg l "$labels" --arg b "$body" '. + [{title:$t, labels:[$l], body:$b}]' "$STUB_ISSUES" > "$STUB_ISSUES.new" && mv "$STUB_ISSUES.new" "$STUB_ISSUES"
    echo "https://example.invalid/issues/1" ;;
  *) echo "stub gh: unexpected call: $*" >&2; exit 9 ;;
esac
STUB
chmod +x "$base/bin/gh"
export STUB_GH_LOG="$base/gh.log" STUB_ISSUES="$base/issues.json"; echo '[]' > "$STUB_ISSUES"
run_alert() { ( env PATH="$base/bin:$PATH" GH_TOKEN=x REPO=o/r RUN_URL="https://example.invalid/runs/1" TITLES="$1" "$ALERT" ) > "$base/alert-out" 2>&1; }
run_alert "Spend cap reached: anthropic day" || fail "two refused runs raise one alert: the first alert failed: $(cat "$base/alert-out")"
run_alert "Spend cap reached: anthropic day" || fail "the second alert failed: $(cat "$base/alert-out")"
[ "$(jq 'length' "$STUB_ISSUES")" = 1 ] || fail "two refused runs raise one alert: $(jq -c . "$STUB_ISSUES")"
[ "$(jq -r '.[0].labels[0]' "$STUB_ISSUES")" = spend-cap ] || fail "the alert is not labeled spend-cap"
jq -r '.[0].body' "$STUB_ISSUES" | grep -Eq '\$|[0-9]+\.[0-9]{2}| cents' && fail "the alert body carries an amount: $(jq -r '.[0].body' "$STUB_ISSUES")"
run_alert "Spend cap reached: anthropic week" || fail "a different cap did not get its own alert"
[ "$(jq 'length' "$STUB_ISSUES")" = 2 ] || fail "one alert per cap: $(jq -c . "$STUB_ISSUES")"
run_alert "Spend ledger write failed" || fail "the write failed alert was refused"
run_alert "Spend ledger: model without a price" || fail "the unpriced model alert was refused"
[ "$(jq 'length' "$STUB_ISSUES")" = 4 ] || fail "the four titles: $(jq -c . "$STUB_ISSUES")"
if run_alert "Spend cap reached: anthropic day; rm -rf /"; then fail "a title outside the fixed set was accepted"; fi
if run_alert "Anything else"; then fail "an arbitrary title was accepted"; fi
run_alert "" || fail "no titles is not an error"
pass "two refused runs raise one alert"
echo "agent-spend-check tests: all passed"
