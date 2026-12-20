#!/bin/bash
# Shell test for build-app.sh and check-app.sh (#1184), in a throwaway repo under a temp folder.
# Nothing real is built, signed or started: cargo, codesign, uname, curl and the three binaries
# are stubs on PATH, so it runs the same on macOS and on the Linux CI runner, reads no keychain
# and opens no window. Leaves the temp folder.
set -eu
here="$(cd "$(dirname "$0")" && pwd)"
base="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/build-app-test.XXXXXX")" && pwd -P)"
fail() { echo "FAIL: $1" >&2; exit 1; }

# ── The throwaway checkout: the two scripts and the one file the build reads ─────────────────
repo="$base/main"
mkdir -p "$repo/scripts" "$repo/crates/ui"
cp "$here/build-app.sh" "$here/check-app.sh" "$repo/scripts/"
printf '[package]\nname = "camerata-ui"\nversion = "0.0.0"\n' >"$repo/crates/ui/Cargo.toml"
printf 'target/\n' >"$repo/.gitignore"
cd "$repo"
git init -q
git config user.email t@example.test
git config user.name t
git add -A
git commit -q -m one
commit="$(git rev-parse HEAD)"

# ── Stubs ─────────────────────────────────────────────────────────────────────────────────
stubs="$base/stubs"
log="$base/calls.log"
mkdir -p "$stubs"
: >"$log"
cat >"$stubs/uname" <<'EOF'
#!/bin/bash
echo "${FAKE_UNAME:-Darwin}"
EOF
# codesign: records every call; FAKE_CODESIGN_FAIL=sign makes a signing call fail.
cat >"$stubs/codesign" <<'EOF'
#!/bin/bash
echo "codesign $*" >>"$FAKE_LOG"
case " $* " in
  *" --verify "*) exit 0 ;;
esac
[ "${FAKE_CODESIGN_FAIL:-}" = "sign" ] && exit 1
exit 0
EOF
# cargo: records the call and writes the three binaries where a release build puts them.
cat >"$stubs/cargo" <<'EOF'
#!/bin/bash
echo "cargo $*" >>"$FAKE_LOG"
dir="${CARGO_TARGET_DIR:-$PWD/target}/release"
mkdir -p "$dir"
for b in camerata-ui camerata-server camerata-key-reader; do
  cp "$FAKE_BINS/$b" "$dir/$b"
done
EOF
# curl: answers /api/health from the file the fake server writes while it runs; else no answer.
cat >"$stubs/curl" <<'EOF'
#!/bin/bash
url=""
for a in "$@"; do url="$a"; done
case "$url" in
  */api/health)
    if [ -f "$FAKE_HEALTH" ]; then cat "$FAKE_HEALTH"; exit 0; fi
    exit 7 ;;
esac
exit 7
EOF
chmod +x "$stubs"/*

# The fake binaries. The server writes its health answer (from FAKE_SERVER_COMMIT) while it runs.
bins="$base/bins"
mkdir -p "$bins"
cat >"$bins/camerata-ui" <<'EOF'
#!/bin/bash
echo "ui $*" >>"$FAKE_LOG"
[ "${1:-}" = "gallery" ] || exit 3
mkdir -p "$2"
echo "<html></html>" >"$2/index.html"
EOF
cat >"$bins/camerata-server" <<'EOF'
#!/bin/bash
echo "server addr=$CAMERATA_SERVER_ADDR offline=$CAMERATA_OFFLINE nokeychain=$CAMERATA_NO_KEYCHAIN data=$CAMERATA_DATA_DIR state=$CAMERATA_STATE_DIR home=$HOME" >>"$FAKE_LOG"
[ "${FAKE_SERVER_EXIT:-0}" = "1" ] && exit 1
trap 'rm -f "$FAKE_HEALTH"; exit 0' TERM
printf '{"status":"ok","service":"camerata-server","commit":"%s","dirty":false}' "$FAKE_SERVER_COMMIT" >"$FAKE_HEALTH"
while :; do sleep 0.2; done
EOF
cat >"$bins/camerata-key-reader" <<'EOF'
#!/bin/bash
echo "key-reader ran" >>"$FAKE_LOG"
EOF
chmod +x "$bins"/*

export PATH="$stubs:$PATH"
export FAKE_LOG="$log" FAKE_BINS="$bins" FAKE_HEALTH="$base/health.json" FAKE_SERVER_COMMIT="$commit"
unset CARGO_TARGET_DIR CAMERATA_APP_SIGN_IDENTITY FAKE_UNAME FAKE_CODESIGN_FAIL FAKE_SERVER_EXIT || true
S="$repo/scripts/build-app.sh"
out="$base/out"
app="$out/Camerata.app"
plist="$app/Contents/Info.plist"

# ── 1. No signing identity: fails closed before anything is built, with the one-time steps ──
set +e
msg="$("$S" --out "$out" 2>&1)"
status=$?
set -e
[ "$status" -eq 2 ] || fail "no identity: exit $status, want 2"
for want in "CAMERATA_APP_SIGN_IDENTITY is not set, so nothing was built" "Keychain Access" \
    "Create a Certificate" "Self Signed Root" "Code Signing" \
    'CAMERATA_APP_SIGN_IDENTITY="Camerata Local Signing" scripts/build-app.sh'; do
    printf '%s' "$msg" | grep -qF "$want" || fail "no identity: the steps do not say '$want': $msg"
done
[ ! -s "$log" ] || fail "no identity: something ran: $(cat "$log")"
[ ! -e "$app" ] || fail "no identity: a bundle was made"

# ── 2. Not macOS: refused ───────────────────────────────────────────────────────────────────
if FAKE_UNAME=Linux CAMERATA_APP_SIGN_IDENTITY=- "$S" --out "$out" 2>/dev/null; then
    fail "a build off macOS was accepted"
fi
[ ! -s "$log" ] || fail "off macOS: something ran"

# ── 3. A full build: cargo, then the bundle, signed helpers first, then the start check ─────
export CAMERATA_APP_SIGN_IDENTITY="Test Signing"
"$S" --out "$out" >"$base/build.out" 2>&1 || fail "the build failed: $(cat "$base/build.out")"
grep -qx "cargo build --release --locked -p camerata-ui -p camerata-server -p camerata-key-reader" "$log" ||
    fail "cargo was not asked for the three release binaries: $(cat "$log")"
for b in camerata-ui camerata-server camerata-key-reader; do
    [ -x "$app/Contents/MacOS/$b" ] || fail "Contents/MacOS/$b missing or not executable"
done
grep -A1 "<key>CFBundleExecutable</key>" "$plist" | grep -q "<string>camerata-ui</string>" ||
    fail "the executable is not camerata-ui"
grep -A1 "<key>CFBundleIdentifier</key>" "$plist" | grep -q "<string>com.cantusworks.camerata</string>" ||
    fail "the bundle identifier"
grep -A1 "<key>CamerataGitCommit</key>" "$plist" | grep -q "<string>$commit</string>" ||
    fail "the Info.plist does not record the commit"
grep -q "<key>CamerataBuiltBy</key>" "$plist" || fail "the Info.plist has no CamerataBuiltBy"
# Helpers are signed with the identity and their own names before the bundle, then it verifies.
signs="$(grep '^codesign' "$log")"
expected="codesign --force --sign Test Signing --identifier camerata-server $app.new/Contents/MacOS/camerata-server
codesign --force --sign Test Signing --identifier camerata-key-reader $app.new/Contents/MacOS/camerata-key-reader
codesign --force --sign Test Signing $app.new
codesign --verify --strict --deep $app.new
codesign --verify --strict --deep $app"
[ "$signs" = "$expected" ] || fail "the signing calls: got
$signs
want
$expected"
[ ! -e "$app.new" ] || fail "the staging bundle was left behind"
# The start check ran: the gallery, then the server offline, off the keychain, on scratch folders.
grep -q "^ui gallery " "$log" || fail "the check did not run camerata-ui gallery"
srv="$(grep '^server ' "$log")"
printf '%s' "$srv" | grep -q "addr=127.0.0.1:" || fail "the server got no local address: $srv"
printf '%s' "$srv" | grep -q "offline=1 nokeychain=1" || fail "the server was not offline and off the keychain: $srv"
printf '%s' "$srv" | grep -q "data=$out/.check-app-scratch" || fail "the server's data folder is not the scratch one: $srv"
printf '%s' "$srv" | grep -q "home=$out/.check-app-scratch" || fail "the server's HOME is not the scratch one: $srv"
grep -q "check-app: camerata-server starts and is from commit $commit" "$base/build.out" ||
    fail "the check did not confirm the server's commit: $(cat "$base/build.out")"
grep -q "^key-reader ran" "$log" && fail "the key reader ran without --approve-key-reader"
[ -z "$(ls -A "$out" | grep -v '^Camerata.app$')" ] || fail "scratch left in $out: $(ls -A "$out")"
[ ! -e "$FAKE_HEALTH" ] || fail "the check left the server running"
grep -q "Open it: double-click Camerata.app in Finder" "$base/build.out" || fail "no next step printed"

# ── 4. A rebuild replaces its own bundle; a failed signing leaves the good one in place ─────
: >"$log"
"$S" --out "$out" --bin-dir "$bins" --no-check >/dev/null 2>&1 || fail "a rebuild over its own bundle failed"
grep -q "^cargo" "$log" && fail "--bin-dir still built"
grep -q "^ui gallery" "$log" && fail "--no-check still checked"
echo "marker" >"$app/Contents/Resources/still-here"
if FAKE_CODESIGN_FAIL=sign "$S" --out "$out" --bin-dir "$bins" --no-check >/dev/null 2>&1; then
    fail "a failed signing was reported as a build"
fi
[ -f "$app/Contents/Resources/still-here" ] || fail "a failed build replaced the bundle in place"
[ ! -e "$app.new" ] || fail "a failed build left the staging bundle"

# ── 5. A Camerata.app this script did not make is never replaced ────────────────────────────
other="$base/other"
mkdir -p "$other/Camerata.app/Contents"
echo "<plist></plist>" >"$other/Camerata.app/Contents/Info.plist"
if "$S" --out "$other" --bin-dir "$bins" --no-check >/dev/null 2>&1; then
    fail "a foreign Camerata.app was replaced"
fi
[ "$(cat "$other/Camerata.app/Contents/Info.plist")" = "<plist></plist>" ] || fail "the foreign bundle was changed"

# ── 6. A missing binary is named ─────────────────────────────────────────────────────────────
partial="$base/partial"
mkdir -p "$partial"
cp "$bins/camerata-ui" "$bins/camerata-server" "$partial/"
set +e
msg="$("$S" --out "$base/out2" --bin-dir "$partial" --no-check 2>&1)"
status=$?
set -e
[ "$status" -ne 0 ] || fail "a missing key reader was accepted"
printf '%s' "$msg" | grep -q "camerata-key-reader is missing" || fail "the missing binary is not named: $msg"

# ── 7. A tree with changes is refused unless --allow-dirty ──────────────────────────────────
echo "change" >"$repo/untracked.txt"
if "$S" --out "$base/out3" --bin-dir "$bins" --no-check >/dev/null 2>&1; then
    fail "a dirty tree was accepted"
fi
"$S" --out "$base/out3" --bin-dir "$bins" --no-check --allow-dirty >"$base/dirty.out" 2>&1 ||
    fail "--allow-dirty was refused: $(cat "$base/dirty.out")"
grep -q "with uncommitted changes" "$base/dirty.out" || fail "a dirty build does not say so"
rm "$repo/untracked.txt"

# ── 8. A linked worktree is refused unless --allow-worktree ─────────────────────────────────
git -C "$repo" worktree add -q "$base/wt" HEAD
if (cd "$base/wt" && scripts/build-app.sh --out "$base/out4" --bin-dir "$bins" --no-check) >/dev/null 2>&1; then
    fail "a linked worktree was accepted"
fi
(cd "$base/wt" && scripts/build-app.sh --out "$base/out4" --bin-dir "$bins" --no-check --allow-worktree) >/dev/null 2>&1 ||
    fail "--allow-worktree was refused"

# ── 9. check-app catches a server from another build and a server that does not start ──────
C="$repo/scripts/check-app.sh"
if FAKE_SERVER_COMMIT=0000000000000000000000000000000000000000 "$C" "$app" >"$base/check.out" 2>&1; then
    fail "check-app accepted a server from another commit"
fi
grep -q "the server is not from commit $commit" "$base/check.out" || fail "the other-commit failure: $(cat "$base/check.out")"
if FAKE_SERVER_EXIT=1 "$C" "$app" >"$base/check.out" 2>&1; then
    fail "check-app accepted a server that exited"
fi
grep -q "camerata-server exited before it answered" "$base/check.out" || fail "the exit failure: $(cat "$base/check.out")"
rm "$app/Contents/MacOS/camerata-key-reader"
if "$C" "$app" >"$base/check.out" 2>&1; then fail "check-app accepted a bundle with no key reader"; fi
grep -q "Contents/MacOS/camerata-key-reader is missing" "$base/check.out" || fail "the layout failure: $(cat "$base/check.out")"

# ── 10. Nothing in the scripts reads the keychain or writes to /Applications ────────────────
for f in "$here/build-app.sh" "$here/check-app.sh"; do
    if grep -vE '^\s*#' "$f" | grep -qE '(^|[^a-z-])security |/Applications/|cp .*/Applications'; then
        fail "$(basename "$f") reads the keychain or writes to /Applications"
    fi
done

echo "build-app tests passed in $base"
