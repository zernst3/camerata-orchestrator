#!/usr/bin/env bash
# Reports a failed agent-build run on its issue, and clears the report after a later success.
#
#   scripts/agent-build-failure-report.sh fail    (the report job: some job of the run failed)
#   scripts/agent-build-failure-report.sh clear   (the publish job: this run succeeded)
#
# Environment: GH_TOKEN, REPO, ISSUE and RUN_ID, and for fail also OUT (the folder the agent-out
# artifact was downloaded to; it may be missing). GITHUB_SERVER_URL is optional.
#
# fail: adds the label agent-build-failed, comments the run link, the failing job and step names
# (from the Actions API for this run, never from logs) and up to 20 lines of the agent's stderr,
# then adds one line to the open issue titled "Agent build failures", creating it when missing.
# The stderr tail is read only from OUT/stderr.txt: the key scan has cleared that file before it was
# uploaded. When the scan withheld the output, or there is no artifact, the comment says so and
# shows no tail. Everything shown is cut to printable ASCII, backticks and at signs are defused,
# and the comment goes through --body-file, so no text from the run is ever a command argument.
#
# The pinned-issue line is a comment, not a body edit: a body edit is read, change, write, and two
# runs failing at once would lose a line. Two comments never collide. Pin the issue once by hand.
# Tested by scripts/test-agent-build-failure-report.sh (gh stubbed). Kept to bash 3.2.

set -uo pipefail

mode="${1:-}"
[ "$#" -eq 1 ] || { echo "usage: $0 fail|clear" >&2; exit 2; }
: "${REPO:?}" "${ISSUE:?}" "${RUN_ID:?}"
[[ "$ISSUE" =~ ^[0-9]{1,9}$ ]] || { echo "bad ISSUE" >&2; exit 2; }
[[ "$RUN_ID" =~ ^[0-9]{1,20}$ ]] || { echo "bad RUN_ID" >&2; exit 2; }
label="agent-build-failed"
pinned_title="Agent build failures"
run_url="${GITHUB_SERVER_URL:-https://github.com}/${REPO}/actions/runs/${RUN_ID}"
zwsp="$(printf '\342\200\213')"
tmp="$(mktemp -d)" || exit 1
trap 'rm -rf "$tmp"' EXIT

# Printable ASCII only, no backticks, an at sign gets a zero-width space after it, each line cut.
defuse() { LC_ALL=C tr -cd '\11\12\40-\176' | tr -d '`' | cut -c 1-300 | sed "s/@/@${zwsp}/g"; }
one_line() { printf '%s' "$1" | LC_ALL=C tr -cd '\40-\176' | tr -d '`' | cut -c 1-120 | sed "s/@/@${zwsp}/g"; }

if [ "$mode" = clear ]; then
  # Never fatal: a good run is not reported as failed because the label could not be cleared.
  has="$(gh issue view "$ISSUE" --repo "$REPO" --json labels --jq "[.labels[].name] | index(\"${label}\") != null")" \
    || { echo "warning: could not read the labels of #${ISSUE}; leaving ${label} as it is" >&2; exit 0; }
  if [ "$has" = true ]; then
    gh issue edit "$ISSUE" --repo "$REPO" --remove-label "$label" \
      || { echo "warning: could not remove ${label} from #${ISSUE}" >&2; exit 0; }
    echo "removed ${label} from #${ISSUE}"
  else
    echo "no ${label} label on #${ISSUE}; nothing to clear"
  fi
  exit 0
fi
[ "$mode" = fail ] || { echo "usage: $0 fail|clear" >&2; exit 2; }

# Failing job and step names: from the API for this run.
failed="$tmp/failed.txt"
if gh api "repos/${REPO}/actions/runs/${RUN_ID}/jobs?per_page=100" --paginate > "$tmp/jobs.json" 2> /dev/null \
  && jq -r '.jobs[]? | select(.conclusion == "failure" or .conclusion == "timed_out")
      | (.name // "unknown job") + "\t" + (([.steps[]? | select(.conclusion == "failure" or .conclusion == "timed_out" or .conclusion == "cancelled") | .name][0]) // "no single step (the job itself ended as " + .conclusion + ")")' \
      "$tmp/jobs.json" > "$failed" 2> /dev/null && [ -s "$failed" ]; then
  :
else
  printf 'unknown job\tthe Actions API gave no job list for this run\n' > "$failed"
fi

# The error tail: only from the scanned artifact.
OUT="${OUT:-}"
tail_note=""
tail_text=""
if [ -z "$OUT" ] || [ ! -d "$OUT" ] || [ -z "$(ls -A "$OUT" 2> /dev/null)" ]; then
  tail_note="No scanned agent output was uploaded for this run, so there is no error tail here. See the run log."
elif [ -e "$OUT/withheld.txt" ]; then
  tail_note="The key scan withheld the agent output, so no error tail is shown. See the scan step in the run log."
elif [ -L "$OUT/stderr.txt" ] || { [ -e "$OUT/stderr.txt" ] && [ ! -f "$OUT/stderr.txt" ]; }; then
  tail_note="The scanned output has an stderr entry that is not a regular file, so there is no tail (not a regular file)."
elif [ -f "$OUT/stderr.txt" ] && [ ! -L "$OUT/stderr.txt" ] && [ -s "$OUT/stderr.txt" ]; then
  tail_text="$(tail -n 20 "$OUT/stderr.txt" | defuse)"
  [ -n "$tail_text" ] || tail_note="The agent's stderr held no printable text."
else
  tail_note="The scanned output has no agent stderr for this run."
fi

body="$tmp/comment.md"
{
  echo "Agent build run failed: ${run_url}"
  echo
  while IFS="$(printf '\t')" read -r job step; do
    echo "- Job: $(one_line "$job"); step: $(one_line "$step")"
  done < "$failed"
  echo
  if [ -n "$tail_text" ]; then
    echo "Last lines of the agent's stderr (after the key scan):"
    echo
    echo '```'
    printf '%s\n' "$tail_text"
    echo '```'
  else
    echo "$tail_note"
  fi
  echo
  echo "Next: rerun the run if the cause looks temporary (the same dispatch inputs). If the base branch is the cause, fix or merge the base and dispatch again. The label ${label} comes off by itself when a later run for this issue succeeds."
} > "$body"

status=0
gh label create "$label" --repo "$REPO" --color B60205 --description "The last agent build for this issue failed" --force > /dev/null 2>&1 || true
gh issue edit "$ISSUE" --repo "$REPO" --add-label "$label" || status=1
gh issue comment "$ISSUE" --repo "$REPO" --body-file "$body" || status=1

# One line on the pinned issue. The repo is public, so only an issue by the owner or by the Actions
# bot (which authors the one this script creates) counts; a stranger's same-title issue is ignored.
# If both exist the owner's wins, being the one pinned by hand; within an author the lowest number
# wins. gh may name the bot github-actions[bot] or app/github-actions; the bare login github-actions is a
# name anyone can register, so it does not count.
pinned="$(gh issue list --repo "$REPO" --state open --search "\"${pinned_title}\" in:title" --json number,title,author --limit 100 \
  --jq "[.[] | select(.title == \"${pinned_title}\") | select(.author.login == \"zernst3\" or .author.login == \"github-actions[bot]\" or .author.login == \"app/github-actions\")
        | {number, rank: (if .author.login == \"zernst3\" then 0 else 1 end)}] | sort_by([.rank, .number]) | .[0].number // empty" 2> /dev/null)" || pinned=""
if [ -z "$pinned" ]; then
  intro="$tmp/intro.md"
  echo "One line per failed agent build run (issue, step, run link, date). Pin this issue so it stays at the top." > "$intro"
  created="$(gh issue create --repo "$REPO" --title "$pinned_title" --body-file "$intro")" || created=""
  pinned="$(printf '%s' "$created" | grep -Eo '[0-9]+$' | tail -n 1)"
fi
if [ -n "$pinned" ]; then
  step_one="$(head -n 1 "$failed" | cut -f 2)"
  line="$tmp/line.md"
  printf '#%s | %s | %s | %s\n' "$ISSUE" "$(one_line "$step_one")" "$run_url" "$(date -u +%Y-%m-%d)" > "$line"
  gh issue comment "$pinned" --repo "$REPO" --body-file "$line" || status=1
else
  echo "could not find or create the \"${pinned_title}\" issue" >&2
  status=1
fi
exit "$status"
