#!/usr/bin/env bash
# script-test-runner: linux
# Shell test for scripts/ci-install-typst.sh (#1105). `curl` is stubbed on PATH to copy a small
# tar.xz that holds a fake `typst`, so nothing is downloaded. It proves the build is chosen by CPU
# (the test image is arm64, a bare runner is x86_64), that the archive is checked against the
# pinned SHA-256 before it is unpacked, and that a mismatch prints the sum it got and installs
# nothing.
#
#   scripts/test-ci-install-typst.sh
#
# The tries of the download are the one thing that runs the real curl, against a server on this
# machine that fails twice before it answers.
#
# Leaves nothing behind. Kept to bash 3.2 (macOS).
set -u
export PYTHONDONTWRITEBYTECODE=1
SCRIPT="${1:-$(cd "$(dirname "$0")" && pwd)/ci-install-typst.sh}"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/bin"
failures=0
scenario=""
fail() {
  echo "FAIL [$scenario]: $1" >&2
  cat "$T/out" >&2
  failures=$((failures + 1))
}
sha_of() {
  if command -v sha256sum > /dev/null 2>&1; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi
}

# An archive laid out like typst's release: <name>/typst.
make_archive() { # $1 = folder name, $2 = archive path
  rm -rf "$T/src"
  mkdir -p "$T/src/$1"
  printf '#!/bin/sh\necho "typst 0.0.0"\n' > "$T/src/$1/typst"
  chmod +x "$T/src/$1/typst"
  (cd "$T/src" && tar -cJf "$2" "$1")
}
make_archive typst-x86_64-unknown-linux-musl "$T/x86.tar.xz"
make_archive typst-aarch64-unknown-linux-musl "$T/arm.tar.xz"

cat > "$T/bin/curl" <<'STUB'
#!/usr/bin/env bash
args="$*"
out=""
while [ "$#" -gt 0 ]; do
  if [ "$1" = "-o" ]; then out="$2"; shift; fi
  shift
done
echo "$args" >> "$STUB_CURL_CALLS"
cp "$STUB_ARCHIVE" "$out"
STUB
chmod +x "$T/bin/curl"

# run <scenario> <cpu> <archive> <pinned sha>
run() {
  scenario="$1"
  : > "$T/curl-calls"
  rm -rf "$T/installed"
  mkdir -p "$T/installed"
  CI_TYPST_ARCH="$2" CI_TYPST_SHA256="$4" CI_TYPST_BIN_DIR="$T/installed" \
    STUB_ARCHIVE="$3" STUB_CURL_CALLS="$T/curl-calls" PATH="$T/bin:$PATH" \
    bash "$SCRIPT" > "$T/out" 2>&1
  status=$?
}

run x86-installs x86_64 "$T/x86.tar.xz" "$(sha_of "$T/x86.tar.xz")"
[ "$status" -eq 0 ] || fail "exit $status, want 0"
grep -q "typst-x86_64-unknown-linux-musl.tar.xz" "$T/curl-calls" || fail "x86_64 did not ask for its own archive"
[ -x "$T/installed/typst" ] || fail "typst was not installed"

run arm-installs aarch64 "$T/arm.tar.xz" "$(sha_of "$T/arm.tar.xz")"
[ "$status" -eq 0 ] || fail "exit $status, want 0"
grep -q "typst-aarch64-unknown-linux-musl.tar.xz" "$T/curl-calls" || fail "aarch64 did not ask for its own archive"
[ -x "$T/installed/typst" ] || fail "typst was not installed on arm64"

run mismatch aarch64 "$T/arm.tar.xz" "0000000000000000000000000000000000000000000000000000000000000000"
[ "$status" -ne 0 ] || fail "exit 0 on a checksum mismatch"
[ ! -e "$T/installed/typst" ] || fail "typst was installed after a checksum mismatch"
grep -q "$(sha_of "$T/arm.tar.xz")" "$T/out" || fail "the failure does not show the sum it got"

run unknown-cpu riscv64 "$T/arm.tar.xz" "x"
[ "$status" -ne 0 ] || fail "exit 0 on a CPU with no pinned build"

# A try that fails is made again, whatever the failure: a connection dropped with no answer, and a
# connection that stands still.
cat > "$T/server.py" <<'SERVER'
import http.server
import os
import sys
import time

archive, port_file, kind = sys.argv[1:4]
tries = 0


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        global tries
        tries += 1
        if tries <= 2:
            if kind == "still":
                time.sleep(3)
            self.close_connection = True
            return
        body = open(archive, "rb").read()
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
with open(port_file + ".new", "w") as f:
    f.write(str(server.server_address[1]))
os.rename(port_file + ".new", port_file)
server.serve_forever()
SERVER
mkdir -p "$T/real-bin"
REAL_CURL="$(command -v curl)"
cat > "$T/real-bin/curl" <<'STUB'
#!/usr/bin/env bash
# The real curl with its own retry, asking the server of the test in place of github.com.
args=()
for a in "$@"; do args+=("${a/https:\/\/github.com/http://127.0.0.1:$STUB_PORT}"); done
exec "$REAL_CURL" --noproxy '*' "${args[@]}"
STUB
chmod +x "$T/real-bin/curl"
for kind in dropped still; do
  scenario="tries-again-$kind"
  rm -rf "$T/installed" "$T/port"
  mkdir -p "$T/installed"
  python3 "$T/server.py" "$T/x86.tar.xz" "$T/port" "$kind" &
  server=$!
  while [ ! -s "$T/port" ] && kill -0 "$server" 2> /dev/null; do sleep 0.1; done
  CI_TYPST_ARCH=x86_64 CI_TYPST_SHA256="$(sha_of "$T/x86.tar.xz")" CI_TYPST_BIN_DIR="$T/installed" \
    CI_TYPST_TRY_SECS=1 CI_TYPST_RETRY_WAIT_SECS=1 STUB_PORT="$(cat "$T/port")" \
    REAL_CURL="$REAL_CURL" PATH="$T/real-bin:$PATH" bash "$SCRIPT" > "$T/out" 2>&1
  status=$?
  kill "$server" 2> /dev/null
  wait "$server" 2> /dev/null
  [ "$status" -eq 0 ] || fail "exit $status after two failed tries, want 0"
  [ -x "$T/installed/typst" ] || fail "typst was not installed after two failed tries"
done

# --print-pins prints the pins for a CPU as shell assignments and downloads nothing. Other scripts
# (the clean-container inspection) read the pins through it, so a change to how this file holds
# them cannot break them again (#1105: a grep of the file missed the per-CPU sums).
for cpu in x86_64 aarch64; do
  scenario="print-pins-$cpu"
  : > "$T/curl-calls"
  PATH="$T/bin:$PATH" STUB_ARCHIVE="$T/x86.tar.xz" STUB_CURL_CALLS="$T/curl-calls" \
    bash "$SCRIPT" --print-pins "$cpu" > "$T/out" 2>&1
  [ "$?" -eq 0 ] || fail "--print-pins exit non-zero"
  [ ! -s "$T/curl-calls" ] || fail "--print-pins downloaded something"
  [ "$(wc -l < "$T/out" | tr -d ' ')" -eq 3 ] || fail "--print-pins did not print exactly three lines"
  got="$(env -i bash -c 'set -u; eval "$(cat "$1")"; echo "$TYPST_VERSION|$TYPST_ARCHIVE|$TYPST_SHA256"' _ "$T/out" 2>&1)"
  version="${got%%|*}"
  rest="${got#*|}"
  archive="${rest%%|*}"
  sum="${rest#*|}"
  [ "$version" = "0.15.0" ] || fail "TYPST_VERSION is '$version'"
  case "$cpu" in
    x86_64) want="typst-x86_64-unknown-linux-musl.tar.xz" ;;
    *) want="typst-aarch64-unknown-linux-musl.tar.xz" ;;
  esac
  [ "$archive" = "$want" ] || fail "TYPST_ARCHIVE is '$archive', want $want"
  [ "${#sum}" -eq 64 ] && [ -z "${sum//[0-9a-f]/}" ] || fail "TYPST_SHA256 is not 64 hex digits: '$sum'"
  eval "sum_$cpu=$sum"
done
[ "$sum_x86_64" != "$sum_aarch64" ] || fail "both CPUs print the same sum"
scenario="print-pins-unknown-cpu"
bash "$SCRIPT" --print-pins riscv64 > "$T/out" 2>&1
[ "$?" -ne 0 ] || fail "--print-pins exit 0 for a CPU with no pinned build"

# The clean-container inspection reads the pins through the helper, its pin step cut out of the
# script itself (between the "typst pins" marker lines) so the test runs the real step.
here="$(cd "$(dirname "$SCRIPT")/.." && pwd)"
sed -n '/^# --- typst pins$/,/^# --- end typst pins$/p' "$here/scripts/ci-clean-container-inspection.sh" > "$T/pin-step.sh"

scenario="clean-container-reads-the-pins"
[ -s "$T/pin-step.sh" ] || fail "no marked pin step in ci-clean-container-inspection.sh"
got="$(cd "$here" && env -i PATH="$PATH" bash -c "set -eu; . $T/pin-step.sh; echo \"\$TYPST_VERSION|\$TYPST_ARCHIVE|\$TYPST_SHA256\"" 2>&1)"
case "$got" in
  0.15.0\|typst-x86_64-unknown-linux-musl.tar.xz\|????????????????????????????????????????????????????????????????) ;;
  *) echo "$got" > "$T/out"; fail "the clean-container script cannot read all three pins: $got" ;;
esac

# Fail closed: a helper that fails (or prints nothing) must stop the step even when the variables
# are already in the environment, never fall back to them.
mkdir -p "$T/fake/scripts"
for helper in 'echo "TYPST_VERSION=\"9\""; exit 3' 'exit 0'; do
  scenario="clean-container-fails-closed"
  printf '#!/usr/bin/env bash\n%s\n' "$helper" > "$T/fake/scripts/ci-install-typst.sh"
  chmod +x "$T/fake/scripts/ci-install-typst.sh"
  (cd "$T/fake" && env -i PATH="$PATH" TYPST_VERSION=old TYPST_ARCHIVE=old.tar.xz TYPST_SHA256=old \
    bash -c "set -eu; . $T/pin-step.sh; echo used \"\$TYPST_VERSION\"" > "$T/out" 2>&1)
  [ "$?" -ne 0 ] || fail "the pin step went on after the helper failed or printed nothing ($helper)"
  grep -q "used" "$T/out" && fail "the step used variables after the helper failed ($helper)"
  grep -q "ci-install-typst.sh" "$T/out" || fail "the failure does not name the helper ($helper)"
done

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "test-ci-install-typst: all scenarios passed"
