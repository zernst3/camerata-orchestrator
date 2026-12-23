#!/usr/bin/env bash
# Shell test for .github/workflows/ui-checks.yml: the shape of the split UI checks and the security
# posture that must hold after it. The gates look this workflow up by its FILE NAME and read the
# run's conclusion, and the workflow keeps its name; the click-throughs run on as many machines as
# the verify job expects; no job may save an Actions cache entry but the build job; nothing is
# pinned by a tag; no secret, no pull_request_target, no stored credentials.
#
#   scripts/test-ui-checks-workflow.sh            # tests .github/workflows/ui-checks.yml
#   scripts/test-ui-checks-workflow.sh <file>     # tests another copy
#
# Reads the file as text (comment lines dropped); leaves nothing behind. Kept to bash 3.2 (macOS).
set -u
here="$(cd "$(dirname "$0")/.." && pwd)"
FILE="${1:-$here/.github/workflows/ui-checks.yml}"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
failures=0
fail() { echo "FAIL: $1" >&2; failures=$((failures + 1)); }

[ -f "$FILE" ] || { echo "FAIL: $FILE does not exist" >&2; exit 1; }
grep -v -E '^[[:space:]]*#' "$FILE" > "$T/code"

grep -q '^name: UI checks (Linux)$' "$T/code" || fail "the workflow is not named 'UI checks (Linux)'"
[ "$(basename "$FILE")" = ui-checks.yml ] || [ -n "${1:-}" ] || fail "the file is not ui-checks.yml"

# Security posture.
grep -q '^permissions:$' "$T/code" && grep -q '^  contents: read$' "$T/code" || fail "no 'permissions: contents: read'"
if grep -n -E '^[[:space:]]+(contents|actions|packages|id-token|pull-requests|issues): +write' "$T/code" > /dev/null; then fail "a job asks for write permission"; fi
if grep -q 'pull_request_target' "$T/code"; then fail "pull_request_target is used"; fi
if grep -q 'secrets\.' "$T/code"; then fail "a secret is used"; fi
checkouts="$(grep -c 'actions/checkout@' "$T/code")"
creds="$(grep -c 'persist-credentials: false' "$T/code")"
[ "$checkouts" -ge 1 ] && [ "$checkouts" = "$creds" ] || fail "${checkouts} checkouts but ${creds} 'persist-credentials: false'"
unpinned="$(grep -E '^[[:space:]]*-?[[:space:]]*uses: ' "$T/code" | grep -v -E 'uses: [^@ ]+@[0-9a-f]{40}( |$)' || true)"
[ -z "$unpinned" ] || fail "an action is not pinned to a full commit SHA: ${unpinned}"

# Which pull requests start it: the click-throughs run against the real server and start the command
# line tool, so all of both is on the list, and so is every script a job runs. A path that is
# missing here lets a broken screen land with no sign.
sed -n '/^  pull_request:$/,/^  push:$/p' "$T/code" | sed -n 's/^ *- "\(.*\)"$/\1/p' > "$T/paths"
[ -s "$T/paths" ] || fail "no list of paths for pull requests"
for path in 'crates/ui/**' 'crates/ui-core/**' 'crates/api-types/**' 'crates/server/src/**' \
  crates/server/Cargo.toml crates/server/build.rs 'crates/cli/**' 'ci/test-image/**' \
  Cargo.toml Cargo.lock rust-toolchain.toml .github/workflows/ui-checks.yml \
  $(grep -oE 'scripts/[A-Za-z0-9_-]+\.(sh|py)' "$T/code" | sort -u); do
  grep -qxF "$path" "$T/paths" || fail "a change to ${path} does not start the checks"
done

# The shards.
shards="$(sed -n 's/^  UI_SHARDS: \([0-9][0-9]*\)$/\1/p' "$T/code")"
matrix="$(sed -n 's/^        shard: \[\(.*\)\]$/\1/p' "$T/code")"
[ -n "$shards" ] || fail "no UI_SHARDS"
want="$(i=1; list=""; while [ "$i" -le "${shards:-0}" ]; do list="${list}${list:+, }$i"; i=$((i + 1)); done; echo "$list")"
[ "$matrix" = "$want" ] || fail "the shard matrix is [${matrix}] but UI_SHARDS is ${shards} (want [${want}])"
grep -q 'Click-throughs (shard \${{ matrix.shard }} of '"${shards}"')' "$T/code" || fail "the shard job name does not say 'of ${shards}'"
grep -q 'fail-fast: false' "$T/code" || fail "a red shard would cancel the others (fail-fast is not off)"
[ "$(grep -c 'runs-on: ubuntu-24.04-arm$' "$T/code")" -ge 3 ] || fail "build, shards and visual do not all run on the arm64 runner"

# Every job has a time limit; never more than four machines at once.
[ "$(grep -c '^    timeout-minutes: ' "$T/code")" -ge 4 ] || fail "a job has no time limit"
grep -q "^  verify:$" "$T/code" || fail "no verify job"
grep -q 'needs: \[build, clickthrough, visual\]' "$T/code" || fail "verify does not wait for the build, the shards and the visual job"
grep -q 'if: \${{ always() }}' "$T/code" || fail "verify does not run when a shard failed or was cancelled"
grep -q 'ui-shard.sh verify' "$T/code" || fail "verify does not run the proof"

# Runner lanes (#1569): every job has a group, and three UI lanes are enough for the four jobs.
[ "$(grep -c '^      queue: max$' "$T/code")" = 4 ] || fail "not every job has a lane group with queue: max (scripts/test-workflow-runner-pool.sh reads them)"

# Reuse, not rebuild; no cache entry from the build output.
if grep -n 'actions/cache/save' "$T/code" > /dev/null; then
  [ "$(grep -c 'actions/cache/save' "$T/code")" = 1 ] || fail "more than one cache save"
fi
if grep -E 'actions/cache@|cache/save' -A3 "$T/code" | grep -q 'ui-build\|target/test-image'; then fail "the build output goes to the Actions cache"; fi
[ "$(grep -c 'ui-build-artifact.sh unpack' "$T/code")" = 2 ] || fail "the shards and the visual job do not all unpack the build output with the size and digest check"
if [ "$(grep -c 'cargo build' "$T/code")" != 1 ]; then fail "the workflow compiles more than once"; fi
grep -q 'retention-days: 1$' "$T/code" || fail "the build output is kept longer than a day"

[ "$(grep -c "find .git -type f -exec touch" "$T/code")" = 3 ] || fail "the build, shard and visual jobs do not all give .git the same old file time (build.rs watches it)"

# Same behaviour: the same checks as before.
grep -q 'scripts/ci-visual-linux.sh' "$T/code" || fail "the visual check is gone"
grep -q 'continue-on-error: true' "$T/code" || fail "the visual check is no longer report only"
for name in visual-linux-baselines visual-diff; do grep -q "name: ${name}$" "$T/code" || fail "the artifact ${name} is gone"; done

if [ "$failures" -ne 0 ]; then
  echo "test-ui-checks-workflow: ${failures} failure(s)" >&2
  exit 1
fi
echo "OK: ui-checks.yml keeps its name, pins its actions, splits the click-throughs over ${shards} machines and proves the union"
