#!/usr/bin/env bash
# script-test-runner: linux
# Shell test for scripts/ci-apt-deps.sh (#989). Stubs `sudo`, `apt-get` and `apt-cache` on PATH,
# so nothing is installed and no network is used, and runs the script against a broken runner in
# each way the retry must handle. The stub `apt-get update` lists the Ubuntu archive only from
# its Nth call; the stub `apt-get install` fails with exit 100 ("Unable to locate package")
# while the archive is not listed, and for its first K calls as well.
#
#   scripts/test-ci-apt-deps.sh                 # tests scripts/ci-apt-deps.sh
#   scripts/test-ci-apt-deps.sh <script>        # tests another copy (e.g. an older one)
#
# Leaves nothing behind: the temp folder is removed on exit.
set -u
SCRIPT="${1:-$(cd "$(dirname "$0")" && pwd)/ci-apt-deps.sh}"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/bin"
failures=0
fail() {
  echo "FAIL [$scenario]: $1" >&2
  echo "--- output ---" >&2
  cat "$T/out" >&2
  echo "--------------" >&2
  failures=$((failures + 1))
}

cat > "$T/bin/sudo" <<'EOF'
#!/usr/bin/env bash
exec "$@"
EOF

cat > "$T/bin/apt-get" <<'EOF'
#!/usr/bin/env bash
# State in $STUB_STATE: `updates` and `installs` count the calls, `log` records each one.
state="$STUB_STATE"
count() { cat "$state/$1" 2>/dev/null || echo 0; }
# Leading `-o Name=value` pairs are apt's configuration options (#1384): record them, then dispatch
# on the command that follows.
while [ "${1:-}" = "-o" ]; do
  echo "$2" >> "$state/opts"
  shift 2
done
case "$1" in
  update)
    n=$(( $(count updates) + 1 )); echo "$n" > "$state/updates"
    echo "update" >> "$state/log"
    echo "Hit:1 https://packages.microsoft.com/ubuntu/24.04/prod noble InRelease"
    if [ "$ARCHIVE_FROM_UPDATE" -ne 0 ] && [ "$n" -ge "$ARCHIVE_FROM_UPDATE" ]; then
      echo "Hit:2 http://azure.archive.ubuntu.com/ubuntu noble InRelease"
      touch "$state/archive"
    else
      rm -f "$state/archive"
    fi
    exit "${UPDATE_EXIT:-0}"
    ;;
  install)
    n=$(( $(count installs) + 1 )); echo "$n" > "$state/installs"
    shift
    echo "install $*" >> "$state/log"
    if [ ! -e "$state/archive" ]; then
      echo "E: Unable to locate package libdbus-1-dev" >&2
      exit 100
    fi
    if [ "$n" -le "$INSTALL_FAILS" ]; then
      echo "E: Failed to fetch a package" >&2
      exit 100
    fi
    exit 0
    ;;
esac
echo "stub apt-get: unexpected arguments: $*" >&2
exit 2
EOF

cat > "$T/bin/apt-cache" <<'EOF'
#!/usr/bin/env bash
[ "$1" = policy ] || { echo "stub apt-cache: unexpected arguments: $*" >&2; exit 2; }
echo "$2:"
echo "  Installed: (none)"
if [ -e "$STUB_STATE/archive" ]; then
  echo "  Candidate: 3.24.41-4ubuntu1"
  # A long listing after the Candidate line, written a moment later: a reader that stops at the
  # first match closes the pipe, and the writer dies of SIGPIPE (#1105).
  if [ -n "${SLOW_POLICY_TAIL:-}" ]; then
    sleep 0.3
    echo "  Version table:"
    echo "     3.24.41-4ubuntu1 500"
  fi
else
  echo "  Candidate: (none)"
fi
EOF
chmod +x "$T/bin/sudo" "$T/bin/apt-get" "$T/bin/apt-cache"

# run <scenario> <archive listed from update N, 0 = never> <installs that fail first>
run() {
  scenario="$1"
  rm -rf "$T/state"; mkdir -p "$T/state"
  STUB_STATE="$T/state" ARCHIVE_FROM_UPDATE="$2" INSTALL_FAILS="$3" \
    CI_APT_RETRY_WAIT_SECS=0 PATH="$T/bin:$PATH" bash "$SCRIPT" > "$T/out" 2>&1
  status=$?
  updates=$(cat "$T/state/updates" 2>/dev/null || echo 0)
  installs=$(cat "$T/state/installs" 2>/dev/null || echo 0)
}

# Every install names the whole package list: a retry never drops a package.
every_install_is_whole() {
  local line
  while IFS= read -r line; do
    case "$line" in
      install*)
        for p in pkg-config libssl-dev libdbus-1-dev libgtk-3-dev libwebkit2gtk-4.1-dev \
          libxdo-dev libayatana-appindicator3-dev librsvg2-dev fonts-noto-cjk \
          fonts-noto-color-emoji; do
          case " $line " in *" $p "*) ;; *) fail "an install without $p: $line" ;; esac
        done
        ;;
    esac
  done < "$T/state/log"
}

# 1. A healthy runner: one update, one install.
run healthy 1 0
[ "$status" -eq 0 ] || fail "exit $status, want 0"
[ "$updates" -eq 1 ] || fail "$updates updates, want 1"
[ "$installs" -eq 1 ] || fail "$installs installs, want 1"
every_install_is_whole

# 2. The first update fetches only the Microsoft list (the #989 runner); the second lists the
#    archive. The script updates again before it installs, and installs once.
run archive-on-second-update 2 0
[ "$status" -eq 0 ] || fail "exit $status, want 0"
[ "$updates" -eq 2 ] || fail "$updates updates, want 2"
[ "$installs" -eq 1 ] || fail "$installs installs, want 1"
every_install_is_whole

# 3. The archive never appears: the first update and three retries, then a plain failure that
#    names the runner fault. Nothing is installed and the job fails.
run archive-never-listed 0 0
[ "$status" -ne 0 ] || fail "exit 0 on a runner without the Ubuntu archive"
[ "$updates" -eq 4 ] || fail "$updates updates, want 4 (the first and three retries)"
[ "$installs" -eq 0 ] || fail "$installs installs, want 0"
grep -q "runner fault" "$T/out" || fail "the failure does not name the runner fault"
grep -q "libgtk-3-dev" "$T/out" || fail "the failure does not name the package it looked for"

# 4. The install fails once with the archive listed: a fresh update, then one more install.
run install-fails-once 1 1
[ "$status" -eq 0 ] || fail "exit $status, want 0"
[ "$updates" -eq 2 ] || fail "$updates updates, want 2 (a fresh one before the retry)"
[ "$installs" -eq 2 ] || fail "$installs installs, want 2"
every_install_is_whole

# 5. The install fails twice: the job fails with apt's exit code after exactly one retry.
run install-fails-twice 1 2
[ "$status" -eq 100 ] || fail "exit $status, want apt's 100"
[ "$installs" -eq 2 ] || fail "$installs installs, want 2 (one retry, no more)"
grep -q "runner fault" "$T/out" || fail "the failure does not name the runner fault"
every_install_is_whole

# 6. `apt-cache policy` writes more after the Candidate line (#1105: in the test image's build the
#    probe failed on a healthy archive because grep -q closed the pipe and, under pipefail, the
#    writer's SIGPIPE read as "no candidate"). The archive is listed; the script must say so.
SLOW_POLICY_TAIL=1 run slow-policy-listing 1 0
[ "$status" -eq 0 ] || fail "exit $status, want 0 (a healthy archive read as missing)"
[ "$updates" -eq 1 ] || fail "$updates updates, want 1"
unset SLOW_POLICY_TAIL

# 7. Every apt-get call carries the retry count, the timeout and the delay between retries as -o
#    options (#1384). A healthy run makes one update and one install: both are checked, so the
#    options reach each call, not only the first.
run apt-options-on-every-call 1 0
[ "$status" -eq 0 ] || fail "exit $status, want 0"
for opt in Acquire::Retries=5 Acquire::http::Timeout=30 Acquire::https::Timeout=30 Acquire::Retries::Delay=true; do
  seen="$(grep -cx "$opt" "$T/state/opts" 2>/dev/null || true)"
  [ "${seen:-0}" -eq 2 ] || fail "$opt reached ${seen:-0} of the 2 apt-get calls"
done

# 8. The two numbers are settings: the environment overrides the defaults.
APT_RETRIES=7 APT_HTTP_TIMEOUT_SECONDS=45 run apt-options-overridden 1 0
[ "$status" -eq 0 ] || fail "exit $status, want 0"
grep -qx 'Acquire::Retries=7' "$T/state/opts" 2>/dev/null || fail "APT_RETRIES=7 did not reach apt-get"
grep -qx 'Acquire::http::Timeout=45' "$T/state/opts" 2>/dev/null || fail "APT_HTTP_TIMEOUT_SECONDS=45 did not reach apt-get"

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "ok: 8 scenarios"
