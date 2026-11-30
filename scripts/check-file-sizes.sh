#!/usr/bin/env bash
# The file size ratchet (issue #278). Every tracked `.rs` file over 2,000 lines must be listed in
# scripts/file-size-exceptions.txt, and a listed file may shrink but never grow. The list itself
# may only shrink, and a `.rs` file added since the base revision is capped at 1,500 lines, so
# the pieces of a split start well under the limit.
#
#   scripts/check-file-sizes.sh              # rules 1, 2 and 5 against the working tree
#   scripts/check-file-sizes.sh <base-rev>   # also rules 3 and 4 against <base-rev>, e.g. origin/main
#   scripts/check-file-sizes.sh --prune      # rewrite the list shrink-only (never adds an entry)
#   scripts/check-file-sizes.sh --record     # regenerate the whole list from the current tree
#
# The rules (each violation exits 1):
#   1. A tracked `.rs` file over 2,000 lines must be on the list.
#   2. A listed file must not exceed its recorded size, not even by one line.
#   3. With a base, the list may not gain an entry or raise a recorded number against the base's
#      list. It may drop entries and lower numbers. A base with no list skips this rule.
#   4. With a base, a `.rs` file added since the base must be 1,500 lines or fewer. Renames are
#      not detected (`--no-renames`), so a moved file counts as new: that is what split pieces
#      need, and it means a file cannot dodge the cap by moving.
#   5. A listed file now at or under 2,000 lines, or deleted, is a warning that says to run
#      --prune, not a failure.
#
# Lines are counted the way `wc -l` counts them: the number of newline characters. Only tracked
# files are scanned (`git ls-files`), from the working tree. Exit 0 clean, 1 a rule failed,
# 2 a usage or setup error.
#
# Written for bash 3.2 (macOS's /bin/bash): no associative arrays, no empty array expansions.
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

list='scripts/file-size-exceptions.txt'
limit=2000
new_limit=1500

usage() {
  echo "usage: scripts/check-file-sizes.sh [<base-rev> | --prune | --record]" >&2
}

mode='check'
base=''
if [[ $# -gt 1 ]]; then
  usage
  exit 2
fi
case "${1:-}" in
  '') ;;
  --record) mode='record' ;;
  --prune) mode='prune' ;;
  -h | --help)
    awk 'NR > 1 && /^#/ { sub(/^# ?/, ""); print; next } NR > 1 { exit }' "$0"
    exit 0
    ;;
  -*)
    usage
    exit 2
    ;;
  *) base="$1" ;;
esac

if [[ -n "$base" ]] && ! git rev-parse --verify --quiet "${base}^{commit}" > /dev/null; then
  echo "check-file-sizes: base revision '$base' is not a commit in this clone" >&2
  exit 2
fi

tmp="$(mktemp -d "${TMPDIR:-/tmp}/check-file-sizes.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT

# Read NUL-separated paths on stdin and print "<path> <lines>" for each one that exists, counting
# lines exactly as `wc -l` does: the number of newline bytes, so a last line with no newline is
# not counted. One perl process for every file, not one `wc` per file: the tree has well over a
# thousand `.rs` files and a process each costs seconds.
count_lines() {
  perl -0 -ne '
    chomp;
    next unless -f $_;
    open(my $fh, "<", $_) or die "check-file-sizes: cannot read $_: $!\n";
    binmode $fh;
    my $n = 0;
    while (read($fh, my $buf, 65536)) { $n += ($buf =~ tr/\n//) }
    close $fh;
    print "$_ $n\n";
  '
}

# Every tracked `.rs` file present in the working tree, as "<path> <lines>". A tracked file that
# has been deleted but not yet committed is skipped: it has no size, and for the list that reads
# the same as a deleted file.
sizes="$tmp/sizes"
git ls-files -z -- '*.rs' | count_lines > "$sizes"

# Read an exceptions list on stdin and print its entries as "<path> <lines>", without comments
# or blank lines. A malformed line, a non-`.rs` path or a duplicated path is printed to stderr
# with the label in $1 and makes the function fail.
parse_list() {
  awk -v label="$1" '
    /^[ \t]*(#|$)/ { next }
    {
      n = $NF
      path = substr($0, 1, length($0) - length(n))
      sub(/^[ \t]+/, "", path)
      sub(/[ \t]+$/, "", path)
      if (NF < 2 || n !~ /^[0-9]+$/ || path == "") {
        printf "%s line %d is not \"<path> <lines>\": %s\n", label, NR, $0 > "/dev/stderr"
        bad = 1
        next
      }
      if (path !~ /\.rs$/) {
        printf "%s line %d names a file that is not .rs: %s\n", label, NR, path > "/dev/stderr"
        bad = 1
        next
      }
      if (path in seen) {
        printf "%s lists %s twice (lines %d and %d)\n", label, path, seen[path], NR > "/dev/stderr"
        bad = 1
        next
      }
      seen[path] = NR
      print path " " (n + 0)
    }
    END { exit bad }
  '
}

# The header every regenerated list starts with. --prune keeps the file's own comments instead.
write_header() {
  cat << EOF
# File size exceptions (issue #278), checked by scripts/check-file-sizes.sh.
#
# One line per tracked .rs file over $limit lines: "<path> <lines>", sorted by path. The number is
# the most lines that file may have. This list may only shrink: never add an entry and never raise
# a number. A .rs file added in a change is capped at $new_limit lines, so split a big file into
# pieces at or under that size instead.
#
# After a listed file shrinks, run scripts/check-file-sizes.sh --prune to lower its number, or to
# drop it once it is at or under $limit lines. Lines starting with # are comments.
EOF
}

if [[ "$mode" == 'record' ]]; then
  {
    write_header
    awk -v limit="$limit" '$NF > limit' "$sizes" | LC_ALL=C sort
  } > "$tmp/new-list"
  mv "$tmp/new-list" "$list"
  echo "check-file-sizes: recorded $(awk -v limit="$limit" '$NF > limit' "$sizes" | wc -l | tr -d ' ') files over $limit lines in $list"
  exit 0
fi

if [[ ! -f "$list" ]]; then
  echo "check-file-sizes: $list is missing (scripts/check-file-sizes.sh --record creates it)" >&2
  exit 2
fi

entries="$tmp/entries"
if ! parse_list "$list" < "$list" > "$entries"; then
  exit 1
fi

if [[ "$mode" == 'prune' ]]; then
  # Walk the file line by line so comments and blank lines stay where they are. An entry whose
  # file is gone or at or under the limit is dropped; any other entry takes the smaller of its
  # recorded and current size. Nothing is ever added.
  awk -v limit="$limit" '
    FILENAME == ARGV[1] { size[substr($0, 1, length($0) - length($NF) - 1)] = $NF; next }
    /^[ \t]*(#|$)/ { print; next }
    {
      n = $NF + 0
      path = substr($0, 1, length($0) - length($NF))
      sub(/^[ \t]+/, "", path)
      sub(/[ \t]+$/, "", path)
      if (!(path in size)) { printf "dropped %s (deleted)\n", path > "/dev/stderr"; next }
      cur = size[path] + 0
      if (cur <= limit) { printf "dropped %s (%d lines)\n", path, cur > "/dev/stderr"; next }
      if (cur < n) { printf "lowered %s from %d to %d\n", path, n, cur > "/dev/stderr"; n = cur }
      print path " " n
    }
  ' "$sizes" "$list" > "$tmp/pruned"
  mv "$tmp/pruned" "$list"
  echo "check-file-sizes: pruned $list ($(parse_list "$list" < "$list" | wc -l | tr -d ' ') entries)"
  exit 0
fi

# Rules 1, 2 and 5: join the list against the current sizes. Each output line is a verdict word
# (FAIL, WARN or NOTE) followed by the message.
verdicts="$tmp/verdicts"
awk -v limit="$limit" '
  FILENAME == ARGV[1] { recorded[substr($0, 1, length($0) - length($NF) - 1)] = $NF + 0; next }
  {
    n = $NF + 0
    path = substr($0, 1, length($0) - length($NF) - 1)
    present[path] = 1
    if (path in recorded) {
      r = recorded[path]
      if (n > r) {
        printf "FAIL %s has %d lines, over its recorded %d: it may only shrink\n", path, n, r
      } else if (n <= limit) {
        printf "WARN %s is down to %d lines, at or under %d: run --prune to drop its entry\n", path, n, limit
      } else if (n < r) {
        printf "NOTE %s is down to %d lines from its recorded %d: run --prune to lock in the shrink\n", path, n, r
      }
    } else if (n > limit) {
      printf "FAIL %s has %d lines (over %d) and is not in the exceptions list: split it\n", path, n, limit
    }
  }
  END {
    for (path in recorded) {
      if (!(path in present)) {
        printf "WARN %s is listed but no longer exists: run --prune to drop its entry\n", path
      }
    }
  }
' "$entries" "$sizes" | LC_ALL=C sort -k2 > "$verdicts"

if [[ -n "$base" ]]; then
  # Rule 3: the list may only shrink against the base's list.
  if git cat-file -e "${base}:${list}" 2> /dev/null; then
    base_entries="$tmp/base-entries"
    if ! git show "${base}:${list}" | parse_list "$list at $base" > "$base_entries"; then
      exit 1
    fi
    awk '
      FILENAME == ARGV[1] { before[substr($0, 1, length($0) - length($NF) - 1)] = $NF + 0; next }
      {
        n = $NF + 0
        path = substr($0, 1, length($0) - length($NF) - 1)
        if (!(path in before)) {
          printf "FAIL the exceptions list gains an entry for %s: the list may only shrink, split the file instead\n", path
        } else if (n > before[path]) {
          printf "FAIL the exceptions list raises %s from %d to %d: a recorded number may only go down\n", path, before[path], n
        }
      }
    ' "$base_entries" "$entries" >> "$verdicts"
  else
    echo "check-file-sizes: $base has no $list, so the list-only-shrinks check is skipped" >&2
  fi

  # Rule 4: a file added since the base is capped. --no-renames makes a moved file count as new.
  # The diff names committed files; the size is read from the working tree, like every other size
  # here (the two are the same in CI).
  git diff -z --no-renames --diff-filter=A --name-only "$base" HEAD -- '*.rs' | count_lines |
    awk -v cap="$new_limit" -v base="$base" '
      {
        n = $NF + 0
        path = substr($0, 1, length($0) - length($NF) - 1)
        if (n > cap) {
          printf "FAIL %s is new since %s and has %d lines, over the %d line cap for new files\n", path, base, n, cap
        }
      }
    ' >> "$verdicts"
fi

# On GitHub Actions a warning also becomes an annotation, so it is seen without opening the log.
annotate=''
if [[ "${GITHUB_ACTIONS:-}" == 'true' ]]; then
  annotate='yes'
fi

failures=0
while IFS= read -r line; do
  word="${line%% *}"
  message="${line#* }"
  case "$word" in
    FAIL)
      failures=$((failures + 1))
      echo "error: $message" >&2
      ;;
    WARN)
      echo "warning: $message" >&2
      if [[ -n "$annotate" ]]; then
        echo "::warning title=File size gate::$message"
      fi
      ;;
    NOTE) echo "note: $message" >&2 ;;
  esac
done < "$verdicts"

if [[ "$failures" -gt 0 ]]; then
  echo "check-file-sizes: $failures failure(s). Files over $limit lines must shrink, not grow; new files are capped at $new_limit lines (issue #278)." >&2
  exit 1
fi
checked="$(wc -l < "$sizes" | tr -d ' ')"
echo "check-file-sizes: $checked tracked .rs files within their limits"
