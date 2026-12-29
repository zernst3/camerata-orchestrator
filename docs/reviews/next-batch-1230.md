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

**The proof for the test:** the report is stored a moment before the job is over. With 300 ms added between the two,
the old test fails with "An inspection of this project is already running" and the repaired one passes. The delay isn't
in the commit. Only the case that ran out of credit has this gap: a stopped inspection counts as over at once, so the
other tests of the file stay as they are.

**What stays out of "Missing tests client_server":** its branch also holds ten commits of the next piece, "Missing tests
comparisons" (`f312514b0` to `18b732351`). Nobody has reviewed them yet, so they aren't here. The commit takes only
`crates/checks/src/client_server`, `crates/checks/src/ends_shared.rs` and the author's page. The approved part has one
test file outside of that, `tool_ends/tests/cases/loops_with_an_older_name.txt` with its test. It needs the unreviewed
commits, so it comes with them. Until then no test here holds that the comparison of AI tools isn't changed by the
repair of the loops; the reviewer compared 22 small apps for that.

## What I ran

At `1ca6bebd1`, before the last two commits of the table:

| Checks | Result |
|---|---|
| Format, and clippy for the whole workspace with `--tests` and `-D warnings` | clean |
| All tests of `camerata-checks` | 4,935 pass |
| 516 server tests: tools first, rescan, units, the app and server comparison, Firebase | pass |

Not run: the complete server suite, the UI tests and the click-throughs. None of the first three commits touches the UI.
The tests with "Chat per row" are running. The
commits on this branch carry `[skip ci]` at their head, so CI hasn't run for it. No model was run.

## What waits for an approval

Looked at on December 29, 17:10 UTC.

| Piece | State |
|---|---|
| Always wrong way 2 | **approved** (`f4cf8254b`), but it can't come in alone: its commits stand on "Text per place", whose second review was CHANGES (`d1817b385`). Both come when Text per place is approved |
| Text per place | 2 was CHANGES |
| Next rules drafts | 4 was CHANGES |
| Trace open questions | 3 was CHANGES (`b9bd0c89b`) |
| Group severity | 3 is ready (`489236853`) |
| Rescan units | ready (`17562e316`) |
| Missing tests comparisons | ready (`0fa91d96b`) |
| Depends on a check 2 | ready (`44c29087d`) |

Navigation stays out: the owner tries it first.
