#!/usr/bin/env bash
# Shell test for scripts/check-image-fonts.sh (#1105, story 1b). fc-match and fc-list are stubs on
# PATH, so no image is needed. A healthy image passes; each way the fonts can go wrong fails with a
# message naming it: an unset marker, a changed locale or time zone, a generic family that does not
# resolve to the bundled fonts, a second copy of a bundled family, and a family that is missing.
#
#   scripts/test-check-image-fonts.sh
#
# Leaves nothing behind. Kept to bash 3.2 (macOS).
set -u
SCRIPT="${1:-$(cd "$(dirname "$0")" && pwd)/check-image-fonts.sh}"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
failures=0
scenario=""
fail() {
  echo "FAIL [$scenario]: $1" >&2
  echo "--- output ---" >&2
  cat "$T/out" >&2
  echo "--------------" >&2
  failures=$((failures + 1))
}

mkdir -p "$T/bin"
# fc-match: the answer for each pattern comes from a variable named after it, defaulting to the
# healthy image's answer.
cat > "$T/bin/fc-match" <<'STUB'
#!/usr/bin/env bash
pattern="${@: -1}"
case "$pattern" in
  monospace) echo -n "${STUB_MONOSPACE:-JetBrains Mono}" ;;
  sans-serif) echo -n "${STUB_SANS:-Inter}" ;;
  system-ui) echo -n "${STUB_SYSTEM_UI:-Inter}" ;;
  serif) echo -n "${STUB_SERIF:-Inter}" ;;
  "Courier Prime") echo -n "${STUB_COURIER:-Inter}" ;;
  "Inter") echo -n "Inter" ;;
  "JetBrains Mono") echo -n "JetBrains Mono" ;;
esac
STUB
cat > "$T/bin/fc-list" <<'STUB'
#!/usr/bin/env bash
case "$*" in
  *"family=Inter"*)
    echo "/usr/local/share/fonts/camerata/Inter-Regular.ttf: "
    echo "/usr/local/share/fonts/camerata/Inter-Italic.ttf: "
    [ -z "${STUB_EXTRA_INTER:-}" ] || echo "${STUB_EXTRA_INTER}: "
    ;;
  *"family=JetBrains Mono"*)
    [ -n "${STUB_NO_MONO:-}" ] || echo "/usr/local/share/fonts/camerata/JetBrainsMono-Regular.ttf: "
    [ -z "${STUB_EXTRA_MONO:-}" ] || echo "${STUB_EXTRA_MONO}: "
    ;;
esac
STUB
chmod +x "$T/bin/fc-match" "$T/bin/fc-list"

# run <scenario> [VAR=value ...]: the healthy environment, with the given changes.
run() {
  scenario="$1"
  shift
  env CAMERATA_TEST_IMAGE=0123456789abcdef LANG=C.UTF-8 LC_ALL=C.UTF-8 TZ=UTC \
    PATH="$T/bin:$PATH" "$@" bash "$SCRIPT" > "$T/out" 2>&1 < /dev/null
  status=$?
}
expect_fail() { # <message fragment>
  [ "$status" -ne 0 ] || fail "must fail"
  grep -q "$1" "$T/out" || fail "must say: $1"
}

run "a healthy image"
[ "$status" -eq 0 ] || fail "a healthy image must pass, got $status"

run "no marker" CAMERATA_TEST_IMAGE=
expect_fail "not the pinned test image"
run "locale" LC_ALL=en_US.UTF-8
expect_fail "LC_ALL is 'en_US.UTF-8'"
run "time zone" TZ=Europe/Rome
expect_fail "TZ is 'Europe/Rome'"
run "monospace falls back to a system face" STUB_MONOSPACE="DejaVu Sans Mono"
expect_fail "fc-match 'monospace' gives 'DejaVu Sans Mono'"
run "sans-serif falls back" STUB_SANS="DejaVu Sans"
expect_fail "fc-match 'sans-serif' gives 'DejaVu Sans'"
run "system-ui falls back" STUB_SYSTEM_UI="Noto Sans CJK JP"
expect_fail "fc-match 'system-ui'"
run "Courier Prime resolves to a system mono" STUB_COURIER="Liberation Mono"
expect_fail "fc-match 'Courier Prime' gives 'Liberation Mono'"
run "a second copy of Inter" STUB_EXTRA_INTER=/usr/share/fonts/truetype/other/Inter.ttf
expect_fail "Inter is also installed at /usr/share/fonts/truetype/other/Inter.ttf"
run "a second copy of JetBrains Mono" STUB_EXTRA_MONO=/usr/share/fonts/JetBrainsMono.ttf
expect_fail "JetBrains Mono is also installed at /usr/share/fonts/JetBrainsMono.ttf"
run "JetBrains Mono missing" STUB_NO_MONO=1
expect_fail "JetBrains Mono is not installed"

if [ "$failures" -ne 0 ]; then
  echo "test-check-image-fonts: $failures failure(s)" >&2
  exit 1
fi
echo "test-check-image-fonts: all scenarios passed"
