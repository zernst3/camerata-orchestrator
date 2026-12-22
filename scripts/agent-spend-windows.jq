# The rolling windows of one provider over the ledger's entries (an array on input). Used by agent-spend-lib.sh.
# Arguments: $now (epoch seconds), $provider, $daycap and $weekcap (cents), $subcap (a count).
# A malformed entry is an error, so the caller refuses: an unreadable ledger is never read as an empty one.
#
#   maxrun   the largest single run's cost for the provider in the last 7 days (a run is all its sessions), 0 with none.
#            Only priced entries count: an entry charged in place of an unreadable session (basis starting `charged`) never
#            becomes the largest run, so one withheld run cannot refuse every later run.
#   day/week total   the provider's api spend in the window; refused when total + maxrun is above the cap;
#            reset   the first time, with no new spend, that the window total plus the largest run (both as they will be then: entries leave
#                    their window, and the largest run changes when a run leaves the 7 days) is back at or under the cap
#   sub      the subscription sessions in the last 24 hours: count, and refused at or above $subcap
def need($t): if type == $t then . else error("bad ledger entry") end;
(if type == "array" then . else error("bad ledger") end
 | map(if type == "object" then
         {ts: (.ts | need("number")), c: (.cost_cents | need("number")), p: (.provider | need("string")), a: (.auth | need("string")), b: ((.basis // "computed") | need("string")),
          r: ((.run_id | need("number") | tostring) + "-" + ((.attempt // 1) | need("number") | tostring))}
       else error("bad ledger entry") end)) as $all
| ($all | map(select(.p == $provider and .a == "api"))) as $api
| def maxrun_at($t): $api | map(select(.ts > $t - 604800 and (.b | startswith("charged") | not))) | group_by(.r) | map(map(.c) | add) | max // 0;
  def total_at($t; $w): $api | map(select(.ts > $t - $w) | .c) | add // 0;
  maxrun_at($now) as $maxrun
| def win($w; $cap):
    ($api | map(select(.ts > $now - $w)) | sort_by(.ts)) as $in
    | ($in | map(.c) | add // 0) as $total
    | {total: $total,
       refused: (($total + $maxrun) > $cap),
       reset: (if ($total + $maxrun) > $cap
               then ([$api[] | (.ts + $w, .ts + 604800)] | map(select(. > $now)) | unique
                     | map(select(total_at(.; $w) + maxrun_at(.) <= $cap)) | first // null)
               else null end)};
  ($all | map(select(.a == "subscription" and .p == "anthropic" and .ts > $now - 86400)) | sort_by(.ts)) as $sub
| {maxrun: $maxrun,
   day: win(86400; $daycap),
   week: win(604800; $weekcap),
   sub: {count: ($sub | length),
         refused: (($sub | length) >= $subcap),
         reset: (if ($sub | length) >= $subcap then ($sub[($sub | length) - $subcap].ts + 86400) else null end)}}
