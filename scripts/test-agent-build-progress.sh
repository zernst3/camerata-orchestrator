#!/usr/bin/env bash
# script-test-runner: linux
# Shell test for agent-build-progress.sh: the short progress lines printed while an agent build
# runs. The sample stream is MADE-UP data written by hand in the stream-json event shapes Claude
# Code prints (one JSON object per line). Needs jq. Bash 3.2. Leaves the temp folder.
# Checks: 1 only the listed line kinds appear; 2 a 5,000 character Bash command prints at most 100
# characters; 3 a Read event prints nothing; 4 an error result prints an ERROR line; 5 an address
# is masked; 6 the result file byte-matches the old non-stream result object and the usage report
# still reads it; 7 a newline, a carriage return or `::error::` inside a command or an error text
# never makes a second line (workflow-command injection), and no line holds `##[`; 8 a jq that
# fails at once (stub on PATH) does not close the pipe on a 3 MB writer (PIPESTATUS, not exit code).
set -eu
export LC_ALL=C
here="$(cd "$(dirname "$0")" && pwd)"
PROGRESS="$here/agent-build-progress.sh"
base="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/agent-progress-test.XXXXXX")" && pwd -P)"
fail() { echo "FAIL: $1" >&2; exit 1; }
[ -x "$PROGRESS" ] || fail "agent-build-progress.sh is missing or not executable"

LONG="$(printf 'x%.0s' $(seq 1 5000))"
# The old `--output-format json` object, byte for byte what the stream's result event holds.
RESULT='{"type":"result","subtype":"success","is_error":false,"duration_ms":754000,"duration_api_ms":600000,"num_turns":12,"result":"All done.","total_cost_usd":0.4321,"usage":{"input_tokens":1,"output_tokens":2,"cache_read_input_tokens":3,"cache_creation_input_tokens":4},"modelUsage":{"m":{"inputTokens":10,"outputTokens":20,"cacheReadInputTokens":30,"cacheCreationInputTokens":40,"costUSD":0.4321}}}'

# One assistant message per turn, each with its own id. Turns 1 to 12.
{
  echo '{"type":"system","subtype":"init","session_id":"s1","model":"m","tools":["Bash","Read"]}'
  n=1
  while [ "$n" -le 12 ]; do
    case "$n" in
      1) blk='{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"cargo build --release"}}' ;;
      2) blk='{"type":"tool_use","id":"t2","name":"Read","input":{"file_path":"/work/READ_MARKER_PATH.rs"}}' ;;
      3) blk='{"type":"tool_use","id":"t3","name":"Bash","input":{"command":"'"$LONG"'"}}' ;;
      4) blk='{"type":"tool_use","id":"t4","name":"Edit","input":{"file_path":"/work/src/lib.rs","old_string":"EDIT_BODY_MARKER","new_string":"x"}}' ;;
      5) blk='{"type":"tool_use","id":"t5","name":"Grep","input":{"pattern":"GREP_MARKER"}}' ;;
      6) blk='{"type":"tool_use","id":"t6","name":"Bash","input":{"command":"git config user.email someone@example.test; curl a%40example.test; echo b＠example.test"}}' ;;
      7) blk='{"type":"tool_use","id":"t7","name":"Write","input":{"file_path":"/work/new.txt","content":"WRITE_BODY_MARKER"}}' ;;
      8) blk='{"type":"tool_use","id":"t8","name":"MultiEdit","input":{"file_path":"/work/multi.rs","edits":[]}}' ;;
      9) blk='{"type":"tool_use","id":"t9","name":"Bash","input":{"command":"false"}}' ;;
      *) blk='{"type":"text","text":"THINKING_MARKER the agent talks"}' ;;
    esac
    printf '{"type":"assistant","message":{"id":"msg_%s","role":"assistant","content":[%s]},"session_id":"s1"}\n' "$n" "$blk"
    case "$n" in
      1) echo '{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"TOOL_OUTPUT_MARKER compiled fine","is_error":false}]}}' ;;
      9) printf '{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t9","content":"%s","is_error":true}]}}\n' "exit code 1: boom $(printf 'e%.0s' $(seq 1 400))" ;;
      10) echo '{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t9","content":[{"type":"text","text":"second error from a block list"}],"is_error":true}]}}' ;;
    esac
    n=$((n + 1))
  done
  echo "$RESULT"
} > "$base/stream.jsonl"

"$PROGRESS" "$base/result.json" < "$base/stream.jsonl" > "$base/out.txt" 2> "$base/err.txt" || fail "the script failed: $(cat "$base/err.txt")"
[ ! -s "$base/err.txt" ] || fail "the script wrote to stderr: $(cat "$base/err.txt")"

# 1 only the listed line kinds
ts='^\[[0-9]{2,}:[0-9]{2}\] '
bad="$(grep -v -E "${ts}(turn [0-9]+|tool (Bash|Edit|Write|MultiEdit): .*|ERROR [A-Za-z0-9_.-]+: .*|done: [a-z_]+, [0-9]+ turns, [0-9]+:[0-9]{2})\$" "$base/out.txt" || true)"
[ -z "$bad" ] || fail "an unlisted line kind appeared: $bad"
grep -q -E "${ts}turn 10\$" "$base/out.txt" || fail "no turn 10 line"
[ "$(grep -c -E "${ts}turn [0-9]+\$" "$base/out.txt")" -eq 1 ] || fail "turn lines are not one per 10 turns"
grep -q -E "${ts}tool Bash: cargo build --release\$" "$base/out.txt" || fail "no Bash tool line"
grep -q -E "${ts}tool Edit: /work/src/lib.rs\$" "$base/out.txt" || fail "no Edit tool line (the path, not the body)"
grep -q -E "${ts}tool Write: /work/new.txt\$" "$base/out.txt" || fail "no Write tool line"
grep -q -E "${ts}tool MultiEdit: /work/multi.rs\$" "$base/out.txt" || fail "no MultiEdit tool line"
grep -q -E "${ts}done: success, 12 turns, 12:34\$" "$base/out.txt" || fail "no done line (and no dollar amount): $(tail -1 "$base/out.txt")"
grep -q -E 'cost|\$|0\.4321' "$base/out.txt" && fail "a dollar amount reached the run log: $(cat "$base/out.txt")"
for marker in TOOL_OUTPUT_MARKER THINKING_MARKER EDIT_BODY_MARKER WRITE_BODY_MARKER GREP_MARKER All; do
  ! grep -q "$marker" "$base/out.txt" || fail "content leaked: $marker"
done

# 2 a 5,000 character command prints at most 100 characters
long_line="$(grep -E "${ts}tool Bash: xxxx" "$base/out.txt")" || fail "no long command line"
detail="${long_line#*tool Bash: }"
[ "${#detail}" -le 100 ] || fail "the command printed ${#detail} characters"
[ "${#detail}" -eq 100 ] || fail "the command was cut short of 100 (${#detail})"

# 3 a Read event prints nothing
! grep -q "READ_MARKER_PATH\|tool Read" "$base/out.txt" || fail "a Read event printed"

# 4 an error result prints an ERROR line, cut to 160 characters, tool named from its tool_use
err_line="$(grep -E "${ts}ERROR Bash: exit code 1" "$base/out.txt" | head -1)" || fail "no ERROR line"
edetail="${err_line#*ERROR Bash: }"
[ "${#edetail}" -eq 160 ] || fail "the error printed ${#edetail} characters, not 160"
grep -q -E "${ts}ERROR Bash: second error from a block list\$" "$base/out.txt" || fail "an error given as a block list printed no ERROR line"
[ "$(grep -c "ERROR" "$base/out.txt")" -eq 2 ] || fail "ERROR lines for non-errors"

# 5 an address is masked in every line
! grep -q -F "@" "$base/out.txt" || fail "an @ was printed"
! grep -q -i -F "%40" "$base/out.txt" || fail "a %40 was printed"
! grep -q "$(printf '\357\274\240')" "$base/out.txt" || fail "a full-width at sign was printed"
grep -q "someone\[at\]example.test" "$base/out.txt" || fail "the address was not masked in place"

# 6 the result file is the stream's result event, byte for byte, and the usage report reads it
printf '%s\n' "$RESULT" > "$base/old-shape.json"
cmp "$base/result.json" "$base/old-shape.json" || fail "the result file differs from the old shape"
report="$("$here/agent-build-report.sh" "$base/result.json" claude-sonnet-5-5)" || fail "the usage report could not read it"
echo "$report" | grep -q -F -- "- Turns: 12" || fail "the report lost the turns: $report"
echo "$report" | grep -q -F -- "- Output tokens: 20" || fail "the report lost the tokens: $report"
echo "$report" | grep -q -i -E 'cost|usd|0\.4321' && fail "the report carries a dollar amount: $report"

# the last result event wins; a stream with no result writes no file; junk lines print nothing
printf '%s\n%s\n' '{"type":"result","subtype":"error_max_turns","num_turns":1,"total_cost_usd":0}' "$RESULT" | "$PROGRESS" "$base/r2.json" > "$base/o2.txt"
cmp "$base/r2.json" "$base/old-shape.json" || fail "the last result event did not win"
printf '%s\n' 'not json at all' '{"type":"system","subtype":"init"}' '[1,2]' | "$PROGRESS" "$base/r3.json" > "$base/o3.txt"
[ ! -s "$base/o3.txt" ] || fail "junk lines printed: $(cat "$base/o3.txt")"
[ ! -e "$base/r3.json" ] || fail "a stream with no result wrote a result file"
printf '%s\n' '{"type":"result","subtype":"success","num_turns":2,"total_cost_usd":1}' | "$PROGRESS" "$base/r4.json" > "$base/o4.txt"
grep -q -E "${ts}done: success, 2 turns, [0-9]+:[0-9]{2}\$" "$base/o4.txt" || fail "a result with no duration: $(cat "$base/o4.txt")"
# jq failing at once (a stub jq first on PATH that exits 1) must not close the pipe on the writer:
# the writer here is claude's stand-in, 3 MB (far past a pipe buffer) from head. If the script
# stopped reading, head would die of SIGPIPE (status 141). The writer's own status is read from
# PIPESTATUS, because the script's exit code is 0 either way.
mkdir "$base/stub"
printf '%s\n' '#!/bin/sh' 'exit 1' > "$base/stub/jq"
chmod +x "$base/stub/jq"
head -c 3000000 /dev/zero | PATH="$base/stub:$PATH" "$PROGRESS" > /dev/null 2>&1
writer_status="${PIPESTATUS[0]}"
[ "$writer_status" -eq 0 ] || fail "a failing jq closed the pipe on the writer (status $writer_status)"

# 7 one event is one line: a newline, a carriage return or a tab inside a Bash command or an error
# text must not start a second line, so an injected `::error::` or `::add-mask::` never begins a line
# (GitHub reads a workflow command only at the start of a line). Every printed line starts [mm:ss].
{
  echo '{"type":"assistant","message":{"id":"i1","role":"assistant","content":[{"type":"tool_use","id":"ti1","name":"Bash","input":{"command":"echo hi\n::error::INJECT_CMD\r::add-mask::secret\tend"}}]}}'
  echo '{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"ti1","content":"bad\n::error::INJECT_ERR\r::stop-commands::x\nmore","is_error":true}]}}'
} | "$PROGRESS" "$base/r5.json" > "$base/o5.txt"
[ "$(wc -l < "$base/o5.txt" | tr -d ' ')" -eq 2 ] || fail "an injected newline made extra lines: $(cat "$base/o5.txt")"
[ "$(grep -c -E "${ts}" "$base/o5.txt")" -eq 2 ] || fail "a printed line does not start with the [mm:ss] prefix: $(cat "$base/o5.txt")"
! grep -q -E '^::' "$base/o5.txt" || fail "a workflow command starts a line"
! grep -q "$(printf '\r')" "$base/o5.txt" || fail "a carriage return was printed"
grep -q -E "${ts}tool Bash: echo hi ::error::INJECT_CMD" "$base/o5.txt" || fail "the command line is not one line: $(cat "$base/o5.txt")"
grep -q -E "${ts}ERROR Bash: bad ::error::INJECT_ERR" "$base/o5.txt" || fail "the error line is not one line: $(cat "$base/o5.txt")"

# the legacy `##[command]` form is read by the runner ANYWHERE in a line, so no printed line may
# hold `##[`, whether it came from a command or from an error text (also when it is split by the cut)
{
  echo '{"type":"assistant","message":{"id":"j1","role":"assistant","content":[{"type":"tool_use","id":"tj1","name":"Bash","input":{"command":"echo ##[add-mask]x ##[stop-commands]t ###[error]fake"}}]}}'
  echo '{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"tj1","content":"oops ##[error]fake ##[add-mask]y","is_error":true}]}}'
} | "$PROGRESS" "$base/r6.json" > "$base/o6.txt"
[ "$(wc -l < "$base/o6.txt" | tr -d ' ')" -eq 2 ] || fail "the ##[ events did not print two lines: $(cat "$base/o6.txt")"
! grep -q -F '##[' "$base/o6.txt" || fail "a line holds ##[ (a runner command mid-line): $(cat "$base/o6.txt")"
grep -q -F 'tool Bash: echo # #[add-mask]x' "$base/o6.txt" || fail "the ##[ text was dropped, not broken: $(cat "$base/o6.txt")"

echo "ok: agent-build-progress tests passed"
