# The rolling windows of one provider over the ledger's entries (an array on input). Used by agent-spend-lib.sh.
# Arguments: $now (epoch seconds), $provider, $daycap and $weekcap (cents), $subcap (a count).
# A malformed entry is an error, so the caller refuses: an unreadable ledger is never read as an empty one.
#
#   maxrun   the largest single run's cost for the provider in the last 7 days (a run is all its sessions), 0 with none
#   day/week total   the provider's api spend in the window; refused when total + maxrun is above the cap;
#            reset   the time the window drops back under the cap with no new spend (null when no entry leaving helps)
#   sub      the subscription sessions in the last 24 hours: count, and refused at or above $subcap
def need($t): if type == $t then . else error("bad ledger entry") end;
(if type == "array" then . else error("bad ledger") end
 | map(if type == "object" then
         {ts: (.ts | need("number")), c: (.cost_cents | need("number")), p: (.provider | need("string")), a: (.auth | need("string")),
          r: ((.run_id | need("number") | tostring) + "-" + ((.attempt // 1) | need("number") | tostring))}
       else error("bad ledger entry") end)) as $all
| ($all | map(select(.p == $provider and .a == "api"))) as $api
| ($api | map(select(.ts > $now - 604800)) | group_by(.r) | map(map(.c) | add) | max // 0) as $maxrun
| def win($w; $cap):
    ($api | map(select(.ts > $now - $w)) | sort_by(.ts)) as $in
    | ($in | map(.c) | add // 0) as $total
    | {total: $total,
       refused: (($total + $maxrun) > $cap),
       reset: (reduce range(0; ($in | length)) as $i ({s: 0, t: null};
                 .s += $in[$i].c
                 | if .t == null and (($total - .s + $maxrun) <= $cap) then .t = ($in[$i].ts + $w) else . end) | .t)};
  ($all | map(select(.a == "subscription" and .p == "anthropic" and .ts > $now - 86400)) | sort_by(.ts)) as $sub
| {maxrun: $maxrun,
   day: win(86400; $daycap),
   week: win(604800; $weekcap),
   sub: {count: ($sub | length),
         refused: (($sub | length) >= $subcap),
         reset: (if ($sub | length) >= $subcap then ($sub[($sub | length) - $subcap].ts + 86400) else null end)}}
