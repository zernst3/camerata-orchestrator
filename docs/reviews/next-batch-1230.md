# Next batch 1230 (batch 3)

**Not to be landed at night.** It stands on `010eb490ab7bd6eeb9a63e41d23468acdb868596`, the head of pull request 1869,
because that one hasn't landed yet.

**It is on `claude/determined-hopper-hdiu6b` and not on `claude/next-batch-1230`.** The session that joins it may push
only to this branch and to its review branch. The commits can be taken over as they are.

## What is in it

| Commit | Piece | Approved at | Conflicts |
|---|---|---|---|
| Tool phase test: wait for the end of the job before the resume | The repair of a test that failed now and then with "already running" | not reviewed by another session yet | none |
| Rescan follow-up: a unit knows what is left of a difference | Rescan follow-up 1 | `51b70cae7` | One, in three places of `docs/design/2026-10-25_firebase-rules.md`. The piece has the newer version of the same paragraphs, with everything the older one says, so the newer one stays |
| Missing tests of the client and server comparison, with their repairs | Missing tests client_server 2 | `421391ff5` | None. See below for what stays out |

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

At `1ca6bebd1`, the last commit with code:

| Checks | Result |
|---|---|
| Format, and clippy for the whole workspace with `--tests` and `-D warnings` | clean |
| All tests of `camerata-checks` | 4,935 pass |
| 516 server tests: tools first, rescan, units, the app and server comparison, Firebase | pass |

Not run: the complete server suite, the UI tests and the click-throughs. None of the three commits touches the UI. The
commits on this branch carry `[skip ci]` at their head, so CI hasn't run for it. No model was run.

## What waits for an approval

Looked at on December 29, 16:35 UTC.

| Piece | State |
|---|---|
| Group severity | 1 was CHANGES (`f94fe685a`) |
| Trace open questions | 3 was CHANGES (`b9bd0c89b`) |
| Chat per row | 2 was CHANGES (`40b3e1844`) |
| Always wrong way | 1 was CHANGES (`34d476305`) |
| Text per place | 2 was CHANGES (`d1817b385`) |
| Next rules drafts | 4 was CHANGES |
| Depends on a check 2 | ready (`44c29087d`), no review yet |
| Missing tests comparisons | being written |

Navigation stays out: the owner tries it first.
