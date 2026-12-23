#!/usr/bin/env bash
# Short progress and error lines for an agent build's run log.
#
#   claude ... --output-format stream-json --verbose | tee stream.jsonl | scripts/agent-build-progress.sh [result.json]
#
# Reads Claude Code's stream-json (one JSON object per line) on stdin and prints ONE short line per
# event that matters, and nothing else. The prefix is the time since the first event, [mm:ss]:
#
#   [mm:ss] turn N                               every 10 turns
#   [mm:ss] tool <name>: <first 100 characters>  Bash (the command), Edit, Write, MultiEdit (the file path)
#   [mm:ss] ERROR <tool>: <first 160 characters> a tool result that is an error
#   [mm:ss] done: <subtype>, <turns> turns, <mm:ss>
#
# Never printed: what the agent says, Read, Grep and Glob calls, file contents, tool output, and any dollar amount
# (the repository is public; the cost of a run lives only in the private spend ledger, docs/AGENT_BUILDS.md, Spend cap).
#
# Masking: every printed line has "@", "%40" (any letter case) and the full-width at sign (U+FF20)
# replaced by "[at]", so an address in a command or an error never reaches the log. Control
# characters and line breaks become spaces, so one event is one line. "##[" becomes "# #[" because the
# runner reads the legacy `##[command]` form anywhere in a line, not only at its start. The text is cut after masking,
# so a line never passes its limit. GitHub masks the secrets on its own.
#
# The optional argument is the result file. It gets the LAST `result` event of the stream, the raw
# line as Claude Code printed it, which is the object `--output-format json` printed before (the
# publish job and the usage comment read it). With no result event the file is not written.
#
# The stream is UNTRUSTED (the agent can print anything through its tools): the tool name is
# allowed through only as a short plain word, the subtype only as lowercase letters and underscores,
# every number is coerced. Whatever happens the script reads stdin to its end, so a failure here can
# never close the pipe on claude. Needs jq (the runner has it). Bash 3.2. Tested by
# scripts/test-agent-build-progress.sh.

set -u
[ "$#" -le 1 ] || { echo "usage: $0 [result.json]" >&2; cat > /dev/null; exit 2; }
result_file="${1:-}"

# Always read to the end, however the rest goes.
trap 'cat > /dev/null' EXIT

read -r -d '' PROGRAM <<'JQ' || true
def g(f): try f catch null;
def mask: gsub("@"; "[at]") | gsub("%40"; "[at]"; "i") | gsub("＠"; "[at]") | gsub("##\\["; "# #[");
def clean($n): (if type == "string" then . else tostring end) | mask | gsub("[\u0000-\u001f\u007f]+"; " ") | .[0:$n];
def pad: tostring | if length < 2 then "0" + . else . end;
def mmss($s): ($s | floor) as $s | "\($s / 60 | floor | pad):\($s % 60 | pad)";
def num: (tonumber? // 0) | if . < 0 then 0 else . end;
def toolname: if type == "string" and test("^[A-Za-z0-9_.-]{1,40}$") then . else "tool" end;
def shown: . == "Bash" or . == "Edit" or . == "Write" or . == "MultiEdit";
def blocks: [g(.message.content) | arrays | .[] | objects];

foreach (inputs | {raw: ., e: (try fromjson catch null)}) as $in (
  {t0: null, turns: 0, lastid: null, names: {}, out: [], res: null};
  ($in.e) as $e
  | (.t0 // now) as $t0
  | .t0 = $t0
  | .out = [] | .res = null
  | (now - $t0) as $el
  | "[\(mmss($el))] " as $ts
  | if ($e | type) != "object" then .
    elif $e.type == "assistant" then
      (g($e.message.id) | if type == "string" then . else null end) as $id
      | (if $id == null or $id != .lastid then 1 else 0 end) as $new
      | .turns += $new
      | .lastid = $id
      | (if $new == 1 and .turns % 10 == 0 then .out += [$ts + "turn \(.turns)"] else . end)
      | reduce ($e | blocks[] | select(.type == "tool_use")) as $b (.;
          ($b.name | toolname) as $n
          | (if ($b.id | type) == "string" then .names[$b.id[0:80]] = $n else . end)
          | if ($n | shown) then
              (if $n == "Bash" then g($b.input.command) else g($b.input.file_path) end) as $d
              | .out += [$ts + "tool \($n): " + (($d // "") | clean(100))]
            else . end)
    elif $e.type == "user" then
      . as $s
      | reduce ($e | blocks[] | select(.type == "tool_result" and .is_error == true)) as $b (.;
          (if ($b.tool_use_id | type) == "string" then ($s.names[$b.tool_use_id[0:80]] // "tool") else "tool" end) as $n
          | ($b.content
             | if type == "string" then .
               elif type == "array" then ([.[] | objects | .text? | strings] | join(" "))
               else "" end) as $t
          | .out += [$ts + "ERROR \($n): " + ($t | clean(160))])
    elif $e.type == "result" then
      (g($e.subtype) | if type == "string" and test("^[a-z_]{1,40}$") then . else "unknown" end) as $sub
      | (g($e.num_turns) | num | floor) as $nt
      | (g($e.duration_ms) | num / 1000) as $dur
      | .res = $in.raw
      | .out += [$ts + "done: \($sub), \($nt) turns, \(mmss(if $dur > 0 then $dur else $el end))"]
    else . end;
  (.out[] | "P" + .), (if .res != null then "R" + .res else empty end)
)
JQ

# jq prints "P<line>" for a progress line and "R<raw result event>" for a result event; this loop
# splits them. A jq that fails ends the loop, and the trap drains what is left.
while IFS= read -r line; do
  case "$line" in
    P*) printf '%s\n' "${line#P}" ;;
    R*) if [ -n "$result_file" ]; then printf '%s\n' "${line#R}" > "$result_file"; fi ;;
  esac
done < <(jq -n -R -r --unbuffered "$PROGRAM" 2> /dev/null)
exit 0
