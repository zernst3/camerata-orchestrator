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
#   [mm:ss] done: <subtype>, <turns> turns, <mm:ss>, cost $<n> (client estimate)
#
# The real cost meter (#1323, openrouter runs only; with no AGENT_PRICES_FILE nothing below happens
# and the lines above are exactly as before). Environment:
#   AGENT_PRICES_FILE     the prices JSON from scripts/agent-build-prices.sh (USD per token)
#   AGENT_COST_CAP_USD    the cap; when the metered cost passes it the script sends SIGTERM to the
#                         process id in AGENT_STOP_PID_FILE (once), and the last line reads
#                         `done: stopped at the real cost cap ($x.xx of $y)`. When the signal was
#                         not sent (no process id, or the kill failed) the run goes on, so the last
#                         line reads `done: passed the real cost cap ($x.xx of $y), the stop was
#                         not sent (no_pid|failed)` and the result's own done line is kept above it
#   AGENT_STOP_PID_FILE   a file holding the process id to stop (the workflow writes it before exec)
#   AGENT_COST_FILE       written at the end: numbers only (cost, tokens, capped, stop signal)
#   AGENT_COST_NOW        test hook: the clock in epoch seconds (the real clock when unset)
# Each assistant message's usage is counted once by message.id (a repeated id adds only what grew)
# and priced at the price in effect now (weekday UTC windows can double it). The every-10-turns line
# gains `, cost $x.xx`.
#
# Never printed: what the agent says, Read, Grep and Glob calls, file contents, tool output.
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

# The meter's inputs, each checked; anything odd turns that part off and says so on stderr.
prices_json=null
if [ -n "${AGENT_PRICES_FILE:-}" ]; then
  prices_json="$(jq -c 'if ([.prompt, .completion, .cache_read, .cache_write] | all(type == "number" and . >= 0))
    then {source: (.source | if . == "live" or . == "fallback" then . else "unknown" end),
          prompt, completion, cache_read, cache_write,
          overrides: [(.overrides // [])[] | objects | select([.prompt, .completion, .cache_read, .cache_write] | all(type == "number" and . >= 0))]}
    else null end' "$AGENT_PRICES_FILE" 2> /dev/null)" || prices_json=null
  [ -n "$prices_json" ] || prices_json=null
  [ "$prices_json" != null ] || echo "agent-build-progress: the prices file is unusable, so there is no real cost meter" >&2
fi
cap_json=null
case "${AGENT_COST_CAP_USD:-}" in
  '') ;;
  *) if [[ "$AGENT_COST_CAP_USD" =~ ^[0-9]{1,2}(\.[0-9]{1,2})?$ ]]; then
       cap_json="$AGENT_COST_CAP_USD"
     else
       echo "agent-build-progress: AGENT_COST_CAP_USD is not a number, so there is no real cost cap" >&2
     fi ;;
esac
now_json=null
if [[ "${AGENT_COST_NOW:-}" =~ ^[0-9]{1,12}$ ]]; then now_json="$AGENT_COST_NOW"; fi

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
def money: (. * 100 | round) as $c | "\($c / 100 | floor).\($c % 100 | pad)";
def tokn: (tonumber? // 0) | if . < 0 then 0 else floor end;
# The price in effect at epoch second $t: the first weekday window that holds it, else the base price.
def price_at($pr; $t):
  ($t | floor) as $t
  | ($t | strftime("%A") | ascii_downcase) as $day
  | ($t | strftime("%H%M") | tonumber) as $hm
  | (first($pr.overrides[]?
      | select((.utc_days | index($day)) != null
               and (.utc_start == null
                    or ((.utc_start) as $s | ((.utc_end // 0) | if . == 0 then 2400 else . end) as $e
                        | if $s < $e then ($hm >= $s and $hm < $e) else ($hm >= $s or $hm < $e) end))))
     // $pr);
def mx($a; $b): if $a > $b then $a else $b end;

foreach (inputs | {raw: ., e: (try fromjson catch null)}) as $in (
  {t0: null, turns: 0, lastid: null, names: {}, out: [], res: null, sig: [],
   seen: {}, nmsg: 0, i: 0, o: 0, cr: 0, cw: 0, cost: 0, stopmsg: null, coststop: null};
  ($in.e) as $e
  | (.t0 // now) as $t0
  | .t0 = $t0
  | .out = [] | .res = null | .sig = []
  | (now - $t0) as $el
  | "[\(mmss($el))] " as $ts
  | if ($e | type) != "object" then .
    elif $e.type == "assistant" then
      (g($e.message.id) | if type == "string" then . else null end) as $id
      | (if $id == null or $id != .lastid then 1 else 0 end) as $new
      | .turns += $new
      | .lastid = $id
      | (if $prices != null then
           (g($e.message.usage) | objects // {}) as $u
           | ($id // ("n" + (.turns | tostring))) as $key
           | (.seen[$key] // {i: 0, o: 0, cr: 0, cw: 0}) as $p0
           | {i: mx($p0.i; ($u.input_tokens | tokn)), o: mx($p0.o; ($u.output_tokens | tokn)),
              cr: mx($p0.cr; ($u.cache_read_input_tokens | tokn)), cw: mx($p0.cw; ($u.cache_creation_input_tokens | tokn))} as $p1
           | price_at($prices; ($nowfix // now)) as $px
           | (if .seen[$key] == null then .nmsg += 1 else . end)
           | .seen[$key] = $p1
           | .i += ($p1.i - $p0.i) | .o += ($p1.o - $p0.o) | .cr += ($p1.cr - $p0.cr) | .cw += ($p1.cw - $p0.cw)
           | .cost += (($p1.i - $p0.i) * $px.prompt + ($p1.o - $p0.o) * $px.completion
                       + ($p1.cr - $p0.cr) * $px.cache_read + ($p1.cw - $p0.cw) * $px.cache_write)
           | (if $cap != null and .cost > $cap and .stopmsg == null
              then .stopmsg = .nmsg | .coststop = .cost | .sig += ["S"] else . end)
           | .sig += ["K" + ({final_line: ($ts + "done: stopped at the real cost cap ($\((.coststop // .cost) | money) of $\($cap // 0 | money))"),
                              unsent_line: ($ts + "done: passed the real cost cap ($\((.coststop // .cost) | money) of $\($cap // 0 | money)), the stop was not sent"),
                              cost_usd: (.cost * 10000 | round / 10000), input_tokens: .i, output_tokens: .o,
                              cache_read_tokens: .cr, cache_write_tokens: .cw, messages: .nmsg,
                              capped: (.stopmsg != null), cap_usd: $cap, stopped_after_message: .stopmsg,
                              cost_at_stop: (if .coststop == null then null else (.coststop * 10000 | round / 10000) end),
                              price_source: $prices.source} | tojson)]
         else . end)
      | (if $new == 1 and .turns % 10 == 0
         then .out += [$ts + "turn \(.turns)" + (if $prices != null then ", cost $\(.cost | money)" else "" end)]
         else . end)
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
      | (g($e.total_cost_usd) | num | . * 10000 | round / 10000) as $cost
      | .res = $in.raw
      | (if $prices == null
         then .out += [$ts + "done: \($sub), \($nt) turns, \(mmss(if $dur > 0 then $dur else $el end)), cost $\($cost) (client estimate)"]
         elif .stopmsg != null then
           .sig += ["D" + $ts + "done: \($sub), \($nt) turns, \(mmss(if $dur > 0 then $dur else $el end)), cost $\(.cost | money) (OpenRouter prices)"]
         else .out += [$ts + "done: \($sub), \($nt) turns, \(mmss(if $dur > 0 then $dur else $el end)), cost $\(.cost | money) (OpenRouter prices)"]
         end)
    else . end;
  (.out[] | "P" + .), (.sig[]), (if .res != null then "R" + .res else empty end)
)
JQ

# jq prints "P<line>" for a progress line, "R<raw result event>" for a result event, "K<json>" for
# the meter's state after each assistant message, "S" once when the cap is passed and "D<line>" for
# the result's done line of a capped run (held: it is printed only when the stop was not sent, since a
# sent stop ends the run with one done line); this loop splits them. A jq that fails ends the loop,
# and the trap drains what is left.
lastk=""
held_done=""
stop_signal=none
while IFS= read -r line; do
  case "$line" in
    P*) printf '%s\n' "${line#P}" ;;
    R*) if [ -n "$result_file" ]; then printf '%s\n' "${line#R}" > "$result_file"; fi ;;
    K*) lastk="${line#K}" ;;
    D*) held_done="${line#D}" ;;
    S)
      # Once. A missing or odd process id is recorded, never fatal: the run goes on and the
      # recorded cost says the stop was not sent.
      pid="$(head -c 12 "${AGENT_STOP_PID_FILE:-/nonexistent}" 2> /dev/null | tr -d '\n')"
      if [[ "$pid" =~ ^[0-9]{1,9}$ ]] && [ "$pid" -gt 1 ]; then
        if kill -TERM "$pid" 2> /dev/null; then stop_signal=sent; else stop_signal=failed; fi
      else
        stop_signal=no_pid
      fi
      ;;
  esac
done < <(jq -n -R -r --unbuffered --argjson prices "$prices_json" --argjson cap "$cap_json" --argjson nowfix "$now_json" "$PROGRAM" 2> /dev/null)

# The end: a cost file for the usage comment, and the capped run's last line.
if [ "$prices_json" != null ]; then
  [ -n "$lastk" ] || lastk='{"cost_usd":0,"input_tokens":0,"output_tokens":0,"cache_read_tokens":0,"cache_write_tokens":0,"messages":0,"capped":false,"stopped_after_message":null,"cost_at_stop":null,"final_line":""}'
  if [ -n "${AGENT_COST_FILE:-}" ]; then
    printf '%s' "$lastk" | jq --arg stop "$stop_signal" --argjson cap "$cap_json" --argjson prices "$prices_json" \
      'del(.final_line, .unsent_line) | .cap_usd = $cap | .price_source = $prices.source | .stop_signal = $stop' > "$AGENT_COST_FILE" 2> /dev/null || true
  fi
  if [ "$(printf '%s' "$lastk" | jq -r '.capped' 2> /dev/null)" = true ]; then
    if [ "$stop_signal" = sent ]; then
      printf '%s\n' "$(printf '%s' "$lastk" | jq -r '.final_line')"
    else
      # The cap was passed and nothing was stopped: the run's own done line stays, and the last line
      # says what happened. A stop that was not sent never reads as a stop.
      if [ -n "$held_done" ]; then printf '%s\n' "$held_done"; fi
      printf '%s (%s)\n' "$(printf '%s' "$lastk" | jq -r '.unsent_line')" "$stop_signal"
    fi
  fi
fi
exit 0
