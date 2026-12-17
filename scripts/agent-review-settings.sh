#!/usr/bin/env bash
# Prints the Claude Code settings JSON for the agent-review reviewer: its file tools may read the
# input folder and nothing else.
#
#   scripts/agent-review-settings.sh <input-dir> <settings-file-path>   (JSON on stdout)
#
# The reviewer's process holds the model key in its environment, and a prompt injection in a PR
# could ask it to copy that key into its review. /proc/self/environ and the runner's own folders
# are readable files, so every file tool is confined:
#   - permissions.blockReadsOutsideWorkingDirectories: true. The docs say Claude Code then denies
#     Read, Grep, Glob and LSP calls outside the working directories in every permission mode, and
#     that a repository setting cannot lift it. The reviewer starts IN <input-dir>, so that is the
#     one working directory.
#   - allow: only Read(<input-dir>/**). No bare Read, which would pre-approve every folder.
#   - deny (defence in depth; deny beats allow): the system folders /proc /sys /etc /root /tmp, and
#     every sibling of <input-dir> and of each of its parent folders, up to / (so the runner's
#     _work and _temp contents, the checkouts, the home folder's dotfiles and this settings file are
#     all named). Nothing on the path to <input-dir> is denied, or the allow could never apply.
#   - defaultMode dontAsk: whatever is not allowed is refused, never asked.
# A path rule that starts with // is an absolute path (docs: "Use //Users/auditor/file for absolute
# paths"). Names with glob or other odd characters are skipped (the block above still covers them).
# Written to a file by the workflow outside the PR tree, never from the PR. Kept to bash 3.2.

set -uo pipefail

[ "$#" -eq 2 ] || { echo "usage: $0 <input-dir> <settings-file-path>" >&2; exit 2; }
input="$1"
settings="$2"
safe='^[A-Za-z0-9._@+-]+$'
check_abs() { # path
  case "$1" in /*) ;; *) return 1 ;; esac
  case "$1" in */) return 1 ;; esac
  local rest="${1#/}" part
  [ -n "$rest" ] || return 1
  local IFS=/
  for part in $rest; do
    [[ "$part" =~ $safe ]] || return 1
    [ "$part" != . ] && [ "$part" != .. ] || return 1
  done
  return 0
}
check_abs "$input" || { echo "agent-review-settings: the input folder must be a plain absolute path" >&2; exit 2; }
check_abs "$settings" || { echo "agent-review-settings: the settings path must be a plain absolute path" >&2; exit 2; }

tmp="$(mktemp)" || exit 1
trap 'rm -f "$tmp"' EXIT
real_input="$(cd "$input" 2>/dev/null && pwd -P)" || { echo "agent-review-settings: the input folder does not exist" >&2; exit 2; }
# true when a path resolves (through symlinks) to the input folder or a folder above it: Claude Code
# resolves symlinks, so denying such a path (macOS /tmp -> /private/tmp) would deny the input folder
covers_input() { # absolute path
  local real
  real="$(cd "$1" 2>/dev/null && pwd -P)" || return 1
  case "$real_input/" in "$real"/*) return 0 ;; esac
  return 1
}
deny() { # absolute path: the path and everything under it
  covers_input "$1" && return 0
  printf 'Read(/%s)\nRead(/%s/**)\n' "$1" "$1" >> "$tmp"
}

# system folders, unless the input folder is inside one
for sys in /proc /sys /etc /root /tmp; do
  case "$input" in
    "$sys" | "$sys"/*) continue ;;
  esac
  covers_input "$sys" && continue
  printf 'Read(/%s/**)\n' "$sys" >> "$tmp"
done

# every sibling of the input folder and of each folder above it
cur="$input"
while [ "$cur" != / ]; do
  parent="$(dirname "$cur")"
  for entry in "$parent"/* "$parent"/.[!.]* "$parent"/..?*; do
    [ -e "$entry" ] || [ -L "$entry" ] || continue
    name="${entry##*/}"
    # at / the glob yields //name, so compare the normalised path, or the input folder's own
    # top-level folder (/home on the runner) would be denied and the reviewer could read nothing
    full="$entry"
    [ "$parent" != / ] || full="/$name"
    [ "$full" != "$cur" ] || continue
    [[ "$name" =~ $safe ]] || continue
    deny "$full"
  done
  cur="$parent"
done
deny "$settings"

jq -n --arg allow "Read(/${input}/**)" --rawfile deny "$tmp" '
  {permissions: {
    defaultMode: "dontAsk",
    blockReadsOutsideWorkingDirectories: true,
    allow: [$allow],
    deny: ($deny | split("\n") | map(select(length > 0)) | unique)
  }}'
