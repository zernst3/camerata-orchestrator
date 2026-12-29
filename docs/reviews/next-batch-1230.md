# Next batch 1230 (batch 3)

**Not to be landed at night.** It stands on `010eb490ab7bd6eeb9a63e41d23468acdb868596`, the head of pull request 1869,
because that one hasn't landed yet.

**It is on `claude/determined-hopper-hdiu6b` and not on `claude/next-batch-1230`.** The session that joins it may push
only to this branch and to its review branch. The commits can be taken over as they are.

## What is in it

| Commit | Piece | Approved at | Conflicts |
|---|---|---|---|
| Tool phase test: wait for the end of the job before the resume | The repair of a test that failed now and then with "already running" | not reviewed by another session yet | none |

**The proof for the test:** the report is stored a moment before the job is over. With 300 ms added between the two,
the old test fails with "An inspection of this project is already running" and the repaired one passes. The delay isn't
in the commit. Only the case that ran out of credit has this gap: a stopped inspection counts as over at once, so the
other tests of the file stay as they are.

## What waits for an approval

Looked at on December 29, 15:20 UTC.

| Piece | State |
|---|---|
| Group severity | 1 was CHANGES (`f94fe685a`) |
| Trace open questions | 3 was CHANGES (`b9bd0c89b`) |
| Chat per row | 2 was CHANGES (`40b3e1844`) |
| Always wrong way | 1 was CHANGES (`34d476305`) |
| Missing tests client_server | 1 was CHANGES, 2 is ready (`421391ff5`) |
| Text per place 2 | ready (`d1817b385`), no review yet |
| Depends on a check 2 | ready (`44c29087d`), no review yet |
| Rescan follow-up | ready (`51b70cae7`), no review yet |

Navigation stays out: the owner tries it first.
