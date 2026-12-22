#!/bin/bash
# check-app: prove a built Camerata.app is whole, signed and starts (#1184). build-app.sh runs it
# after every build; run it by hand on any bundle:
#
#   scripts/check-app.sh <path to Camerata.app>
#
# It checks, in order, and stops at the first failure with a line saying which:
#   1. the layout: Contents/Info.plist names camerata-ui as the executable, and camerata-ui,
#      camerata-server and camerata-key-reader are executables in Contents/MacOS;
#   2. the signature: `codesign --verify --strict --deep` accepts the bundle;
#   3. the window binary starts: `camerata-ui gallery` writes its static pages (no window opens);
#   4. the server starts: the bundled camerata-server answers /api/health as camerata-server, from
#      the commit the Info.plist records.
#
# The server runs offline and off the keychain (CAMERATA_OFFLINE=1, CAMERATA_NO_KEYCHAIN=1) with
# HOME, its data folder and its state folder in a scratch folder beside the bundle, on a free
# local port, and is stopped before the script ends. Nothing reads the keychain, nothing opens a
# window and no saved project, inspection or run is touched. The scratch folder is removed on
# exit. It never runs the key reader (that would ask the keychain).
#
# Tested by scripts/test-build-app.sh. Kept to bash 3.2, the bash macOS ships.
set -eu

fail() {
    echo "check-app: FAILED: $1" >&2
    exit 1
}

[ $# -eq 1 ] || { echo "usage: scripts/check-app.sh <path to Camerata.app>" >&2; exit 2; }
app="$1"
[ -d "$app" ] || fail "$app is not a folder"
app="$(cd "$app" && pwd -P)"
plist="$app/Contents/Info.plist"
macos="$app/Contents/MacOS"

# 1. The layout.
[ -f "$plist" ] || fail "no Contents/Info.plist"
grep -A1 "<key>CFBundleExecutable</key>" "$plist" | grep -q "<string>camerata-ui</string>" ||
    fail "the Info.plist does not name camerata-ui as the executable"
for bin in camerata-ui camerata-server camerata-key-reader; do
    [ -x "$macos/$bin" ] || fail "Contents/MacOS/$bin is missing or not executable"
done
commit="$(grep -A1 "<key>CamerataGitCommit</key>" "$plist" | sed -n 's:.*<string>\(.*\)</string>.*:\1:p')"
[ -n "$commit" ] || fail "the Info.plist records no CamerataGitCommit"
echo "check-app: layout ok (commit $commit)"

# 2. The signature.
codesign --verify --strict --deep "$app" || fail "codesign does not verify the bundle"
echo "check-app: signature ok"

scratch="$(dirname "$app")/.check-app-scratch.$$"
server_pid=""
cleanup() {
    if [ -n "$server_pid" ] && kill -0 "$server_pid" 2>/dev/null; then
        kill -TERM "$server_pid" 2>/dev/null || true
        for _ in 1 2 3 4 5 6 7 8 9 10; do
            kill -0 "$server_pid" 2>/dev/null || break
            sleep 0.5
        done
        kill -KILL "$server_pid" 2>/dev/null || true
    fi
    rm -rf "$scratch"
}
trap cleanup EXIT
mkdir -p "$scratch/home" "$scratch/data" "$scratch/state" "$scratch/gallery"

# 3. The window binary starts (its gallery subcommand opens no window).
HOME="$scratch/home" CAMERATA_OFFLINE=1 CAMERATA_NO_KEYCHAIN=1 \
    "$macos/camerata-ui" gallery "$scratch/gallery" >"$scratch/gallery.log" 2>&1 ||
    fail "camerata-ui gallery did not run: $(tail -n 5 "$scratch/gallery.log")"
[ -f "$scratch/gallery/index.html" ] || fail "camerata-ui gallery wrote no index.html"
echo "check-app: camerata-ui starts"

# 4. The server starts and names its build. A port is free when nothing answers on it.
port=""
for offset in 0 1 2 3 4 5 6 7 8 9; do
    candidate=$((20000 + ($$ + offset * 97) % 10000))
    if ! curl -s --max-time 1 "http://127.0.0.1:$candidate/" >/dev/null 2>&1; then
        port="$candidate"
        break
    fi
done
[ -n "$port" ] || fail "found no free local port"
HOME="$scratch/home" CAMERATA_OFFLINE=1 CAMERATA_NO_KEYCHAIN=1 CAMERATA_TEST_SPAWN=1 \
    CAMERATA_DATA_DIR="$scratch/data" CAMERATA_STATE_DIR="$scratch/state" \
    CAMERATA_SERVER_ADDR="127.0.0.1:$port" \
    "$macos/camerata-server" >"$scratch/server.log" 2>&1 &
server_pid=$!
health=""
for _ in $(seq 1 120); do
    kill -0 "$server_pid" 2>/dev/null ||
        fail "camerata-server exited before it answered: $(tail -n 5 "$scratch/server.log")"
    health="$(curl -s --max-time 1 "http://127.0.0.1:$port/api/health" 2>/dev/null || true)"
    [ -n "$health" ] && break
    sleep 0.5
done
[ -n "$health" ] || fail "camerata-server did not answer /api/health within 60 seconds"
echo "$health" | grep -q '"service":"camerata-server"' || fail "the health answer is not camerata-server's: $health"
echo "$health" | grep -q "\"commit\":\"$commit\"" ||
    fail "the server is not from commit $commit: $health"
echo "check-app: camerata-server starts and is from commit $commit"
echo "check-app: ok"
