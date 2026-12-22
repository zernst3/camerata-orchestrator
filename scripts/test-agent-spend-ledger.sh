#!/usr/bin/env bash
# script-test-runner: linux
# Tests for the ledger append (scripts/agent-spend-append.sh) and the ledger helpers it shares with the check
# (scripts/agent-spend-lib.sh). The store is a local bare repository standing in for the private ledger.
# Every cap and amount is made up. Kept to bash 3.2.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
. "$here/test-agent-spend-common.sh"
APPEND="$here/agent-spend-append.sh"
LIB="$here/agent-spend-lib.sh"
spend_fixture
export SPEND_PUSH_PAUSE=0

# entries <dir>: every entry file of a fresh clone of the ledger, as one JSON array
entries() { rm -rf "$base/read"; git clone -q "$ledger" "$base/read" 2> /dev/null; find "$base/read/entries" -name '*.json' -type f -exec cat {} + | jq -s '.'; }
run_append() { ( env "$@" "$APPEND" ) > "$base/out" 2>&1; }

# a build's artifact folder: two builder passes, one critic run, numbers only
mk_build_dir() {
  d="$base/agent-out-$1"; rm -rf "$d"; mkdir -p "$d/spend"
  printf 'build 1\ncritic 1\n' > "$d/spend/sessions.txt"
  echo '{"modelUsage":{"claude-sonnet-5-5":{"inputTokens":1000000,"outputTokens":100000,"cacheReadInputTokens":3000000,"cacheCreationInputTokens":200000}}}' > "$d/spend/build-1.json"
  echo '{"modelUsage":{"claude-opus-5-5":{"inputTokens":500000,"outputTokens":50000}}}' > "$d/spend/critic-1.json"
  echo 0 > "$d/exit-code.txt"
}

# every build session is one entry, with its real tokens and a cost from the price table.
# Sonnet: 410 cents (hand worked in test-agent-spend-cost.sh). Opus 5.5 critic: 500,000 input at 4 = 2.00 plus
# 50,000 output at 20 = 1.00, 300 cents.
mk_build_dir a
run_append KIND=build PROVIDER=anthropic MODEL=claude-sonnet-5-5 CRITIC_MODEL=claude-opus-5-5 RUN_ID=9001 RUN_ATTEMPT=1 DIR="$base/agent-out-a" PAID=true \
  || fail "an append of a build failed: $(cat "$base/out")"
e="$(entries)"
[ "$(printf '%s' "$e" | jq 'length')" = 2 ] || fail "one entry per paid session: $(printf '%s' "$e" | jq -c .)"
[ "$(printf '%s' "$e" | jq -r '[.[] | select(.workflow == "build")] | .[0] | "\(.provider) \(.model) \(.auth) \(.cost_cents) \(.tokens.input) \(.tokens.output) \(.tokens.cache_read) \(.tokens.cache_write) \(.run_id) \(.basis)"')" = "anthropic claude-sonnet-5-5 api 410 1000000 100000 3000000 200000 9001 computed" ] \
  || fail "the build entry is wrong: $(printf '%s' "$e" | jq -c .)"
[ "$(printf '%s' "$e" | jq -r '[.[] | select(.workflow == "critic")] | .[0] | "\(.model) \(.cost_cents) \(.basis)"')" = "claude-opus-5-5 300 computed" ] || fail "the critic entry is wrong: $(printf '%s' "$e" | jq -c .)"
printf '%s' "$e" | jq -e 'all(.[]; .ts == '"$SPEND_NOW"' and (.at | type == "string"))' > /dev/null || fail "an entry has no time: $(printf '%s' "$e" | jq -c .)"
pass "an append writes one entry per paid session with real tokens and a priced cost"

# re-running the same append adds nothing (the file names are fixed by run, attempt, workflow and number)
run_append KIND=build PROVIDER=anthropic MODEL=claude-sonnet-5-5 CRITIC_MODEL=claude-opus-5-5 RUN_ID=9001 RUN_ATTEMPT=1 DIR="$base/agent-out-a" PAID=true || fail "the second append failed: $(cat "$base/out")"
[ "$(entries | jq 'length')" = 2 ] || fail "a repeated append doubled the entries"
pass "a repeated append adds nothing"

# a subscription run is recorded as a subscription run
spend_fixture; export SPEND_PUSH_PAUSE=0; mk_build_dir b
run_append KIND=build PROVIDER=anthropic MODEL=claude-sonnet-5-5 CRITIC_MODEL=claude-opus-5-5 RUN_ID=9002 RUN_ATTEMPT=1 DIR="$base/agent-out-b" PAID=true SUBSCRIPTION_AUTH_PRESENT=true || fail "subscription append failed: $(cat "$base/out")"
[ "$(entries | jq -r '[.[].auth] | unique | join(",")')" = subscription ] || fail "a subscription run was written as an api run"

# a killed session is still charged (ruling 4): the session was started (listed) but left no result
spend_fixture; export SPEND_PUSH_PAUSE=0
add_entry anthropic api 3000 3600 700; add_entry anthropic api 1200 7200 701
d="$base/agent-out-k"; mkdir -p "$d/spend"; printf 'build 1\n' > "$d/spend/sessions.txt"; : > "$d/spend/build-1.json"; echo 124 > "$d/exit-code.txt"
run_append KIND=build PROVIDER=anthropic MODEL=claude-sonnet-5-5 CRITIC_MODEL=claude-opus-5-5 RUN_ID=9003 RUN_ATTEMPT=1 DIR="$d" PAID=true || fail "a killed session append failed: $(cat "$base/out")"
[ "$(entries | jq -r '[.[] | select(.run_id == 9003)] | .[0] | "\(.cost_cents) \(.basis)"')" = "3000 charged-max" ] \
  || fail "a killed session is still charged: expected the largest single run (3000), got: $(entries | jq -c '[.[] | select(.run_id == 9003)]')"
# with no history it is charged the daily cap: AGENT_SPEND_CAP_ANTHROPIC_DAY=50 dollars = 5000 cents
spend_fixture; export SPEND_PUSH_PAUSE=0
d="$base/agent-out-k2"; mkdir -p "$d/spend"; printf 'build 1\n' > "$d/spend/sessions.txt"; : > "$d/spend/build-1.json"
run_append KIND=build PROVIDER=anthropic MODEL=claude-sonnet-5-5 CRITIC_MODEL=claude-opus-5-5 RUN_ID=9004 RUN_ATTEMPT=1 DIR="$d" PAID=true || fail "a killed session with no history failed: $(cat "$base/out")"
[ "$(entries | jq -r '.[0] | "\(.cost_cents) \(.basis)"')" = "5000 charged-cap" ] || fail "a killed session with no history is charged the daily cap: $(entries | jq -c .)"
# the largest single run is a whole run (all its sessions), not one session
spend_fixture; export SPEND_PUSH_PAUSE=0
add_entry anthropic api 1000 3600 710 build; add_entry anthropic api 700 3600 710 critic; add_entry anthropic api 1500 3600 711 build
d="$base/agent-out-k3"; mkdir -p "$d/spend"; printf 'build 1\n' > "$d/spend/sessions.txt"; : > "$d/spend/build-1.json"
run_append KIND=build PROVIDER=anthropic MODEL=claude-sonnet-5-5 CRITIC_MODEL=claude-opus-5-5 RUN_ID=9005 RUN_ATTEMPT=1 DIR="$d" PAID=true || fail "$(cat "$base/out")"
[ "$(entries | jq -r '[.[] | select(.run_id == 9005)] | .[0].cost_cents')" = 1700 ] || fail "the largest single run is not summed over its sessions: $(entries | jq -c .)"
# DeepSeek history does not set the Claude charge
spend_fixture; export SPEND_PUSH_PAUSE=0; add_entry openrouter api 99999 3600 720
d="$base/agent-out-k4"; mkdir -p "$d/spend"; printf 'build 1\n' > "$d/spend/sessions.txt"; : > "$d/spend/build-1.json"
run_append KIND=build PROVIDER=anthropic MODEL=claude-sonnet-5-5 CRITIC_MODEL=claude-opus-5-5 RUN_ID=9006 RUN_ATTEMPT=1 DIR="$d" PAID=true || fail "$(cat "$base/out")"
[ "$(entries | jq -r '[.[] | select(.run_id == 9006)] | .[0].cost_cents')" = 5000 ] || fail "the other provider's history set the charge"
pass "a killed session is still charged"

# the job died before it uploaded anything: the missing folder is charged as one session; an unmarked, present folder with no sessions is not
spend_fixture; export SPEND_PUSH_PAUSE=0
run_append KIND=build PROVIDER=anthropic MODEL=claude-sonnet-5-5 CRITIC_MODEL=claude-opus-5-5 RUN_ID=9007 RUN_ATTEMPT=1 DIR="$base/nonexistent-out" PAID= || fail "$(cat "$base/out")"
[ "$(entries | jq 'length')" = 1 ] || fail "a run whose output is missing was not charged: $(entries | jq -c .)"
spend_fixture; export SPEND_PUSH_PAUSE=0
d="$base/agent-out-none"; mkdir -p "$d"; echo 1 > "$d/exit-code.txt"
run_append KIND=build PROVIDER=anthropic MODEL=claude-sonnet-5-5 CRITIC_MODEL=claude-opus-5-5 RUN_ID=9008 RUN_ATTEMPT=1 DIR="$d" PAID= || fail "$(cat "$base/out")"
[ "$(entries | jq 'length')" = 0 ] || fail "a run that never started a session was charged: $(entries | jq -c .)"
# a withheld output (the key scan hit) is charged too
spend_fixture; export SPEND_PUSH_PAUSE=0
d="$base/agent-out-w"; mkdir -p "$d"; echo found > "$d/withheld.txt"; echo '{"modelUsage":{"sum":{"inputTokens":5}}}' > "$d/result.json"
run_append KIND=build PROVIDER=anthropic MODEL=claude-sonnet-5-5 CRITIC_MODEL=claude-opus-5-5 RUN_ID=9009 RUN_ATTEMPT=1 DIR="$d" PAID=true || fail "$(cat "$base/out")"
[ "$(entries | jq -r '.[0].basis')" = charged-cap ] || fail "a withheld run was not charged: $(entries | jq -c .)"
pass "a run whose output is missing or withheld is charged, one that never started a session is not"

# a session that reports a model with no row is charged per ruling 4 and raises the alert
spend_fixture; export SPEND_PUSH_PAUSE=0; mk_build_dir u
echo '{"modelUsage":{"claude-sonnet-5-5":{"inputTokens":10},"claude-surprise-1":{"inputTokens":10}}}' > "$base/agent-out-u/spend/build-1.json"
export GITHUB_OUTPUT="$base/gh-output"; : > "$GITHUB_OUTPUT"
run_append KIND=build PROVIDER=anthropic MODEL=claude-sonnet-5-5 CRITIC_MODEL=claude-opus-5-5 RUN_ID=9010 RUN_ATTEMPT=1 DIR="$base/agent-out-u" PAID=true || fail "$(cat "$base/out")"
[ "$(entries | jq -r '[.[] | select(.workflow == "build")] | .[0].basis')" = charged-cap ] || fail "a session with an unpriced model was priced: $(entries | jq -c .)"
grep -qF "spend_alerts=Spend ledger: model without a price" "$GITHUB_OUTPUT" || fail "no alert for the unpriced model: $(cat "$GITHUB_OUTPUT")"
unset GITHUB_OUTPUT
pass "a session on a model with no price row is charged and raises the alert"

# a review: one entry per session result; pre-review is a DeepSeek run
spend_fixture; export SPEND_PUSH_PAUSE=0
d="$base/review-out"; mkdir -p "$d"
echo '{"modelUsage":{"claude-opus-5-5":{"inputTokens":1000000,"outputTokens":100000}}}' > "$d/result-1.json"
echo '{"modelUsage":{"claude-opus-5-5":{"inputTokens":1000000}}}' > "$d/result-2.json"
echo 0 > "$d/exit-code.txt"
run_append KIND=review PROVIDER=anthropic MODEL=claude-opus-5-5 RUN_ID=9020 RUN_ATTEMPT=1 DIR="$d" || fail "a review append failed: $(cat "$base/out")"
# 1,000,000 input at 4 = 4.00 plus 100,000 output at 20 = 2.00: 600 cents; the second 400
[ "$(entries | jq -r '[.[] | "\(.workflow) \(.cost_cents)"] | sort | join(",")')" = "paid-review 400,paid-review 600" ] || fail "review entries: $(entries | jq -c .)"
spend_fixture; export SPEND_PUSH_PAUSE=0
echo '{"modelUsage":{"deepseek/deepseek-v4.1-flash-1214":{"inputTokens":1000000}}}' > "$d/result-1.json"; rm -f "$d/result-2.json"
run_append KIND=review PROVIDER=openrouter MODEL=deepseek/deepseek-v4.1-flash-1214 RUN_ID=9021 RUN_ATTEMPT=1 DIR="$d" || fail "a pre-review append failed: $(cat "$base/out")"
# 1,000,000 input at 0.034 = 0.034 dollars, rounded up to 4 cents
[ "$(entries | jq -r '.[0] | "\(.workflow) \(.provider) \(.cost_cents)"')" = "pre-review openrouter 4" ] || fail "pre-review entry: $(entries | jq -c .)"
pass "a review run writes one entry per session"

# two concurrent appends keep both entries: two clones of the bare repository; the second push is rejected,
# retried after a rebase, and both entries are on main
spend_fixture; export SPEND_PUSH_PAUSE=0
for n in 1 2; do
  git clone -q "$ledger" "$base/c$n" 2> /dev/null
  ( cd "$base/c$n" && git config user.name t && git config user.email t@e.invalid \
    && echo "{\"v\":1,\"ts\":$SPEND_NOW,\"provider\":\"anthropic\",\"auth\":\"api\",\"cost_cents\":$n,\"run_id\":$n,\"attempt\":1}" > "entries/$n-1-build-1.json" \
    && git add -A && git commit -q -m "entry $n" )
done
( cd "$base/c1" && git push -q origin HEAD:main )
# the lib's push, on the second clone, whose push is now behind
out="$( . "$LIB"; spend_ledger_push_retry "$base/c2" 2>&1 )" || fail "two concurrent appends keep both entries: the retry failed: $out"
printf '%s' "$out" | grep -q 'retrying' || fail "the second push was not rejected and retried: $out"
[ "$(entries | jq -r '[.[].run_id] | sort | join(",")')" = "1,2" ] || fail "two concurrent appends keep both entries: $(entries | jq -c .)"
# and for real: six appends at once through the script
spend_fixture; export SPEND_PUSH_PAUSE=0
i=0; while [ "$i" -lt 6 ]; do
  i=$((i + 1)); mk_build_dir "p$i"
  ( env KIND=build PROVIDER=anthropic MODEL=claude-sonnet-5-5 CRITIC_MODEL=claude-opus-5-5 RUN_ID=$((9100 + i)) RUN_ATTEMPT=1 DIR="$base/agent-out-p$i" PAID=true SPEND_PUSH_ATTEMPTS=30 "$APPEND" > "$base/par-$i.out" 2>&1 ) &
done
wait
[ "$(entries | jq 'length')" = 12 ] || fail "six concurrent appends of two sessions each kept $(entries | jq 'length') entries: $(cat "$base"/par-*.out)"
[ "$(entries | jq '[.[].run_id] | unique | length')" = 6 ] || fail "a run's entries were lost"
# a rebase never drops or rewrites another run's entry: the history only grows
[ "$(git -C "$base/read" log --format=%s | grep -c 'drop')" = 0 ] || fail "unexpected history"
pass "two concurrent appends keep both entries"

# a failed append fails red and raises the write failed alert; the push is bounded
spend_fixture; export SPEND_PUSH_PAUSE=0; mk_build_dir f
printf '#!/bin/sh\necho "no" >&2\nexit 1\n' > "$ledger/hooks/pre-receive"; chmod +x "$ledger/hooks/pre-receive"
export GITHUB_OUTPUT="$base/gh-output"; : > "$GITHUB_OUTPUT"
if run_append KIND=build PROVIDER=anthropic MODEL=claude-sonnet-5-5 CRITIC_MODEL=claude-opus-5-5 RUN_ID=9200 RUN_ATTEMPT=1 DIR="$base/agent-out-f" PAID=true SPEND_PUSH_ATTEMPTS=3; then fail "a failed append passed"; fi
grep -qF "spend_alerts=Spend ledger write failed" "$GITHUB_OUTPUT" || fail "no write failed alert: $(cat "$GITHUB_OUTPUT")"
[ "$(grep -c 'retrying' "$base/out")" -le 3 ] || fail "the retries are not bounded: $(cat "$base/out")"
# a ledger that cannot be cloned at all fails the same way
: > "$GITHUB_OUTPUT"
if run_append KIND=build PROVIDER=anthropic MODEL=claude-sonnet-5-5 CRITIC_MODEL=claude-opus-5-5 RUN_ID=9201 RUN_ATTEMPT=1 DIR="$base/agent-out-f" PAID=true SPEND_LEDGER_REMOTE="$base/nope.git"; then fail "an append to a missing ledger passed"; fi
grep -qF "Spend ledger write failed" "$GITHUB_OUTPUT" || fail "no alert for the missing ledger"
# no key, no append
: > "$GITHUB_OUTPUT"
if run_append KIND=build PROVIDER=anthropic MODEL=claude-sonnet-5-5 CRITIC_MODEL=claude-opus-5-5 RUN_ID=9202 RUN_ATTEMPT=1 DIR="$base/agent-out-f" PAID=true SPEND_LEDGER_DEPLOY_KEY=; then fail "an append with no key passed"; fi
unset GITHUB_OUTPUT
grep -q 'made-up-key-text' "$base/out" && fail "the key was printed"
[ -z "$(find "$RUNNER_TEMP" -type f 2> /dev/null | head -n 1)" ] || fail "the key file outlived the append"
pass "a failed append fails the run and raises the alert"

# the key file is mode 600 while it exists, ssh is told to use only that identity and a pinned host key
. "$LIB"
spend_key_setup
[ "$(stat -c %a "$SPEND_KEY_FILE" 2> /dev/null || stat -f %Lp "$SPEND_KEY_FILE")" = 600 ] || fail "the key file is not mode 600"
case "$GIT_SSH_COMMAND" in *"IdentitiesOnly=yes"*"StrictHostKeyChecking=yes"*) ;; *"StrictHostKeyChecking=yes"*"IdentitiesOnly=yes"*) ;; *) fail "ssh options: $GIT_SSH_COMMAND" ;; esac
case "$GIT_SSH_COMMAND" in *StrictHostKeyChecking=no*) fail "host key checking is off" ;; esac
grep -q '^github.com ssh-ed25519 ' "$SPEND_KNOWN_HOSTS" || fail "no pinned GitHub host key"
spend_key_cleanup
[ ! -e "$SPEND_KEY_FILE" ] || fail "the key file was not removed"
pass "the deploy key is a mode 600 file used with IdentitiesOnly and a pinned host key, then removed"
# collect: the warm loop lists every claude call before it runs; collect writes numbers-only files for them, an empty file for a
# call that left no result, and no cost figure
spend_fixture; export SPEND_PUSH_PAUSE=0
c="$base/collect"; mkdir -p "$c/loop" "$c/work"
printf 'build 1\ncritic 1\nbuild 2\n' > "$c/loop/sessions.txt"
echo '{"total_cost_usd":9.99,"result":"SECRET_TEXT","usage":{"input_tokens":5,"output_tokens":6,"cache_read_input_tokens":0,"cache_creation_input_tokens":0},"modelUsage":{"claude-sonnet-5-5":{"inputTokens":7,"outputTokens":8,"cacheReadInputTokens":9,"cacheCreationInputTokens":10,"costUSD":9.99}}}' > "$c/agent-result.json.pass1"
echo '{"modelUsage":{"claude-opus-5-5":{"inputTokens":1}},"total_cost_usd":1}' > "$c/loop/critic-result-1.json"
# build 2 left no result file at all (killed)
( cd "$c/work" && git init -q . && git config user.name t && git config user.email t@e.invalid && git commit -q --allow-empty -m s \
  && env ISSUE=1 RUN_ID=2 START_SHA="$(git rev-parse HEAD)" OUT="$c/out" RESULT_JSON="$c/agent-result.json" LOOP_DIR="$c/loop" "$here/agent-build-collect.sh" > /dev/null 2>&1 ) || fail "collect failed"
[ "$(cat "$c/out/spend/sessions.txt")" = "$(printf 'build 1\ncritic 1\nbuild 2')" ] || fail "collect: the session list is wrong: $(cat "$c/out/spend/sessions.txt")"
[ "$(jq -r '.modelUsage["claude-sonnet-5-5"].inputTokens' "$c/out/spend/build-1.json")" = 7 ] || fail "collect: tokens lost: $(cat "$c/out/spend/build-1.json")"
[ ! -s "$c/out/spend/build-2.json" ] || fail "collect: a killed call has a non-empty file"
[ -f "$c/out/spend/build-2.json" ] || fail "collect: a killed call has no file at all"
grep -rqiE 'cost|9\.99|SECRET_TEXT' "$c/out/spend" && fail "collect: a cost figure or text reached the spend files: $(cat "$c/out/spend/build-1.json")"
# and the append reads it: two priced sessions, one charged
run_append KIND=build PROVIDER=anthropic MODEL=claude-sonnet-5-5 CRITIC_MODEL=claude-opus-5-5 RUN_ID=9300 RUN_ATTEMPT=1 DIR="$c/out" PAID=true || fail "$(cat "$base/out")"
[ "$(entries | jq -r '[.[] | "\(.workflow)-\(.basis)"] | sort | join(",")')" = "build-charged-cap,build-computed,critic-computed" ] || fail "collect to append: $(entries | jq -c .)"
pass "collect writes numbers-only session files and the append reads them"

# the owner report is read-only, prints dollars to the owner's terminal and is never run by a workflow
spend_fixture
add_entry anthropic api 4000 3600 901; add_entry anthropic api 1250 200000 902; add_entry openrouter api 7 60 903; add_entry anthropic subscription 0 60 904
tip="$(ledger_tip)"
out="$("$here/spend-ledger-report.sh" 2>&1)" || fail "the owner report failed: $out"
printf '%s\n' "$out" | grep -q '^anthropic: last 24 hours \$40.00 (1 sessions), last 7 days \$52.50, largest single run in 7 days \$40.00' || fail "the owner report is wrong: $out"
printf '%s\n' "$out" | grep -q '^openrouter: last 24 hours \$0.07' || fail "the owner report lacks openrouter: $out"
printf '%s\n' "$out" | grep -q 'subscription sessions in the last 24 hours: 1' || fail "the owner report lacks the subscription count: $out"
[ "$(ledger_tip)" = "$tip" ] || fail "the owner report wrote to the ledger"
grep -rq 'spend-ledger-report' "$repo_root/.github" && fail "a workflow runs the owner report"
pass "the owner report prints the window totals and writes nothing"
echo "agent-spend-ledger tests: all passed"
