#!/usr/bin/env bash
# Looks for the API key, in an encoded or disguised form, in what the reviewer wrote.
#
#   SCAN_SECRET=<key> scripts/agent-review-scan-encoded.sh <out-dir>
#
# Exit 0: clean. Exit 1: key-like content found; prints only "withheld: key-like content".
# Exit 2: the scan could not run (no key, a key under 16 characters, a tool failure): FAIL CLOSED,
# the caller treats anything but 0 as a hit.
#
# The plain key is already searched by scripts/agent-build-scan.sh. A prompt injection could ask the
# reviewer to copy the key out in another shape, so this also looks for any 16 character window of
# the key in these forms: plain, reversed, base64 (the three byte alignments, standard and url-safe),
# hex (lower and upper case), and the reverse of each. The text is compared with everything that is
# not a letter or a digit removed from BOTH sides, so spaces, punctuation, markdown, quotes and line
# breaks between the characters do not hide the key. A *.json file is read as its decoded strings
# first (so a "\n" escape is a real line break), and as raw text too.
# Not caught: a key re-encoded some other way, a key spread over chunks shorter than 16 characters
# with other words between them, or the model describing the key in prose. The spend cap and the
# workspace limit bound that damage.
# The key comes from the environment only and is never printed or put in an argument. Kept to bash 3.2.

set -uo pipefail

[ "$#" -eq 1 ] || { echo "usage: $0 <out-dir>" >&2; exit 2; }
out="$1"
key="${SCAN_SECRET:-}"
while [ -n "$key" ]; do
  case "$key" in
    *$'\n') key="${key%$'\n'}" ;;
    *$'\r') key="${key%$'\r'}" ;;
    *) break ;;
  esac
done
win=16
norm() { LC_ALL=C tr -cd 'A-Za-z0-9'; }

tmpdir="$(mktemp -d)" || exit 2
trap 'rm -rf "$tmpdir"' EXIT
fail() { exit 2; }

rkey="$(printf '%s' "$key" | rev)" || fail
[ "${#key}" -ge "$win" ] || fail

forms="$tmpdir/forms"
: > "$forms"
b64_std() { printf '%s' "$1" | base64 | tr -d '\n'; }
add_forms() { # one base string: write every encoding of it, one per line
  local s="$1" k pad enc drop
  printf '%s\n' "$s" >> "$forms"
  for k in 0 1 2; do
    pad="$(printf '%*s' "$k" '' | tr ' ' 'x')"
    enc="$(b64_std "${pad}${s}")" || return 1
    drop=0
    [ "$k" -eq 1 ] && drop=2
    [ "$k" -eq 2 ] && drop=3
    enc="${enc:$drop}"
    printf '%s\n' "$enc" >> "$forms"
    printf '%s\n' "$enc" | tr '+/' '-_' >> "$forms"
  done
  local hex
  hex="$(printf '%s' "$s" | od -An -tx1 -v | tr -d ' \n')" || return 1
  printf '%s\n' "$hex" >> "$forms"
  printf '%s\n' "$hex" | tr 'a-f' 'A-F' >> "$forms"
}
add_forms "$key" || fail
add_forms "$rkey" || fail

# add the reverse of every form, then drop everything but letters and digits, then take windows
rev < "$forms" > "$tmpdir/forms.rev" || fail
cat "$tmpdir/forms.rev" >> "$forms" || fail
patterns="$tmpdir/patterns"
: > "$patterns"
while IFS= read -r line; do
  n="$(printf '%s' "$line" | norm)"
  [ "${#n}" -ge "$win" ] || continue
  i=0
  last=$(( ${#n} - win ))
  while [ "$i" -le "$last" ]; do
    printf '%s\n' "${n:$i:$win}" >> "$patterns"
    i=$((i + 1))
  done
done < "$forms"
[ -s "$patterns" ] || fail
sort -u "$patterns" -o "$patterns" || fail

# the text: every file under the folder, raw, plus the decoded strings of *.json files
text="$tmpdir/text"
: > "$text"
find -L "$out" -type f -print > "$tmpdir/files" 2> /dev/null || fail
while IFS= read -r f; do
  cat "$f" >> "$text" 2> /dev/null || fail
  echo >> "$text"
  case "$f" in
    *.json)
      jq -r '[.. | strings] | join("\n")' "$f" >> "$text" 2> /dev/null || true
      echo >> "$text"
      ;;
  esac
done < "$tmpdir/files"
norm < "$text" > "$tmpdir/text.norm" || fail

grep -aqF -f "$patterns" "$tmpdir/text.norm" 2> /dev/null
case $? in
  0) echo "withheld: key-like content"; exit 1 ;;
  1) exit 0 ;;
  *) fail ;;
esac
