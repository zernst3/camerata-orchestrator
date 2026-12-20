#!/bin/bash
# clickthrough: run every click-through test binary (the review lanes, review UI spec sections 13
# and 14, the Agent Pack harness and the Fix tier walk).
#
# Each test starts a fresh `camerata seed-review` server on a free port, the liveview build of the
# review lanes in front of it (`camerata-ui liveview`, feature `liveview-review`) and a headless
# Google Chrome, then clicks and types like a reviewer and reads what the screen and the server's
# own files say. Nothing is left running when a test ends, and no model is called (each test
# asserts the server's usage meter is still at zero).
#
# A missing Chrome FAILS: these tests never skip. Point CAMERATA_CHROME at another Chrome binary if
# yours is not in /Applications. On Linux (CI, #1105) a Chrome on PATH (google-chrome, chromium) is
# used when CAMERATA_CHROME is unset; the CI job sets it to the pinned Chrome for Testing build
# (scripts/ci-install-chrome.sh).
#
# CAMERATA_CLICK_CPU_SLOWDOWN=<N> runs every page N times slower than the machine can (Chrome's
# own CPU throttling), to show the tests hold on a loaded machine (#917; try 6).
#
# Usage: scripts/clickthrough.sh [test name filter] [-- cargo test arguments]
set -euo pipefail
cd "$(dirname "$0")/.."

# CI_UNAME replaces `uname -s` for the shell test (scripts/test-clickthrough-chrome.sh).
if [ -z "${CAMERATA_CHROME:-}" ] && [ "${CI_UNAME:-$(uname -s)}" != "Darwin" ]; then
    for name in google-chrome google-chrome-stable chromium chromium-browser; do
        if found="$(command -v "$name")"; then
            CAMERATA_CHROME="$found"
            break
        fi
    done
fi
# The Mac default is only for a Mac: elsewhere an unset CAMERATA_CHROME with no Chrome on PATH
# fails, whatever else the machine has.
CHROME="${CAMERATA_CHROME:-}"
if [ -z "$CHROME" ] && [ "${CI_UNAME:-$(uname -s)}" = "Darwin" ]; then
    CHROME="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
fi
if [ -z "$CHROME" ] || [ ! -x "$CHROME" ]; then
    echo "clickthrough: Google Chrome is not at: ${CHROME:-(not found on PATH)}" >&2
    echo "clickthrough: the click-through tests need it and never skip. Install Chrome or set CAMERATA_CHROME." >&2
    exit 1
fi
# The tests read it from the environment, so the Chrome checked here is the one they start.
export CAMERATA_CHROME="$CHROME"

# Every click-through binary: the review lanes and the whole app (`clickthrough`) and each lane
# that has its own (`clickthrough_pack`, the Agent Pack's; `clickthrough_fix_tier`, the Fix tier's).
exec cargo test -p camerata-ui --features liveview-review --test 'clickthrough*' "$@"
