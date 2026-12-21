#!/usr/bin/env bash
# Writes, for each PR, what the reviewer needs from git, so the reviewer needs no shell.
#
# Runs in the agent job BEFORE the reviewer starts, in the checkout that holds every branch, in a
# step that has no model key. Environment: INPUT_DIR (the review-input folder the gate filled;
# pr-<n>/base-ref.txt is read from it) and PRS (the validated numbers). The PR head is the local ref
# refs/review/pr-<n> and the base is refs/remotes/origin/<base>. For each PR it writes into
# INPUT_DIR/pr-<n>/:
#   diff.patch          git diff <base>...<head> (three dots: the change the PR makes)
#   log.txt             git log <base>..<head>, one block per commit
#   merge-tree.txt      the git merge-tree result against the base: "clean", or the conflicting files
#   changed-files.txt   the changed paths, one per line
#   files/<path>        each changed file in full, as it is at the head (at most 300 files, 400 KB each)
# The reviewer reads these with Read, Grep and Glob. It has no Bash: a git command on an untrusted
# repository can be made to run a program (an external diff, a textconv, a config written with
# --output), so no git command runs under the reviewer's control.
# Every git call here ignores the system and global config and any diff driver. Tested by
# scripts/test-agent-review.sh. Kept to bash 3.2.

set -euo pipefail
: "${INPUT_DIR:?}" "${PRS:?}"

export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null GIT_NO_REPLACE_OBJECTS=1 GIT_PAGER=cat
g() { git --no-pager "$@"; }

max_files=300
max_bytes=409600

for n in $PRS; do
  [[ "$n" =~ ^[0-9]{1,9}$ ]] || { echo "agent-review-materialize: bad PR number" >&2; exit 1; }
  dir="${INPUT_DIR}/pr-${n}"
  base="$(tr -d '\n' < "${dir}/base-ref.txt")"
  [[ "$base" =~ ^[A-Za-z0-9][A-Za-z0-9._/-]{0,200}$ ]] || { echo "agent-review-materialize: bad base for #${n}" >&2; exit 1; }
  b="refs/remotes/origin/${base}"
  h="refs/review/pr-${n}"
  g rev-parse --verify --quiet "${b}^{commit}" > /dev/null || { echo "agent-review-materialize: no base ${base}" >&2; exit 1; }
  g rev-parse --verify --quiet "${h}^{commit}" > /dev/null || { echo "agent-review-materialize: no head for #${n}" >&2; exit 1; }

  g diff --no-ext-diff --no-textconv --no-color "${b}...${h}" > "${dir}/diff.patch"
  # A fix round or merge round: the new head against the previous round's head (the gate wrote
  # prev-head-sha.txt; the workflow fetched that PR's head as refs/review/prev-<n>). A ref that is
  # missing or is not that sha refuses.
  if [ -f "${dir}/prev-head-sha.txt" ]; then
    want_prev="$(head -c 40 "${dir}/prev-head-sha.txt")"
    [[ "$want_prev" =~ ^[0-9a-f]{40}$ ]] || { echo "agent-review-materialize: bad previous head for #${n}" >&2; exit 1; }
    prev_pr="$(tr -d '\n' < "${dir}/prev-pr.txt" 2> /dev/null || true)"
    if [ "$prev_pr" = "$n" ]; then
      # A fix round in the same PR (#1480): no other PR was fetched. The earlier head came with this
      # head, as its ancestor (the gate names it only then); anything else refuses.
      got_prev="$(g rev-parse --verify --quiet "${want_prev}^{commit}")" || { echo "agent-review-materialize: the earlier head of #${n} is not in the checkout" >&2; exit 1; }
      g merge-base --is-ancestor "$got_prev" "$h" || { echo "agent-review-materialize: the earlier head of #${n} is not an ancestor of its head" >&2; exit 1; }
    else
      got_prev="$(g rev-parse --verify --quiet "refs/review/prev-${n}^{commit}")" || { echo "agent-review-materialize: no previous head for #${n}" >&2; exit 1; }
    fi
    [ "$got_prev" = "$want_prev" ] || { echo "agent-review-materialize: the previous head of #${n} moved" >&2; exit 1; }
    g diff --no-ext-diff --no-textconv --no-color "${got_prev}" "${h}" > "${dir}/round-diff.patch"
  fi
  g log --no-color --format='commit %H%nauthor: %an%ndate: %aI%nsubject: %s%n%n%b%n---' "${b}..${h}" > "${dir}/log.txt"

  # merge-tree: exit 0 clean, 1 conflicts (the names follow the tree id), anything else an error.
  set +e
  mt="$(g merge-tree --write-tree --name-only --no-messages "$b" "$h" 2> "${dir}/merge-tree.err")"
  rc=$?
  set -e
  if [ "$rc" -eq 0 ]; then
    echo "clean: ${h} merges into ${base} as it is" > "${dir}/merge-tree.txt"
  elif [ "$rc" -eq 1 ]; then
    {
      echo "CONFLICT: ${h} does not merge cleanly into ${base}. Conflicting files:"
      printf '%s\n' "$mt" | sed '1d' | sed '/^$/,$d'
    } > "${dir}/merge-tree.txt"
  else
    echo "merge-tree could not run (exit ${rc}); check the merge by reading the diff" > "${dir}/merge-tree.txt"
  fi
  rm -f "${dir}/merge-tree.err"

  g diff --name-only -z --no-ext-diff --no-textconv "${b}...${h}" > "${dir}/changed-files.z"
  : > "${dir}/changed-files.txt"
  mkdir -p "${dir}/files"
  count=0
  while IFS= read -r -d '' p; do
    case "$p" in
      '' | /* | ../* | */../* | */.. | .. | *$'\n'*) continue ;;
    esac
    printf '%s\n' "$p" >> "${dir}/changed-files.txt"
    count=$((count + 1))
    if [ "$count" -gt "$max_files" ]; then continue; fi
    # A path deleted by the PR has no content at the head.
    g cat-file -e "${h}:${p}" 2> /dev/null || continue
    mkdir -p "${dir}/files/$(dirname "$p")"
    g show "${h}:${p}" 2> /dev/null | head -c "$max_bytes" > "${dir}/files/${p}" || true
  done < "${dir}/changed-files.z"
  rm -f "${dir}/changed-files.z"
  if [ "$count" -gt "$max_files" ]; then
    echo "(the list is complete; only the first ${max_files} files are written in full under files/)" >> "${dir}/changed-files.txt"
  fi
done
echo "agent-review-materialize: wrote the diff, log, merge result and changed files for #${PRS// /, #}"
