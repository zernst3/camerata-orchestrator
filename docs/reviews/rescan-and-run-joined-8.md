Cloud review (rescan and run joined)
Head: 692d5ba3bb244e4738f0afc2761ae0bf08f17fba
VERDICT: APPROVE

**The must-fix of the last review is closed, and I found no way for one ordinary commit to take a problem out of the report.** The new conditions can only keep more questions, never fewer. The first four points under "Later" belong in the design page's open points. Two of them are about a unit that says "gone" while the report still has the finding.

Read: the difference to `8ae0b9224` only, 11 files. Paths are in `crates/server/src/`. The examples are runs of mine with made-up code and a scripted reviewer. No model was run.

## Your questions

**1. The must-fix and the 73 stories.** Closed. T3, T5 and T6 now keep the question about `due` beside the finding about `total`, and the unit says "not rechecked". The runs with two findings of one address end exactly as with my trial fix. Of the other stories, three end in another way than before:

| Story | Before | Now |
|---|---|---|
| N10, the call is written anew on another line, and the rescan finds it | the unit says "gone" | "still open", which is right |
| R2, the rescan finds the difference at the place of a guess | the unit says "gone" while the report asks | "not rechecked", which is right. That was my second "Later" point |
| P9, the call moves word for word and another file calls the address. The server is mended later | settled | the question stays until the next full inspection. One too many, see "Later" 5 |

The first "Later" point is closed too: the quoted line `await api.post(` makes no place known any more.

**2. The key part `earlier-line`.**

- **Does every other row keep its key?** Yes. `key_parts` changes only when the row has the capture, and only `note_its_line` writes it. It writes it only when the question stands on another line of code or in another file than before. A report saved earlier has no such capture, so its keys come out the same. A question that stays where it was kept its key in all my runs, also when lines came in above it.
- **Is the key steady?** Yes. The text in it is saved when the question moves, and it stayed through further rescans.
- **Can a decision go to a wrong row?** Not on its own. A decision counts only for exactly the same key, and this one has the words of the question in it. A decision on a finding that stood near by is only shown as an earlier one that waits, and the row stays undecided.
- **Can a decision on such a question be lost?** Yes, at the next rescan that finds the difference itself and at every full inspection. Nothing is hidden by that, because the row is undecided again. See "Later" 3.

**3. `say_the_same`.** I found no two different differences that become equal. The method, the address, the names, the server and its file stay in the comparison. Only the numbers behind `, line ` and the links go. One difference can become two when the names, the server's file or the closest address change. For a question that means one row too many. For a unit it can mean "gone", see "Later" 1.

**4. "Still open" after a real repair.** Yes, in three cases, each time because another call has the same fault:

- The other call's file gets another name in the same commit.
- The other call stands in the same file, and its line is written anew in the same commit.
- A later commit brings a new call with the same fault. A unit that said "gone" then says "still open, moved to `src/new.ts`".

Nobody can tell these from a call that moved, so this is the careful side. When the other call stays or is written anew in its own file, the repaired unit says "gone", as it should.

**5. The table.** Two rows need a word more:

- **Missing:** a decision, an edit and an engine check from an earlier run are linked to a row of the new run by the file, the rule and at most five lines between them (`repeatability.rs:46`, `is_same_site`). It is safe. A decision or an edit is only shown as waiting, and an engine check that said "No" only holds a row back for longer.
- **Not quite "enough":** "A unit and a row found on another line" (`found_anew`). It works only when the words are the same to the last name, and it looks at one earlier row only. See "Later" 1 and 2.

The other rows are right.

## Must fix

None.

## Later

Points 1 to 4 should go into the open points of the design page. Point 15 there now says that only units of other rules can still say "gone" for a line that was written anew. That is more than the code does.

1. **A unit says "gone" after half a repair** (`remediation.rs:1074`, `found_anew`). A finding says that the app reads `due` and `total`. One commit takes `total` out of the call and touches the server's file. The rescan finds the rest itself, "reads `due`", and the report has it. The unit says "gone", because the words are no longer the same. It is the same when the server's address goes to another file and the call's line is written anew. **One commit is enough for this, but the problem stays in the report, and the unit said the same before.** So I count it as the rest of the open point about lines that were written anew, and not as a must-fix. A fix I have not tried: compare the title, the method, the address and the server, and count the finding as still there when one name is the same.
2. **Two findings on one line of code** (`remediation.rs:1075`). Both have the same fingerprint, and `found_anew` takes the first row of the earlier inspection. When the first one is mended, the line is written anew and the rescan finds the second one, both units say "gone". When the second one is mended, both say "still open". I ran this on the verdict with rows written by hand. The fix is small: ask every row that `is_own` accepts, as `is_asked` does. I ran that too: "still open" both times, "gone" when both are mended, and your new tests pass.
3. **A decision on a question that moved has to be made again.** When the rescan or a full inspection finds the same difference itself, that row has the usual key. The earlier decision is shown as waiting when the row is within five lines. When twenty lines came in above, it isn't shown at all. Before this change both had one key, and the decision held. The new key is still the better choice, because the old way could hide a finding.
4. **Two questions in the same words can share a decision.** When a decided question is gone and a twin of it lands on the same line of code later, it has the same key. It takes several commits. I didn't run it. It belongs to point 18, as do two findings on one line.
5. **One question more when a call moves word for word** (P9). The design page names this only for a call that was written anew.

## How this was checked

- **All 73 stories** of the earlier reviews on this code, compared line by line with the results on `8ae0b9224`, and the units with rows written by hand.
- **20 new stories** for the keys, half a repair, a real repair beside a twin, a name that is read in another file and the links between two runs. One of them found nothing in the first inspection, because the scripted reviewer can't list two names read from two calls on one line. I checked that case on the verdict instead.
- **Your new tests:** all pass, and each repair is needed. I switched off seven conditions one at a time: the words, the key, the call's file in `own_call`, the call's file in `knows_its_call`, the number of quoted lines, the quoted line and the unit. Each time at least one of your tests failed.
- **Server tests:** 689 passed and none failed (rescan, app and server, units, stop and resume, cockpit, comparison, cache, merging of rows and keys).
- **Not run:** a real model, the desktop app and the whole test suite.
