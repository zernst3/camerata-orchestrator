#!/usr/bin/env bash
# script-test-runner: linux
# Shell test for how scripts/clickthrough.sh finds Chrome (#1105). `cargo` is stubbed on PATH to
# print the CAMERATA_CHROME it was given, so no browser starts and nothing is built. On a Mac the
# default is the app in /Applications, so these scenarios run only where `uname` is not Darwin
# and the script's Mac default is not in play: they set the platform through CI_UNAME.
#
#   scripts/test-clickthrough-chrome.sh
#
# Leaves nothing behind. Kept to bash 3.2 (macOS).
set -u
SCRIPT="$(cd "$(dirname "$0")" && pwd)/clickthrough.sh"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/bin" "$T/empty"
failures=0
scenario=""
fail() {
  echo "FAIL [$scenario]: $1" >&2
  cat "$T/out" >&2
  failures=$((failures + 1))
}
printf '#!/bin/sh\necho "cargo saw CAMERATA_CHROME=${CAMERATA_CHROME:-unset}"\n' > "$T/bin/cargo"
printf '#!/bin/sh\necho fake chrome\n' > "$T/bin/google-chrome"
chmod +x "$T/bin/cargo" "$T/bin/google-chrome"
# The script needs these tools themselves; link them so PATH can be narrowed to the stubs.
for tool in bash dirname uname env; do
  ln -s "$(command -v $tool)" "$T/empty/$tool" 2> /dev/null || true
done

# 1. On Linux with CAMERATA_CHROME unset, Chrome is found on PATH and handed to the tests.
scenario="linux-finds-chrome-on-path"
CI_UNAME=Linux PATH="$T/bin:$T/empty" bash "$SCRIPT" > "$T/out" 2>&1
[ "$?" -eq 0 ] || fail "exit non-zero although google-chrome is on PATH"
grep -q "CAMERATA_CHROME=$T/bin/google-chrome" "$T/out" || fail "the tests were not given the Chrome on PATH"

# 2. On Linux with no Chrome anywhere, the script fails and says how to fix it. It never skips.
scenario="linux-without-chrome-fails"
CI_UNAME=Linux PATH="$T/empty" bash "$SCRIPT" > "$T/out" 2>&1
[ "$?" -ne 0 ] || fail "exit 0 with no Chrome: a missing Chrome must fail"
grep -q "CAMERATA_CHROME" "$T/out" || fail "the failure does not name CAMERATA_CHROME"

# 3. A named Chrome that does not exist fails, whatever else is on PATH.
scenario="named-chrome-missing-fails"
CAMERATA_CHROME="$T/nowhere" CI_UNAME=Linux PATH="$T/bin:$T/empty" bash "$SCRIPT" > "$T/out" 2>&1
[ "$?" -ne 0 ] || fail "exit 0 although CAMERATA_CHROME names a file that is not there"

# 4. A named Chrome is passed through unchanged.
scenario="named-chrome-is-passed-through"
CAMERATA_CHROME="$T/bin/google-chrome" CI_UNAME=Linux PATH="$T/bin:$T/empty" bash "$SCRIPT" > "$T/out" 2>&1
grep -q "CAMERATA_CHROME=$T/bin/google-chrome" "$T/out" || fail "the named Chrome was not passed to the tests"

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "test-clickthrough-chrome: all scenarios passed"
