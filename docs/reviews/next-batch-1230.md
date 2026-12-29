# Next batch 1230 (batch 3)

**Not to be landed at night.** It stands on `010eb490ab7bd6eeb9a63e41d23468acdb868596`, the head of pull request 1869,
because that one hasn't landed yet. **1869 can't land with that head:** a guard test fails there every time
(`next-batch-1229.md` on `claude/review-three-comparisons`). Its repair is the fourth commit below. It and the first one
apply to `010eb490a` as they are.

**It is on `claude/determined-hopper-hdiu6b` and not on `claude/next-batch-1230`.** The session that joins it may push
only to this branch and to its review branch. The commits can be taken over as they are.

## What is in it

| Commit | Piece | Approved at | Conflicts |
|---|---|---|---|
| Tool phase test: wait for the end of the job before the resume | The repair of a test that failed now and then with "already running" | not reviewed by another session yet | none |
| Rescan follow-up: a unit knows what is left of a difference | Rescan follow-up 1 | `51b70cae7` | One, in three places of `docs/design/2026-10-25_firebase-rules.md`. The piece has the newer version of the same paragraphs, with everything the older one says, so the newer one stays |
| Missing tests of the client and server comparison, with their repairs | Missing tests client_server 2 | `421391ff5` | None. See below for what stays out |
| The rig of the chat token tests carries the name of a test file | The repair of the guard test, one commit of Chat per row (`3909bd968`) | `4e5d3b2dc` | none |
| Chat per row: a conversation for each row of the review, kept and found again | Chat per row 3 | `4e5d3b2dc` | none |
| Rescan units: half a repair beside a call that is mended says "still open" | Rescan units 1 | `17562e316` | none |
| One severity for a whole group | Group severity 3, in the review "Group severity 2" | `489236853` | Three, both sides stay. `report_export/overlay.rs`: the imports of both. `tree/keys.rs`: **E** opens the group's edit, **D** the check of a row, and the line with the keys names both. `USER_GUIDE.md`: the link to the words and the sentence about a severity that was set on the group |
| Group severity: the two test helpers of the train know the new fields | Written for this batch: the join before it didn't compile, because two helpers of the landing train build an edit by hand | not reviewed by another session yet | none |
| The open questions of an inspection are traced to the code that supplies the value | Trace open questions 4, switched off | `37bb72536` | Five, see below |
| Batch 3: the chat leaves out the review logs | Written for this batch | not reviewed by another session yet | none |

**The proof for the test:** the report is stored a moment before the job is over. With 300 ms added between the two,
the old test fails with "An inspection of this project is already running" and the repaired one passes. The delay isn't
in the commit. Only the case that ran out of credit has this gap: a stopped inspection counts as over at once, so the
other tests of the file stay as they are.

**The conflicts of "Trace open questions":** four are lists and their comments. There are 22 switches now, and 59
bookkeeping marks of a row. The fifth is code: the room that a part of the repository is reviewed in. The landing train
lets it serve every file (an inspection of chosen files, switched off), and this piece adds the files that are linked by
a name (switched off too). The room takes both now. When both are on, the linked files are named in the list of where to
look first, and nothing of them is quoted, because the room has them whole. The author didn't have this case, so I wrote
a test for it. Please look at it in a review: `crates/server/src/ai_audit/agent_finder/room.rs`.

**The review logs:** the main line has no folder `docs/reviews` so far. This batch brings one, with the author's page of
the missing tests and this page. A test of the chat fails for every document that is neither given to the chat nor left
out with a reason, so the folder is left out now. If the pages are taken out before the landing, this one line in
`crates/ui/src/chat/registry_build.rs` has to go too, because the same test also reports an entry for a folder that is gone.

**What stays out of "Missing tests client_server":** its branch also holds ten commits of the next piece, "Missing tests
comparisons" (`f312514b0` to `18b732351`). Nobody has reviewed them yet, so they aren't here. The commit takes only
`crates/checks/src/client_server`, `crates/checks/src/ends_shared.rs` and the author's page. The approved part has one
test file outside of that, `tool_ends/tests/cases/loops_with_an_older_name.txt` with its test. It needs the unreviewed
commits, so it comes with them. Until then no test here holds that the comparison of AI tools isn't changed by the
repair of the loops; the reviewer compared 22 small apps for that.

## What I ran

At `1ca6bebd1`, after the first three commits of the table:

| Checks | Result |
|---|---|
| Format, and clippy for the whole workspace with `--tests` and `-D warnings` | clean |
| All tests of `camerata-checks` | 4,935 pass |
| 516 server tests: tools first, rescan, units, the app and server comparison, Firebase | pass |

Not run: the complete server suite, the UI tests and the click-throughs. None of the first three commits touches the UI.
The tests with the later commits are running. The
commits on this branch carry `[skip ci]` at their head, so CI hasn't run for it. No model was run.

## What waits for an approval

Looked at on December 29, 18:50 UTC.

| Piece | State |
|---|---|
| Always wrong way 2 | **approved** (`f4cf8254b`), but it can't come in alone: its commits stand on "Text per place", whose second review was CHANGES (`d1817b385`). Both come when Text per place is approved |
| Text per place | 2 was CHANGES |
| Next rules drafts | 4 was CHANGES |
| Missing tests comparisons | 1 was CHANGES (`0fa91d96b`) |
| Depends on a check 2 | CHANGES (`44c29087d`) |

Navigation stays out: the owner tries it first.
