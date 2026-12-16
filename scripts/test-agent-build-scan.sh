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

git checkout -q agent/7-555; git reset -q --hard "$START"; git checkout -q -B agent/7-555 "$START"; echo clean >> f; git commit -q -am agent

# raw objects: a binary file with a NUL byte, a file with the -diff attribute, a committer name
fresh_out; printf 'a\0%s\0b' "$KEY" > blob.bin; git add blob.bin; git commit -q -m bin
check_withheld "NUL byte file"; git reset -q --hard HEAD~1
fresh_out; echo '*.dat -diff' > .gitattributes; echo "k=$KEY" > x.dat; git add .gitattributes x.dat; git commit -q -m attr
check_withheld "-diff attribute file"; git reset -q --hard HEAD~1
fresh_out; echo more >> f; GIT_COMMITTER_NAME="$KEY" git commit -q -am named
check_withheld "committer name"; git reset -q --hard HEAD~1

# the withheld exit-code and start-sha files hold validated values only
fresh_out; echo "zzz $KEY" > "$base/out/exit-code.txt"; echo "not a sha" > "$base/out/start-sha.txt"; echo "$KEY" >> "$base/out/pr-summary.md"
scan && fail "leak not detected (validated files)"
[ "$(cat "$base/out/exit-code.txt")" = 999 ] || fail "exit code not validated"
[ ! -s "$base/out/start-sha.txt" ] || fail "start sha not validated"
fresh_out; echo "$KEY" >> "$base/out/pr-summary.md"; scan && fail "leak not detected (valid files)"
[ "$(cat "$base/out/exit-code.txt")" = 0 ] || fail "valid exit code lost"
[ "$(cat "$base/out/start-sha.txt")" = "$START" ] || fail "valid start sha lost"

# a trailing newline or carriage return on the secret must not defeat the scan
fresh_out; echo "leak $KEY" >> "$base/out/pr-summary.md"
if scan "$KEY"$'\n'; then fail "key with a trailing newline not detected"; fi
fresh_out; echo "leak $KEY" >> "$base/out/pr-summary.md"
if scan "$KEY"$'\r\n'; then fail "key with a trailing CRLF not detected"; fi

# explicit outputs: clean=true on a clean run, withheld=true after a withhold, nothing when it dies
export GITHUB_OUTPUT="$base/gh-output"
: > "$GITHUB_OUTPUT"; fresh_out; scan || fail "clean refused (outputs)"
grep -qx 'clean=true' "$GITHUB_OUTPUT" || fail "no clean=true output"
: > "$GITHUB_OUTPUT"; fresh_out; echo "$KEY" >> "$base/out/pr-summary.md"; scan && fail "leak accepted (outputs)"
grep -qx 'withheld=true' "$GITHUB_OUTPUT" || fail "no withheld=true output"
grep -q 'clean=true' "$GITHUB_OUTPUT" && fail "clean=true after a withhold" || true

# fail closed: a grep error and a git failure are hits, never a clean pass
mkdir "$base/badbin"; printf '#!/bin/sh\nexit 2\n' > "$base/badbin/grep"; chmod +x "$base/badbin/grep"
: > "$GITHUB_OUTPUT"; fresh_out
badpath="$base/badbin:$PATH"
if PATH="$badpath" SCAN_SECRET="$KEY" "$SCAN" "$base/out" "$START" refs/heads/agent/7-555 > "$base/scan.out" 2>&1; then fail "a grep error read as clean"; fi
[ -f "$base/out/withheld.txt" ] || fail "grep error: not withheld"
grep -q 'clean=true' "$GITHUB_OUTPUT" && fail "grep error: clean output" || true
fresh_out
if SCAN_SECRET="$KEY" "$SCAN" "$base/out" "$START" refs/heads/agent/7-555 "$base/not-a-repo" > "$base/scan.out" 2>&1; then fail "a git failure read as clean"; fi
[ -f "$base/out/withheld.txt" ] || fail "git failure: not withheld"
unset GITHUB_OUTPUT
# no agent branch at all (the agent made no commit): nothing to scan, still clean
fresh_out
SCAN_SECRET="$KEY" "$SCAN" "$base/out" "$START" refs/heads/agent/9-999 > "$base/scan.out" 2>&1 || fail "missing branch refused: $(cat "$base/scan.out")"

# a refs/replace ref that hides a key blob from cat-file but not from the bundle
fresh_out; echo "k=$KEY" > r.txt; git add r.txt; git commit -q -m replaced
KEYBLOB="$(git rev-parse HEAD:r.txt)"; HARMLESS="$(echo harmless | git hash-object -w --stdin)"
git replace "$KEYBLOB" "$HARMLESS"
check_withheld "replaced key blob"
git replace -d "$KEYBLOB" > /dev/null; git reset -q --hard HEAD~1

# a symlink in the output folder that points at a file holding the key
fresh_out; echo "secret $KEY" > "$base/outside.txt"; ln -s "$base/outside.txt" "$base/out/link.txt"
check_withheld "symlink to a key file"
[ ! -e "$base/out/link.txt" ] || fail "symlink survived the withhold"
[ -f "$base/outside.txt" ] || fail "the withhold deleted the symlink target"

# the withheld marker says which case it was
fresh_out; echo "$KEY" >> "$base/out/pr-summary.md"; scan >/dev/null || true
[ "$(cat "$base/out/withheld.txt")" = found ] || fail "withheld marker should say found"
fresh_out; if SCAN_SECRET=short "$SCAN" "$base/out" "$START" refs/heads/agent/7-555 > "$base/scan.out" 2>&1; then fail "short key accepted"; fi
[ "$(cat "$base/out/withheld.txt")" = unfinished ] || fail "withheld marker should say unfinished"

# a withhold that cannot empty the folder emits nothing, so the upload stays blocked (needs a non-root user)
if [ "$(id -u)" -ne 0 ]; then
  export GITHUB_OUTPUT="$base/gh-output3"; : > "$GITHUB_OUTPUT"
  fresh_out; echo "$KEY" >> "$base/out/pr-summary.md"
  mkdir "$base/out/locked"; echo x > "$base/out/locked/f"; chmod 555 "$base/out/locked"
  if scan; then fail "partial withhold accepted"; fi
  grep -q 'withheld=true' "$GITHUB_OUTPUT" && fail "withheld=true emitted with files left" || true
  grep -q 'clean=true' "$GITHUB_OUTPUT" && fail "clean=true emitted with files left" || true
  chmod 755 "$base/out/locked"
  unset GITHUB_OUTPUT
fi

# two secrets: SCAN_SECRET_2 (the OpenRouter key) is scanned too; an empty one matches nothing
KEY2="sk-or-v1-FAKEOTHERKEY-9876543210fedcba"
scan2() { SCAN_SECRET="${1-$KEY}" SCAN_SECRET_2="${2-$KEY2}" "$SCAN" "$base/out" "$START" refs/heads/agent/7-555 > "$base/scan.out" 2>&1; }
fresh_out; scan2 || fail "clean output refused with two secrets: $(cat "$base/scan.out")"
[ -f "$base/out/agent.bundle" ] || fail "two secrets: clean files removed"
fresh_out; echo "leak $KEY2" >> "$base/out/pr-summary.md"
if scan2; then fail "second key not detected"; fi
grep -qF -- "$KEY2" "$base/scan.out" && fail "the scan printed the second key" || true
[ -f "$base/out/withheld.txt" ] || fail "second key: no withheld marker"
fresh_out; echo "leak $KEY" >> "$base/out/pr-summary.md"
if scan2; then fail "first key not detected with two secrets"; fi
fresh_out; echo "leak $KEY2" >> "$base/out/pr-summary.md"
if scan2 "" "$KEY2"; then fail "second key not detected with an empty first secret"; fi
fresh_out; echo "ordinary text" >> "$base/out/pr-summary.md"
scan2 "$KEY" "" || fail "an empty second secret broke a clean scan: $(cat "$base/scan.out")"
fresh_out; echo "ordinary text" >> "$base/out/pr-summary.md"
scan2 "" "$KEY2" || fail "an empty first secret broke a clean scan: $(cat "$base/scan.out")"
fresh_out; if scan2 "" ""; then fail "two empty secrets accepted"; fi
fresh_out; if scan2 "$KEY" "short"; then fail "a short second secret accepted"; fi
fresh_out; git checkout -q agent/7-555; echo "t=$KEY2" >> f; git commit -q -am leak2
if scan2; then fail "second key in a commit not detected"; fi
git reset -q --hard HEAD~1

# fail closed: no key to scan for
fresh_out; if scan ""; then fail "empty key accepted"; fi

echo "agent-build-scan tests passed in $base"
