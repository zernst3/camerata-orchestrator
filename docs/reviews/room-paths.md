Cloud review (room paths)
Head: 80740666fc6f5750d0c4c86e3312d48b217bafee
VERDICT: CHANGES

The room is as tight as before, and I found nothing in the first half that must change. In the second half one thing must: a reply read in part can lose an escalation, and the run counts as complete. It is a small change in one place.

## Must be fixed

**An escalation that the reply files in the wrong place is dropped, and the run is complete.** (`group_review.rs`, `Stage2Reply::read` with `in_part`)

`outliers` and `escalations` have nearly the same form (`index`, `reason`, `why`), so an escalation in the wrong list is a likely slip. From the second reply on, such an item is an "outlier that cannot be read" and is left out. The code and `docs` give the reason why escalations are read strictly: a dropped one "would take a site the architect must look at out of the queue unseen". This does exactly that.

Input: five sites of one rule, both replies the same and otherwise whole, `escalations` empty and

```json
"outliers": [{"index": 4, "reason": "data_loss", "why": "deletes every row"}]
```

| | before (8a91e998c) | now |
|---|---|---|
| the rule | failed part | reviewed |
| the run | incomplete, "1 part failed (group review)" | complete |
| site 4 | nothing, but the failure is shown | not in the queue, no mark, no reason |

The same happens with `"rank": 1` beside it ("has a field the schema does not have: `rank`"), with a row rated critical, and when the list `escalations` stands inside a rule group (`subgroups[0].escalations`): the group is left out and the escalations in it go too. The only trace is the operator note. It names the reason, but not the site, and the app doesn't show it to the reviewer ("Later" 1).

What would do: in `read_items` turn the whole reply down, as for an unreadable escalation, when the item left out carries something of an escalation or a disagreement: an outlier whose `reason` is on the escalation list and not on the outlier list, an outlier with `rank`, `field` or `mine`, a rule group with `escalations`, `outliers` or `disagreements` in it. The last try then still has its chance, and after it the part is a failed part, as before. A test for each form belongs with it.

## A. The room

**It is as tight as before.** I found no record in which a path outside passes that this very call did not make itself.

### 1. `own_files.rs` and `parse_session_in`

80,000 random session records went through the old and the new code: 40,000 with many kinds of path, 40,000 with few paths, so that Write, Edit, Read and Grep often meet in the same file. A third reading of the rule, written on its own, judged each path. Every path that was outside before and is not now is one of these, without exception:

- a Write below this room's own scratch folder that Claude Code's record calls `create`, and what comes after it in that same file (Write, Edit, Read, Grep);
- a Write or an Edit there that was refused.

No path is newly outside, and what counts as read is the same (a search in the agent's own note is no longer entered as a search of the room, which is right). Tried by hand or in the random records, all outside:

| Made up | Result |
|---|---|
| another session's id, another room's folder, another user's `claude-502` | outside |
| `..`, `./`, a doubled slash below the temp folder, a link as the file, a folder on the way or the scratch folder | outside |
| `Scratchpad`, `/private/TMP`, the room's name in small letters (a Mac would open the same file) | outside, the careful side |
| a file that was there (`update`), then read | outside |
| a tool result whose text is `{"type":"create"}`, `create` one level deeper, in a list or in capitals | outside |
| two results in one record that says `create` | outside |
| a Read before the Write, an Edit of a file this call did not make, a Write without a result | outside |
| Glob, LS or Grep on the scratch folder or its parents | outside |

A refused Write passes for any session id, but only below this room's own project folder. It wrote nothing and showed nothing, so that is right. A refused Read stays outside.

### 2. `room_scratch_denials`

It only makes deny rules, so it can't open anything. Brackets, `*`, `?` and `\` are escaped, spaces need nothing. A room below `/tmp/claude-…` gets no rule for that base. See "Later" 3 for the one form in which it could close the room.

### 3. The second attempt

- **Exactly once, only for this reason.** There is no loop, and only a failure that starts with the transport's own prefix counts.
- **Nothing of the first attempt is left.** The room, the conversation and the output folder are new; answer, trace and problems are dropped.
- **Costs.** Both attempts are on the meter, the first one also as wasted. The run's folder keeps the whole spend (`RunSpend`), so a resume with a spend limit counts the discarded attempt too, although the stored part holds only the second one's figures.
- **Stops.** The operator's stop, the outage stop, the projection and the spend limit are asked before the second attempt, with a permit of its own. If one says no, the part is a failed part and the run is incomplete.
- **Calls with an API key** never give that failure, and nothing else in their way has changed.

## B. The malformed reply

### 1. Can a row lose something?

60,000 replies, each a whole one with one to three random faults: 7,335 are still whole and give the same in both ways of reading, 15,907 can be read in part, 36,758 are turned down. In every one read in part all escalations and all disagreements are there, and each group and outlier is either read or named as left out. The hole above is one of *place*: the item stood in a list where it may be left out.

1,500 of them through the whole step:

- **Place:** every row is in exactly one group. Rows whose group can't be read keep the place and the cause the grouping gave them. If the reply also forgot a site altogether, that one counts among the kept ones and not as "not placed"; the note's number includes it.
- **Severity and hold:** never changed by a reply read in part.
- **An outlier that is left out** takes with it the mark, the check that the summary names the site, and for `could_be_intentional` and `different_object` the "possible false alarm" sign. The row stays a problem, so that is the careful side.
- **Something worse in the whole reply?** Apart from the hole above, only text: the summary of a group that can't be read.

### 2. When is it still a failure?

No JSON, a top field missing or of the wrong kind, an escalation or disagreement that can't be read, no readable group at all: turned down three times, then a failed part and an incomplete run, as before. In all 1,500 runs "three calls and nothing read", "failed part" and "incomplete" went together. A big rule with one part read in part and one failed is a failed part and incomplete, with the note beside it. A failed summary over the parts is a failed part too.

### 3. Without end?

No. At most three calls for a rule, two for a site in stage 1, in the live way and in batches. A reply that is cut off gets twice the room once, and no last try if that is cut off too. A stored reply read in part is not paid for again on a resume.

## Tests

28 deliberate breaks, each against the 618 tests of these files: 22 were noticed, one of them by hanging (the first permit not given back). Not noticed:

- `create` taken from a record with several results (the made-up session in A 1 catches it);
- the temp folder `claude-<id>` itself being a link;
- the projection not asked before the second attempt;
- a last try after a retry that was cut off;
- the note without the outliers that were left out;
- `create` on a refused result: changes nothing, because a refused Write is judged elsewhere.

The first five deserve a small test each. The first two hold the room tight.

## Later

1. **The note is in a place the reviewer doesn't see.** It is printed on the command line under "BATCH RUNNER NOTES", in the failure report under "Spend this run's ledger cannot count", and no failure report is written when it is the only thing there. Before, the same event was a failed part that everyone saw. A heading of its own, or a sign on the rule in the app ("read in part, N sites as grouped"), would be better.
2. **The note takes the model's text as it is.** A `reason` of 200,000 characters gives a note of 200,333, and a key-shaped text in it stands in the ledger and on the command line in clear. The same text in a failed part goes through `scrub_message`, which shortens it and blanks the key. Best done with the must-fix, it is one call.
3. **A room below `/private/tmp/claude-…` keeps the rule for `/tmp/claude-…`** (the test expects it). On a Mac both are the same folder. If Claude Code resolves the link before it compares, the rule closes the room's own output folder and each part fails. Leaving out both rules when the room is below either base would be safe. I couldn't try it without a Mac.
4. `plain_parts` checks the plain form only below the base: `/private//tmp/claude-501/…` and `/private/./tmp/…` pass for a note, though its comment says no doubled slash does. It is the same file, so nothing is opened.
5. `ScratchNotes::new` says "the first record", and the last `init` record counts. No harm seen.
6. When the second attempt isn't allowed, the usable findings of the first are gone, where before they stood beside the failed part. The same goes for a later step (rules, repair) that leaves the room after a finished review. The reason says so, and it follows from "nothing of the first attempt".
7. Stage 1 now pays one more call for each site whose reply isn't a verdict. The estimate before a run doesn't count it.

## What was run

- The tests of both halves at this head: 671 pass, one fails. That one wants the work folder outside `/tmp`, where mine is, and fails at `8a91e998c` too. Nine more that match the names need a download of Typst that isn't possible here; they fail the same way at `8a91e998c`.
- `camerata-llm` and `camerata-api-types`: all pass. `cargo fmt --check` is clean.
- Not run: the two tests with 30,000 sites (one that I timed at `8a91e998c` didn't end within its 110 seconds here either), a real call of Claude Code, a Mac, clippy, the other crates' tests.
