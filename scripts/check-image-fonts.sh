#!/usr/bin/env bash
# Check, inside the pinned test image, that it draws with the bundled fonts and with nothing that
# differs by machine (#1105, story 1b). Run it as
#
#   scripts/in-test-image.sh run scripts/check-image-fonts.sh
#
# It fails (and says which line) when:
#   - the marker, the locale or the time zone is not the image's fixed value;
#   - fontconfig does not resolve sans-serif and system-ui to Inter, or monospace to JetBrains
#     Mono (the generic families a page can name, and where a glyph a bundled face lacks starts);
#   - Inter or JetBrains Mono is installed more than once or from anywhere but the image's own
#     font folder (a second copy could be picked instead of the bundled one);
#   - a family the UI used to name, Courier Prime, resolves to anything but those two.
#
# The page's own fonts are the app's bundled files (crates/ui/src/fonts.rs), never these; this
# checks the fallback underneath them. Tested by scripts/test-check-image-fonts.sh, which stubs
# fc-match and fc-list. Kept to bash 3.2.
set -u

failures=0
fail() {
  echo "check-image-fonts: $1" >&2
  failures=$((failures + 1))
}

[ -n "${CAMERATA_TEST_IMAGE:-}" ] || fail "CAMERATA_TEST_IMAGE is not set: this is not the pinned test image"
[ "${LANG:-}" = "C.UTF-8" ] || fail "LANG is '${LANG:-}', the image fixes C.UTF-8"
[ "${LC_ALL:-}" = "C.UTF-8" ] || fail "LC_ALL is '${LC_ALL:-}', the image fixes C.UTF-8"
[ "${TZ:-}" = "UTC" ] || fail "TZ is '${TZ:-}', the image fixes UTC"

# expect <pattern for fc-match> <family it must resolve to>
expect() {
  local got
  got="$(fc-match -f '%{family[0]}' "$1" 2> /dev/null)"
  [ "$got" = "$2" ] || fail "fc-match '$1' gives '${got}', not '$2'"
}
expect sans-serif Inter
expect system-ui Inter
expect serif Inter
expect monospace "JetBrains Mono"
expect "Courier Prime" Inter
expect "Inter" Inter
expect "JetBrains Mono" "JetBrains Mono"

# Each bundled family is installed once, from the image's own folder.
for family in "Inter" "JetBrains Mono"; do
  files="$(fc-list ":family=${family}" file 2> /dev/null | sed 's/: *$//' | sort -u)"
  [ -n "$files" ] || fail "${family} is not installed"
  while IFS= read -r f; do
    [ -z "$f" ] && continue
    case "$f" in
      /usr/local/share/fonts/camerata/*) ;;
      *) fail "${family} is also installed at ${f}" ;;
    esac
  done <<< "$files"
done
jb="$(fc-list ':family=JetBrains Mono' file 2> /dev/null | sed 's/: *$//' | sort -u | grep -c .)"
[ "$jb" = 1 ] || fail "JetBrains Mono is installed from ${jb} files, expected the one bundled file"

if [ "$failures" -ne 0 ]; then
  echo "check-image-fonts: ${failures} problem(s)" >&2
  exit 1
fi
echo "check-image-fonts: the image draws with the bundled fonts; locale, time zone and marker are fixed"
