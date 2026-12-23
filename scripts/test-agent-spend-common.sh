#!/usr/bin/env bash
# Shared fixtures for the spend cap tests (scripts/test-agent-spend-*.sh). SOURCED, not run.
#
# A local bare repository stands in for the private ledger, so no test ever touches the real one.
# Every cap and every amount here is made up. Time is fixed through SPEND_NOW_EPOCH.
# Kept to bash 3.2.

SPEND_NOW=1800000000
export SPEND_NOW_EPOCH="$SPEND_NOW"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd "$here/.." && pwd)"
fail() { echo "FAIL: $1" >&2; exit 1; }
pass() { echo "ok: $1"; }

# A bare ledger (branch main, one placeholder commit) in <dir>, and the environment that points the spend scripts at it
# with made-up caps and a made-up key. Sets $ledger.
spend_ledger_env() { # <dir>
  ledger="$1/ledger.git"
  git init -q --bare -b main "$ledger"
  local seed="$1/seed"
  git clone -q "$ledger" "$seed" 2> /dev/null
  ( cd "$seed" && git config user.name t && git config user.email t@example.invalid \
    && mkdir entries && : > entries/.gitkeep && git add -A && git commit -q -m seed && git push -q origin HEAD:main )
  rm -rf "$seed"
  export SPEND_LEDGER_REMOTE="$ledger"
  export SPEND_LEDGER_DEPLOY_KEY="made-up-key-text-not-a-real-key"
  export AGENT_SPEND_CAP_ANTHROPIC_DAY=50 AGENT_SPEND_CAP_ANTHROPIC_WEEK=120
  export AGENT_SPEND_CAP_OPENROUTER_DAY=20 AGENT_SPEND_CAP_OPENROUTER_WEEK=60
  export AGENT_SUBSCRIPTION_REVIEW_CAP=25
  export SUBSCRIPTION_AUTH_PRESENT=false
}

# A fresh temp folder $base with a ledger, and RUNNER_TEMP inside it.
spend_fixture() {
  base="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/agent-spend-test.XXXXXX")" && pwd -P)"
  spend_ledger_env "$base"
  export RUNNER_TEMP="$base/runner-temp"; mkdir -p "$RUNNER_TEMP"
  unset GITHUB_OUTPUT
}

# add_entry <provider> <auth> <cost cents> <age in seconds> <run id> [workflow] [basis, default computed]
# Writes one ledger entry straight into the bare repository.
add_entry() {
  local work="$base/add-$$-$RANDOM"
  git clone -q "$ledger" "$work" 2> /dev/null
  jq -n --arg p "$1" --arg a "$2" --argjson c "$3" --argjson age "$4" --arg r "$5" --arg w "${6:-build}" --arg b "${7:-computed}" --argjson now "$SPEND_NOW" \
    '{v:1, ts:($now - $age), workflow:$w, provider:$p, model:"m", auth:$a, run_id:($r|tonumber), attempt:1,
      tokens:{input:1,output:1,cache_read:0,cache_write:0}, cost_cents:$c, basis:$b}' \
    > "$work/entries/$5-1-${6:-build}-$RANDOM.json"
  ( cd "$work" && git config user.name t && git config user.email t@example.invalid && git add -A && git commit -q -m add && git push -q origin HEAD:main )
  rm -rf "$work"
}

# The ledger's main tip, to prove a refusal wrote nothing.
ledger_tip() { git -C "$ledger" rev-parse main; }

# iso <epoch>: the UTC time the way the check prints it.
iso() { jq -nr --argjson t "$1" '$t | todate'; }
