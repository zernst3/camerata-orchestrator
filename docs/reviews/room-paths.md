Cloud review (room paths)
Head: d7f13aea7ce0257a0ecf9a92bef74c111177c3fe
VERDICT: APPROVE

This is the second look, only at the one commit after `80740666f`. The must-fix is solved, and an inspection can run with it. The first review follows below, unchanged.

# Second look

## 1. Can an escalation or a disagreement still go missing?

**Not in any form of the must-fix.** The reason with `outliers`, with `rank`, and the lists inside a rule group now turn the reply down. The rule gets its last try and is then a failed part with an incomplete run.

I also put an escalation 200,000 times in a random spelling (`Reason`, `type`, `Data Loss`, `"rank": "1"` or null, as an object, a text, a list, one level deeper) at a random place of a reply. In the lists of a reply (`outliers`, `subgroups`, `members`, `disagreements`, a new field of a group) not one was lost, except for 42 in which a second random fault had also wiped the reason itself. What is left:

| Form | Result | Told? |
|---|---|---|
| misspelled so that `escalat` is not in it (`escelations`, `must_see`, `priority`), holding only `[4]` or `{index, why}` | left out | flag at the rule, note |
| the same names, holding a whole escalation | turned down | |
| an outlier whose reason only resembles one: `auth_bypass`, `unauthenticated`, `secret_leak`, `hardcoded_secret`, `false_alarm`, `more_code` | left out | flag at the rule, note names the reason |
| an escalation as JSON text inside `why`, or a list of plain texts there | whole: stays as prose. Unreadable: left out | flag, note |
| any object or list as `why_business` or `why_technical` | the reply counts as whole and the field as empty | **no**, but that was so before this branch |
| `escalation` as a top field, a text in `escalations`, an escalation among the disagreements | turned down | |

An escalation or a disagreement about a site **whose group was left out** keeps its place in the queue: tried with both.

These need two slips in one item, the wrong place and the wrong name, and the reviewer is now told at the rule. So none is a must-fix. See "Later" 1 for a cheap way to cover them all.

## 2. Does it turn down too much?

**Of the 15,907 replies, 1,765 (11%) are now turned down.** All of them hold the text `data_loss`, which my generator writes into fields at random. With a neutral text in its place it is **0 of 15,673**. No reply is newly read, and those read in both give the same. The fault seen in a real inspection, a group without `members`, is read in part as before. So are a missing `label`, `cause` or `summary`, members as texts or as `path:line`, and extra fields such as `id`, `count` or `effort`.

**One kind is turned down for nothing.** A name of the list counts anywhere in a text that is not in a known prose field, and `injection` is an ordinary word. Read in part before, turned down now:

- a group with `title`, `name`, `description` or `reason` in place of `label`, `cause` or `summary`, when the text says "SQL injection through string-built queries". The same fault with "Queries built from strings" is still read;
- an extra field `note`, `fix` or `impact` with such words ("no data loss", "Secret exposure");
- a member or `path` such as `src/injection.ts:4`;
- the outlier reasons `no_injection` and `uses dependency injection`.

A group with a `severity` or `real` of its own is turned down too, which the code does on purpose.

It is the safe side: it costs a third call, and only if that reply has the same slip does the run count as incomplete, as it did before this branch. But it falls on the rules about injection, which most apps have. "Later" 2.

## 3. The sentence in the app and the workbook

**It stays out of the client package.** I put the flag on a rule and the note in the ledger, and built both packages. Neither the sentence, nor the internal name, nor the note is in the client's data, workbook or other files. (I did not read the PDF itself, only the data it is made from.) The internal package and the review screen show it in words. Reviewed again, the rule has the flag once, and none after a whole reply. "Some of its remarks on single places are missing" and "3 places stay as they were grouped before" are clear to a reviewer.

## 4. No deny rule for a room below Claude Code's temp folder

**Nothing is opened.** The rule only ever denied. Without it Claude Code allows its own scratch folder, and there `own_files.rs` judges as strictly as before: only a file this call made itself passes. The one effect is that such notes stay on the disk for a room in that place, which is not where the rooms of a normal run are. All other rooms keep both rules.

## Tests

11 deliberate breaks, the five that nobody noticed last time among them: all are noticed now. The tests of these files: 696 pass, and the one that wants a work folder outside `/tmp` fails here as before. `camerata-llm` and `camerata-api-types` pass, `cargo fmt --check` is clean. Not run: a real call of Claude Code, a Mac, clippy, the other crates, the tests with 30,000 sites.

## Later

1. **Name the site in the flag or the note.** When an outlier that is left out has a readable `index`, say which place it was about. That covers every spelling nobody thought of, and the list of names need not grow.
2. **Let `injection` and the others count only in a text that looks like a name**, for example one without blanks, and treat `title`, `name`, `description`, `reason`, `note`, `fix` and `impact` of a *group* as prose. A real escalation there still has `rank`, or a reason that is the name alone.
3. `why_business` and `why_technical` that hold no text could count as a field that can't be read. Older than this branch.

# First review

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
