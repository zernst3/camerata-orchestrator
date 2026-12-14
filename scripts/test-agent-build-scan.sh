#!/usr/bin/env bash
# Shell test for agent-build-scan.sh: the key scan that runs before any artifact upload. A fake
# key stands in. Covers: clean output passes untouched; the key in the summary, in the result
# JSON, in the stderr tail or in a commit withholds everything but a numbers-only usage file, fails,
# and never prints the key; an empty key fails closed. Leaves the temp folder.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
SCAN="$here/agent-build-scan.sh"
base="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/agent-scan-test.XXXXXX")" && pwd -P)"
fail() { echo "FAIL: $1" >&2; exit 1; }
KEY="sk-ant-FAKEKEY-0123456789abcdef"

git init -q "$base/repo"; cd "$base/repo"
git config user.email t@example.test; git config user.name t
echo a > f; git add f; git commit -q -m one
START="$(git rev-parse HEAD)"
git checkout -q -b agent/7-555; echo clean >> f; git commit -q -am agent

fresh_out() {
  rm -rf "$base/out"; mkdir "$base/out"
  echo "Did the thing." > "$base/out/pr-summary.md"
  echo "warning: nothing" > "$base/out/stderr.txt"
  echo 0 > "$base/out/exit-code.txt"; echo "$START" > "$base/out/start-sha.txt"
  echo bundle-bytes > "$base/out/agent.bundle"
  cat > "$base/out/result.json" <<'JSON'
{"subtype":"success","num_turns":3,"total_cost_usd":0.5,"result":"RESULT_TEXT",
 "usage":{"input_tokens":1,"output_tokens":2,"cache_read_input_tokens":3,"cache_creation_input_tokens":4},
 "modelUsage":{"m":{"inputTokens":10,"outputTokens":20,"cacheReadInputTokens":30,"cacheCreationInputTokens":40,"costUSD":0.5}}}
JSON
}
scan() { SCAN_SECRET="${1-$KEY}" "$SCAN" "$base/out" "$START" refs/heads/agent/7-555 > "$base/scan.out" 2>&1; }
no_key_printed() { grep -qF -- "$KEY" "$base/scan.out" && fail "the scan printed the key" || true; }

# clean: passes, nothing removed
fresh_out; scan || fail "clean output refused: $(cat "$base/scan.out")"
[ -f "$base/out/agent.bundle" ] && [ -f "$base/out/pr-summary.md" ] || fail "clean files removed"
[ ! -e "$base/out/withheld.txt" ] || fail "clean run marked withheld"
no_key_printed

# the key in each place
check_withheld() { # label
  if scan; then fail "$1: key not detected"; fi
  no_key_printed
  [ -f "$base/out/withheld.txt" ] || fail "$1: no withheld marker"
  [ ! -e "$base/out/agent.bundle" ] && [ ! -e "$base/out/pr-summary.md" ] && [ ! -e "$base/out/stderr.txt" ] || fail "$1: files still present"
  [ -f "$base/out/exit-code.txt" ] && [ -f "$base/out/start-sha.txt" ] || fail "$1: exit code or start sha lost"
  grep -rqF -- "$KEY" "$base/out" && fail "$1: key survived in the output folder" || true
  grep -q RESULT_TEXT "$base/out/result.json" && fail "$1: free text survived in result.json" || true
  [ "$(jq -r '.usage.output_tokens' "$base/out/result.json")" = 2 ] || fail "$1: usage numbers lost"
  [ "$(jq -r '.modelUsage.sum.outputTokens' "$base/out/result.json")" = 20 ] || fail "$1: model usage numbers lost"
  [ "$(jq -r '.total_cost_usd' "$base/out/result.json")" = 0.5 ] || fail "$1: cost lost"
}
fresh_out; echo "leak $KEY" >> "$base/out/pr-summary.md"; check_withheld "summary"
fresh_out; sed -i.bak "s/RESULT_TEXT/$KEY/" "$base/out/result.json"; rm -f "$base/out/result.json.bak"; check_withheld "result json"
fresh_out; echo "$KEY" >> "$base/out/stderr.txt"; check_withheld "stderr"
fresh_out; git checkout -q agent/7-555; echo "token=$KEY" >> f; git commit -q -am leak
check_withheld "commit"
git reset -q --hard HEAD~1

# fail closed: no key to scan for
fresh_out; if scan ""; then fail "empty key accepted"; fi

echo "agent-build-scan tests passed in $base"
