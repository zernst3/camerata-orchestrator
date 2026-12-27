Cloud review (no decision lost)
Head: e861b2f1afd3aed88a09cc630e7166412816a66c
VERDICT: APPROVE

The must-fix is solved on the review page, and the fix brings no new fault. One screen can still make the package without reading the decisions first ("Later" 1). It is older than this branch, and what it exports is what it showed when it was opened, so it does not hold this work up. It should come next.

## The three questions

**1. Does every export read the decisions first?** On the review page yes, from **Saved inspections** no.

On the review page (`ScanResults`, mounted, with the branch's own stub):

| Case | Result |
|---|---|
| A group decision, a merge or a row decision was taken back and arrives late | It is taken back before the export goes out (the branch's tests) |
| The store cannot be read | Nothing is exported, the panel says why, and the next press goes through |
| The read hangs, and a waiting group decision that the store has by now is taken back meanwhile | It is revoked first, then the export goes out |
| The read hangs, and a stored decision is taken back meanwhile | The export goes out with nothing in force |
| Two presses in a row (0, 5 and 60 ms apart, pressed whether or not the button is off) | Two exports. Each reads first, neither has the decision in force |

After a failed read the "Decisions not loaded" line stays until the next read, also when the server is back. A row can still be decided then, and the decision is stored.

The panel under **Saved inspections** (`inspection_history/opened.rs`) and the one of the review page in a browser (`liveview.rs`) have no `DeskOnScreen` above them. The block with the read is skipped there. See "Later" 1.

**2. Can "Apply to them too" block a reviewer for good, or let a high row through unseen?** Neither, on the real routes. Two rows kept their own decision, one of them was raised to high, and the press still said medium:

- The press is refused with 409, the row is named, and nothing is written, for the other row either.
- Then each of these works: the same press with the severity as it is now, a press without the raised row, a decision on the row itself, and the group decision made again. The last one offers only the row that is still in the group.
- A row that the screen did not have is refused too, because its decision is missing (`decision_changed`).
- A row without a severity in the request is not checked. The screen sends none in one case, see "Later" 2. A draft that an earlier build of this branch saved has none either.

**3. Is the window only a moment?** Yes in the normal case, and the package is true to the store.

- The window goes from the server's answer to the read until the export reads the store. The server takes the decisions at the start of the export, before it checks the evidence and makes the PDF. What arrives during that work is not in the package.
- It is longer when other decisions still wait, because they are sent after the read. If one of them gets no answer, the export is refused, so only slow answers make it longer.
- The package holds what the store held at that moment. The next read takes the late decision back, and then the package and the store differ, as after an Undo right after an export. Nothing says so. I agree with leaving this as a documented limit: the server cannot know about the Undo.

## Later

1. **An export from Saved inspections does not know about the app's waiting decisions.** The screen is offered while no results are on the page, for example after the rules were proposed again. Tried with the export panel alone on another screen, in the same app:
   - A group decision was taken back and arrived late. The export goes out with 0 reads and the decision in force.
   - A group decision still waits, because the server does not answer it. The export is told "0 unsaved changes" and goes out without it. On the review page the same export is told.
   - Why it is not a must-fix: the rows there are read from the server when the screen opens, so it shows the late decision, or the undecided row, as the package has it. Only what arrives after that is unseen.
   - What would do: with no desk on the screen, take the project's desk from `DecisionDesks`, which the app already holds, and do the same read. After a restart that desk has not seen the saved draft yet, so it has to be given the draft first. The page in a browser has no queue of its own and needs nothing.
2. **A place can offer a row without its severity.** `place_plan` takes the severities from the carrier and `carries`, but the decisions from `place_members`. When another row has moved up to head the place, a member that was closed by name is in the second list and not in the first (`carried_now`). An apply over it says no severity, so a raise since is not noticed. From reading, not run.
3. **No test holds the reading again after a refused "Apply to them too"** (`cockpit/tree.rs`, `is_members_changed`). Without it all 37 tests with "apply" in their name pass, and the table would go on showing the old severity.

## The join

`git merge-tree` with the base the author names (065efdc1, the same files as 05b05056) gives exactly the tree of 55eb9056. No conflict, nothing changed by hand. Four files were changed on both sides; two of them are documents.

## What I ran

- The branch's own tests: `no_decision_lost_e2e` 17, `group_decision_keeps_own_e2e` 10, `package_same_as_table_e2e` 18, `camerata-ui-core` 1,486, and the whole screen suite (`camerata-ui --bins`) 2,385. All passed. `cargo fmt --check` is clean.
- Seven deliberate breaks: no read before the export, no stop when the store cannot be read, a refused decision not looked for, the severity not checked, the severity not sent, the early check for a group, and "Later" 3. The first six make a test fail.
- My own tests: 4 on the mounted screen and 7 cases on the real routes. All thrown away.
- Not run: clippy, the click-throughs in a browser, the other server tests, the pixel comparison, and the tests of what came with PR 1850. No model runs.
