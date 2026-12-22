#!/usr/bin/env bash
# script-test-runner: linux
# Shell test for scripts/ci-install-pinned-claude.sh, the step of the "Isolation test" job of
# .github/workflows/script-tests.yml that installs the Claude Code of the workflows' pin. `npm` is a
# stub on PATH, so nothing is downloaded. Cases: the pin is read from the workflow; a pin that is not
# an exact version (a range, a tag, a prefix, a prerelease, empty, absent, two of them) is refused
# before npm runs; npm runs once with --prefix, --ignore-scripts and the exact package spec; a
# Claude Code that reports another version is refused; the path is written to GITHUB_ENV.
#   scripts/test-ci-install-pinned-claude.sh             # tests scripts/ci-install-pinned-claude.sh
#   scripts/test-ci-install-pinned-claude.sh <script>    # tests another copy
# Bash 3.2.
set -u
SCRIPT="${1:-$(cd "$(dirname "$0")" && pwd)/ci-install-pinned-claude.sh}"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
failures=0
fail() {
  echo "FAIL [$scenario]: $1" >&2
  echo "--- output ---" >&2
  cat "$T/out" >&2 2>/dev/null
  echo "--------------" >&2
  failures=$((failures + 1))
}

mkdir -p "$T/bin"
# The npm stub: records its arguments, then lays out <prefix>/node_modules/.bin/claude, which reports
# the version in STUB_CLAUDE_VERSION. `npm` fails when STUB_NPM_FAIL is set.
cat > "$T/bin/npm" <<'STUB'
#!/usr/bin/env bash
echo "$*" >> "$STUB_LOG"
[ -z "${STUB_NPM_FAIL:-}" ] || exit 1
prefix=""
while [ "$#" -gt 0 ]; do
  [ "$1" = "--prefix" ] && prefix="$2"
  shift
done
pkg="$prefix/node_modules/@anthropic-ai/claude-code"
mkdir -p "$pkg" "$prefix/node_modules/.bin"
# As the real package: .bin/claude does not run until install.cjs (its postinstall) has run.
printf '#!/bin/sh\necho "claude is not installed" >&2\nexit 1\n' > "$prefix/node_modules/.bin/claude"
chmod +x "$prefix/node_modules/.bin/claude"
cat > "$pkg/install.cjs" <<JS
require("fs").writeFileSync("$prefix/node_modules/.bin/claude", '#!/bin/sh\necho "$STUB_CLAUDE_VERSION (Claude Code)"\n', { mode: 0o755 });
require("fs").appendFileSync("$STUB_LOG", "install.cjs ran\n");
JS
STUB
chmod +x "$T/bin/npm"

# run <scenario> <pin line or empty for none> <claude version> [extra env...]
run() {
  scenario="$1"; pinline="$2"; shift 2
  local cv="$1"; shift
  rm -rf "$T/prefix" "$T/npm.log" "$T/genv"
  : > "$T/genv"
  printf 'env:\n%s\n' "$pinline" > "$T/wf.yml"
  env PATH="$T/bin:$PATH" STUB_LOG="$T/npm.log" STUB_CLAUDE_VERSION="$cv" GITHUB_ENV="$T/genv" "$@" \
    bash "$SCRIPT" "$T/wf.yml" "$T/prefix" > "$T/out" 2>&1 < /dev/null
  status=$?
}
npm_runs() { if [ -f "$T/npm.log" ]; then grep -c '^install --prefix' "$T/npm.log" || true; else echo 0; fi; }

# 1. An exact pin: npm runs once with the exact spec, --prefix and --ignore-scripts; GITHUB_ENV names the binary.
run exact '  CLAUDE_CODE_VERSION: "2.1.345"' 2.1.345
[ "$status" -eq 0 ] || fail "exit $status for an exact pin, want 0"
[ "$(grep -c '^install --prefix' "$T/npm.log")" -eq 1 ] || fail "npm did not run exactly once"
[ "$(grep -c '^install.cjs ran' "$T/npm.log")" -eq 1 ] || fail "the package's install.cjs did not run exactly once"
grep -q -- '--prefix '"$T"'/prefix' "$T/npm.log" || fail "npm did not get --prefix <the new folder>"
grep -q -- '--ignore-scripts' "$T/npm.log" || fail "npm did not get --ignore-scripts"
grep -q -- '@anthropic-ai/claude-code@2.1.345$' "$T/npm.log" || fail "npm did not get the exact package spec"
grep -q -- '--global\| -g' "$T/npm.log" && fail "npm installed globally"
grep -qxF "CLAUDE_BIN=$T/prefix/node_modules/.bin/claude" "$T/genv" || fail "GITHUB_ENV does not name the installed claude"

# 2. Pins that are not an exact version are refused, and npm never runs.
for bad in 'latest' '^2.1.345' '~2.1.345' '2.1' '2' '2.1.x' '>=2.1.345' '2.1.345-beta.1' '2.1.345 ' 'v2.1.345' '2.1.345 || 3' '' '*' '02.1.345'; do
  run "not-exact[$bad]" "  CLAUDE_CODE_VERSION: \"$bad\"" 2.1.345
  [ "$status" -ne 0 ] || fail "exit 0 for the pin '$bad'"
  [ "$(npm_runs)" -eq 0 ] || fail "npm ran for the pin '$bad'"
  [ ! -e "$T/prefix" ] || fail "a folder was made for the pin '$bad'"
done

# 3. No pin line, and two pin lines, are refused.
run no-pin '  OTHER: "1"' 2.1.345
[ "$status" -ne 0 ] || fail "exit 0 with no CLAUDE_CODE_VERSION line"
[ "$(npm_runs)" -eq 0 ] || fail "npm ran with no pin"
run two-pins '  CLAUDE_CODE_VERSION: "2.1.345"
  CLAUDE_CODE_VERSION: "2.1.346"' 2.1.345
[ "$status" -ne 0 ] || fail "exit 0 with two CLAUDE_CODE_VERSION lines"
[ "$(npm_runs)" -eq 0 ] || fail "npm ran with two pins"

# 4. The installed claude reports another version: refused.
run wrong-version '  CLAUDE_CODE_VERSION: "2.1.345"' 2.1.999
[ "$status" -ne 0 ] || fail "exit 0 although claude reports 2.1.999 for the pin 2.1.345"
grep -q "CLAUDE_BIN" "$T/genv" && fail "GITHUB_ENV names a claude that reports the wrong version"
# A prefix match is not a match (2.1.3450 is not 2.1.345).
run prefix-version '  CLAUDE_CODE_VERSION: "2.1.345"' 2.1.3450
[ "$status" -ne 0 ] || fail "exit 0 although claude reports 2.1.3450 for the pin 2.1.345"

# 5. npm fails: the script fails.
run npm-fails '  CLAUDE_CODE_VERSION: "2.1.345"' 2.1.345 STUB_NPM_FAIL=1
[ "$status" -ne 0 ] || fail "exit 0 although npm failed"

# 6. A prefix that already exists is refused (a fresh folder, never an older install).
mkdir -p "$T/prefix"
printf 'env:\n  CLAUDE_CODE_VERSION: "2.1.345"\n' > "$T/wf.yml"
scenario=prefix-exists
env PATH="$T/bin:$PATH" STUB_LOG="$T/npm.log" STUB_CLAUDE_VERSION=2.1.345 GITHUB_ENV="$T/genv" \
  bash "$SCRIPT" "$T/wf.yml" "$T/prefix" > "$T/out" 2>&1 < /dev/null
status=$?
[ "$status" -ne 0 ] || fail "exit 0 for a folder that already exists"

# 7. The real workflow: its pin is read and is an exact version.
scenario=real-workflow
here="$(cd "$(dirname "$0")" && pwd)"
if [ -f "$here/../.github/workflows/agent-build.yml" ]; then
  rm -rf "$T/prefix" "$T/npm.log"
  pin="$(sed -n 's/^  CLAUDE_CODE_VERSION: "\(.*\)"$/\1/p' "$here/../.github/workflows/agent-build.yml")"
  env PATH="$T/bin:$PATH" STUB_LOG="$T/npm.log" STUB_CLAUDE_VERSION="$pin" GITHUB_ENV="$T/genv" \
    bash "$SCRIPT" "$here/../.github/workflows/agent-build.yml" "$T/prefix" > "$T/out" 2>&1 < /dev/null
  status=$?
  [ "$status" -eq 0 ] || fail "exit $status for agent-build.yml's own pin '$pin'"
  grep -q "@anthropic-ai/claude-code@$pin\$" "$T/npm.log" || fail "npm did not get agent-build.yml's pin"
fi

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "ok: 7 scenarios"
