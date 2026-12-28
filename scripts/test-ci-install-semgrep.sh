#!/usr/bin/env bash
# Shell test for scripts/ci-install-semgrep.sh. `python3` is a stub on PATH that makes a "venv"
# whose python notes how pip was called and writes a fake semgrep, so nothing is downloaded. It
# shows that the product's own list is installed with its checksums, and that a wrong version is
# not linked.
#
#   scripts/test-ci-install-semgrep.sh
#
# Leaves nothing behind. Kept to bash 3.2 (macOS).
set -u
export PYTHONDONTWRITEBYTECODE=1
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SCRIPT="${1:-$ROOT/scripts/ci-install-semgrep.sh}"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/bin"
failures=0
fail() {
  echo "FAIL [$scenario]: $1" >&2
  cat "$T/out" >&2
  failures=$((failures + 1))
}

cat > "$T/bin/python3" <<'STUB'
#!/usr/bin/env bash
if [ "$2" = "venv" ]; then
  mkdir -p "$3/bin" && cp "$0" "$3/bin/python"
  exit 0
fi
echo "$*" > "$STUB_CALLS"
[ "$STUB_VERSION" = "refused" ] && exit 1
printf '#!/bin/sh\necho "%s"\n' "$STUB_VERSION" > "$(dirname "$0")/semgrep"
chmod +x "$(dirname "$0")/semgrep"
STUB
chmod +x "$T/bin/python3"

run() { # $1 = scenario, $2 = the version the fake install brings, or "refused"
  scenario="$1"
  rm -rf "$T/venv" "$T/linked"
  mkdir -p "$T/linked"
  CI_SEMGREP_DIR="$T/venv" CI_SEMGREP_BIN_DIR="$T/linked" STUB_CALLS="$T/calls" \
    STUB_VERSION="$2" PATH="$T/bin:$PATH" bash "$SCRIPT" > "$T/out" 2>&1
  status=$?
}

pinned="$(sed -n 's/^pub const SEMGREP_VERSION: &str = "\(.*\)";/\1/p' "$ROOT/crates/server/src/pinned_tools/pins.rs")"

run "the pinned version" "$pinned"
[ "$status" -eq 0 ] || fail "it failed"
[ -x "$T/linked/semgrep" ] || fail "semgrep is not linked"
for want in --require-hashes --only-binary=:all: --no-deps "$ROOT/crates/server/assets/semgrep/requirements.txt"; do
  grep -q -F -e "$want" "$T/calls" || fail "pip was not given $want"
done

run "another version" "0.0.1"
[ "$status" -ne 0 ] || fail "it passed"
[ ! -e "$T/linked/semgrep" ] || fail "semgrep is linked"

run "pip refuses a file" "refused"
[ "$status" -ne 0 ] || fail "it passed"
[ ! -e "$T/linked/semgrep" ] || fail "semgrep is linked"

if [ "$failures" -ne 0 ]; then
  echo "$failures failure(s)" >&2
  exit 1
fi
echo "test-ci-install-semgrep: ok"
