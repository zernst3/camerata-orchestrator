#!/usr/bin/env bash
# Assemble a stack of pull requests onto a base for the cloud gate.
#
#   scripts/gate-assemble.sh <base> <pr...>
#
# Each PR is squashed onto the previous one as a single commit whose message is
# "<PR title> (PR N)". Every prefix is kept as a local ref: refs/gate/prefix/0 is the base and
# refs/gate/prefix/k is the base plus the first k PRs, so a gate can drop the last PR and test
# the prefix before it. A PR whose diff conflicts is refused by number. A PR that changes
# .github/workflows/ is refused with the reason "workflow file change: use the local gate".
#
# No code from a PR runs: the diff is applied to a temporary index with `git apply --cached` and
# committed with `git commit-tree`, so no working tree file is written and no git hook runs.
# gh is the only network tool. Set REPO to owner/name; otherwise gh reads it from the checkout.
# Tested by scripts/test-gate-assemble.sh. Kept to bash 3.2.

set -u

usage() {
  echo "usage: $0 <base> <pr...>" >&2
  exit 2
}
fail() {
  echo "gate-assemble: $1" >&2
  exit 1
}
refuse_pr() { # number reason
  echo "gate-assemble: refused PR ${1}: ${2}" >&2
  exit 1
}

[ "$#" -ge 2 ] || usage
base_arg="$1"
shift
case "$base_arg" in
  '' | -* | *$'\n'* | *$'\r'*) fail "base '${base_arg}' is not a commit" ;;
esac
for pr in "$@"; do
  case "$pr" in
    '' | *[!0-9]*) fail "PR '${pr}' is not a PR number" ;;
  esac
  [ "$pr" != 0 ] || fail "PR '${pr}' is not a PR number"
done

top="$(git rev-parse --show-toplevel 2> /dev/null)" || fail "not inside a git checkout"
cd "$top" || fail "cannot enter the checkout at ${top}"
base_commit="$(git rev-parse --verify --quiet "${base_arg}^{commit}" 2> /dev/null)" \
  || fail "base '${base_arg}' is not a commit in this checkout"

repo="${REPO:-}"
if [ -z "$repo" ]; then
  repo="$(gh repo view --json nameWithOwner --jq '.nameWithOwner' 2> /dev/null)" \
    || fail "could not read the repository from gh; set REPO to owner/name"
  [ -n "$repo" ] || fail "could not read the repository from gh; set REPO to owner/name"
fi

tmp="$(mktemp -d "${TMPDIR:-/tmp}/gate-assemble.XXXXXX")" || fail "cannot make a temp folder"
trap 'rm -rf "$tmp"' EXIT
index="$tmp/index"
gh_err="$tmp/gh.err"
git_err="$tmp/git.err"
msg="$tmp/msg"

author_name="${GIT_AUTHOR_NAME:-$(git config user.name 2> /dev/null || true)}"
[ -n "$author_name" ] || author_name="Camerata gate"
author_email="${GIT_AUTHOR_EMAIL:-$(git config user.email 2> /dev/null || true)}"
[ -n "$author_email" ] || author_email="gate@localhost"
committer_name="${GIT_COMMITTER_NAME:-$author_name}"
committer_email="${GIT_COMMITTER_EMAIL:-$author_email}"

# Clear prefix refs from an earlier assembly so a shorter run never leaves a stale prefix behind.
for old in $(git for-each-ref --format='%(refname)' 'refs/gate/prefix/'); do
  git update-ref -d "$old" || fail "could not clear old ref ${old}"
done
git update-ref refs/gate/prefix/0 "$base_commit" || fail "could not create the base prefix ref"

cur="$base_commit"
k=0
for pr in "$@"; do
  if ! title_raw="$(gh api "repos/${repo}/pulls/${pr}" --jq '.title' 2> "$gh_err")"; then
    refuse_pr "$pr" "could not read the PR title"
  fi
  title="$(printf '%s' "$title_raw" | tr '\r\n' '  ')"
  [ -n "$(printf '%s' "$title" | tr -d '[:space:]')" ] || refuse_pr "$pr" "the PR title is empty"

  if ! files="$(gh api --paginate "repos/${repo}/pulls/${pr}/files" \
      --jq '.[] | .filename, (.previous_filename // "")' 2> "$gh_err")"; then
    refuse_pr "$pr" "could not read the PR file list"
  fi
  printf '%s\n' "$files" > "$tmp/files"
  workflow_hit=""
  while IFS= read -r path; do
    [ -n "$path" ] || continue
    lower="$(printf '%s' "$path" | tr '[:upper:]' '[:lower:]')"
    case "$lower" in
      .github/workflows/*) workflow_hit="$path"; break ;;
    esac
  done < "$tmp/files"
  if [ -n "$workflow_hit" ]; then
    refuse_pr "$pr" "workflow file change: use the local gate"
  fi

  patch="$tmp/pr-${pr}.patch"
  if ! gh pr diff "$pr" --repo "$repo" > "$patch" 2> "$gh_err"; then
    refuse_pr "$pr" "could not read the PR diff"
  fi

  GIT_INDEX_FILE="$index" git read-tree "$cur" 2> "$git_err" \
    || fail "git read-tree failed before PR ${pr}"
  if [ -s "$patch" ]; then
    if ! GIT_INDEX_FILE="$index" git apply --cached --whitespace=nowarn "$patch" 2> "$git_err"; then
      refuse_pr "$pr" "conflict on ${base_arg}"
    fi
  fi
  tree="$(GIT_INDEX_FILE="$index" git write-tree 2> "$git_err")" \
    || fail "git write-tree failed for PR ${pr}"
  printf '%s (PR %s)\n' "$title" "$pr" > "$msg" || fail "cannot write the commit message"
  new="$(GIT_AUTHOR_NAME="$author_name" GIT_AUTHOR_EMAIL="$author_email" \
    GIT_COMMITTER_NAME="$committer_name" GIT_COMMITTER_EMAIL="$committer_email" \
    git commit-tree "$tree" -p "$cur" -F "$msg" 2> "$git_err")" \
    || fail "git commit-tree failed for PR ${pr}"
  k=$((k + 1))
  git update-ref "refs/gate/prefix/${k}" "$new" || fail "could not create prefix ref ${k}"
  cur="$new"
  echo "gate-assemble: PR ${pr} -> refs/gate/prefix/${k} (${new})"
done

echo "gate-assemble: assembled ${k} PR(s) on ${base_commit}; final ref refs/gate/prefix/${k} at ${cur}"
