Cloud review (Group decision stopped)
Head: 679a30ebf688e1ce3616bb20b7c5204ae536d022
VERDICT: APPROVE

# A group decision that stopped counting: review 2

Branch `claude/eager-thompson-gbkcu7`, the one commit after d82a870bd53940130639374c7f036657e9c656b9.

Both must-fixes of review 1 are repaired and no new one came up.

**This approval is for this piece only.** The must-fix of `row-severity-seen-1.md` (a decision that is
changed while it waits loses the severity it was shown) is still in the branch. The branch isn't ready to
land until "Row severity seen 2".

## The must-fixes of review 1

1. **An Engine Check correction made the stopped decision count again.** Done. Both corrections confirm such
   a row now, for Ignored and for False positive. The request still names the record it takes the place of,
   so the row stays a problem for the client and the trail is whole.
2. **The same decision on the row was lost when the server was away.** Done. The page's own list no longer
   holds a stopped decision as stored, so the new one is sent, once.

## What I tried against the second repair

Leaving a stored record out of that list could have made the page send or take back something by itself. It
doesn't. Run with the queue and a made-up store:

| Case | Result |
| --- | --- |
| Restart without the server, from a draft saved while the decision counted | the row is open at the next read, nothing is sent |
| Decision stored, its answer lost | found, not sent twice |
| Changed twice while the server was away, back to the old state | sent once, names the group's record |
| Decided by someone else meanwhile | theirs stays |
| Undone in another window after it arrived | open again, nothing is sent |

By reading: the screen takes its decisions over from the same read, so an old copy can't bring one back.

## Later

- **An undo after a lost answer takes both records back.** The new decision was stored, its answer was lost and
  the reviewer pressed Undo while it waited. Then the group's old record on that row is taken back too. The
  row is open either way, so nothing passes. But if its severity comes down again later, the group's
  decision doesn't count for it any more and it has to be decided once more. The user guide says that Undo
  brings it back as it was.

Of the "Later" list of review 1, the plan of the fix work, the words for code that wasn't found and the
sentence on the Queue are done. "The group was decided after it was set" stays open, as the commit says.

## What was run

- **My cases:** the five in the table and the undo under "Later", in the queue with a made-up store.
- **Author's tests:** 1,514 of ui-core, 303 of the shared types, 39 of the server in three programs and 34
  click-throughs (this piece, group severity, Engine Check, lost decisions, the queue) pass. The new
  click-through repeats the case of must-fix 2 in the whole app.
- **Not run again:** my random reviews. This commit changes one phrase in what the server answers and no
  server logic. The page's unit tests and the rest of the server's weren't run here.
- **GitHub:** format, clippy and the small gates are green. "Changed crate tests (light set)" was cancelled
  half a minute after the next commit was pushed, so "Camerata governs its own code" is red here. No test
  failed, but GitHub has no full result for this head. The commit before it was green.

## For the owner

"Should have been escalated" and "should not have been escalated" now confirm a row whose group decision
stopped counting. The form still doesn't say which decision it writes. The user guide does.
