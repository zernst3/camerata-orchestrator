Cloud review (saved inspections refusal)
Head: a9985a3badf53c1728aa95a772c000e70cfea9c6
VERDICT: APPROVE

**Must fix: nothing.** Waiting decisions stay with their project, an earlier inspection is held only by what belongs to it, and taking one back takes only that one back. Three small points for later are below.

**A correction to my last review.** "Later" 4 in `decisions-later.md` was wrong. I said that no `tree::place` test fails when the severities of `place_members` are left out. The test program I used had been built before I put that break in. Built properly, `a_place_never_offers_a_row_without_its_severity` fails, as the author says, and so does the new test beside it.

## The questions

**1. Can a decision of one project reach another?** No.

I tried it with the screens mounted under one app: results and **Saved inspections** of two projects, opened in turn. One decision (then a group decision) of the first project was refused by the server.

| Where | Lines and buttons shown | What its export is told |
|---|---|---|
| Second project, Saved inspections | none | nothing waits |
| Second project, results | none, both rows undecided | nothing waits |
| First project again, its saved draft cleared as Start over does | the refused decision with its button | it waits (1 row, or 2 for the group) |
| First project, results | the same line and button | |

Every decision the app sent went to the first project's address, also while the second project was open.

- *Start over:* what waits stays while the app is open. After a restart the draft has the only copy and Start over clears it. The author has written that down in the design page.
- *Deleting a project (read, not run):* a new project never gets the number of a deleted one. The server refuses decisions for a project it does not have, so nothing is written for it again. The app keeps asking in the background every few seconds until it closes. That was so before.
- *Importing (read, not run):* a new name gets a new number. Overwriting a project of the same name keeps its number and its stored decisions, so keeping what waits is right there too.

**2. An export of an earlier inspection**

- *Held for good?* No. Something later never holds it, and an undo does not either. A decision from before that the server refuses holds it until it is taken back, and the button is under the refused export.
- *Missing without a word?* In one rare case, "Later" 1. The limit about an undo that arrives late is described in TECHNICAL.md, and I agree with leaving it.
- A decision without a readable time holds the export. That is the safe side.

**3. Take back under a refused export**

Only that one. With two refused decisions on the screen, I pressed the first button twice at once: the first was taken back and the second stayed with its button. The next export was told of one. For a single row and a group the branch's own tests show that the export after it is told of nothing.

**4. The table, Undo and the results screen** behave as before in every test I ran. The table's own files are not changed. The whole screen suite passes.

## Do the new tests hold the change?

I broke eight places, one at a time. Each time at least one of the tests failed:

| Left out or changed | Failing tests |
|---|---|
| The server's filter for an earlier inspection (three ways) | the new server test, each time |
| The time of a decision on one row | one in ui-core, one on the screen |
| The time of a group decision or an apply | two in ui-core |
| The lines under the export following the queue | two on the screen |
| "Open this project again" | one on the screen |
| The lines not shown twice on the results | one on the screen |

That the queues live above the open project is held only by the click-through. No faster test fails when they are moved back.

## Later

1. **A row decided twice while the first decision waits.** The first decision was made before the next inspection ended, the second after it. The queue keeps one time per row, the second one (tried in ui-core). By the server's rule, the earlier inspection then goes out without the first decision and says nothing. It needs a server that takes no decision across the end of an inspection, and a reviewer who changes their mind in that time.
2. **A fast test for where the queues live.** A mounted test that leaves the open project and comes back would do. Mine was about 40 lines.
3. **The text when no project is open.** It says "Another project was opened since" then too. "This project is not open any more" would fit both cases.

## What I ran

- The whole screen suite (bin): 2,398 of 2,398.
- `camerata-ui-core` lib: 1,492 of 1,492.
- `no_decision_lost_e2e` 17, `group_decision_keeps_own_e2e` 10, `package_same_as_table_e2e` 19: all passed.
- Server unit tests of decisions, review view, release gate, earlier export and inspection history: 989 passed, 1 ignored, 1 failed. The one is `the_gate_refuses_the_operators_home_directory_on_every_surface`. It fails here because the home folder of this machine is `/root`; with another home folder it passes. The branch does not touch it.
- `cargo fmt --check`: clean.
- The breaks above and my own cases. They are not pushed.

The branch is one commit on top of feat (72b6aa1dc) as it is now, so there is nothing to join.

Not run: clippy, the click-throughs (the author reports 95 of 95 on the earlier branch), the other server tests, the pixel comparison.
