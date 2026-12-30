Cloud review (Undo after a lost answer)
Head: d3fa64728fd4098e86f7b98e3b79e963c0cc3579
VERDICT: CHANGES

# Undo of a decision whose answer was lost: review 1

Branch `claude/eager-thompson-gbkcu7`, the one commit after 2f6bb5369689beea9c0b98bf7517e788aa555c31.

What the commit sets out to do works: Undo leaves the group's record on a row whose group decision stopped
counting. But the same code now also spares a decision that the reviewer had just taken back. One must-fix.

## Must-fix

### 1. A decision that was taken back comes back after an Undo

`DecisionQueue::keep` remembers the record in force on a row that shows no decision (`Before::uncounted`) and
Undo then leaves it. A row also shows no decision when the reviewer moved it to Unresolved and that still
waits. The record in force is then the one to take back. Undo of the next decision spares it.

Run in the whole app, on a row stored as False positive:

| Step | The row shows |
| --- | --- |
| Tech debt pressed, stored, its answer is lost | Tech debt, not stored yet |
| Move to Unresolved | Unresolved, not stored yet |
| Confirmed pressed | Confirmed, not stored yet |
| Undo | Unresolved, not stored yet |
| The server is back | **False positive**, nothing said |

The row was open for the reviewer and is ruled out in the store, so the package leaves it out. Without the last
two presses it ends Unresolved, which is right. With this commit taken out all the steps end Unresolved too.

In the queue alone it is wrong without the lost answer too: stored, moved to Unresolved while the server is
away, Confirmed, Undo. In the app that one ended right in five of five runs. There the screen hands its rows to
the queue again after the press. Nothing is left to take back at that moment, so the stamp with `leaves` is
dropped and the whole undo comes back. That is luck and not a rule.

**Repair, tried:** remember the record only when the queue doesn't count it as a decision on the row, so when
`bridge.synced` has no entry for the key. A stopped decision has none (`open_the_stopped`), one that waits to
be taken back has. With that both random tests below have no wrong end and all of ui-core passes.
Test: the steps of the table in the queue, with `want` after each one as the app does.

## What I looked for

- **Another end than the screen showed.** A random test of one row: undecided, decided or with a stopped
  decision, then presses, Undo, Move to Unresolved, closing the app and lost answers in any order. 30,000 runs.

  | Rows that end other than shown | Before this commit | This commit | With the repair |
  | --- | --- | --- | --- |
  | The queue alone | 0 | 140 | 0 |
  | With the app's own steps in between | 0 | 19 | 0 |

- **The group's record.** Before this commit an Undo took it back against the reviewer's wish in 382 runs of the
  first test, now in 3. See "Later".
- **Someone else's newer decision.** The queue's tests for it pass and by reading the order of the records
  keeps it safe: a request that was stored was made over the record it names.

## Later

- **After the app was closed.** Undo, close, open, decide again and Undo: what was on the row before isn't kept
  over a restart, so the group's record is taken back as before (the 3 runs). The row is open either way.
- **Move to Unresolved on a stopped decision.** When the decision on top never reached the server, the group's
  record stays, and when it did it is taken back. The row is open either way and it was so before this commit.

- **"Taken back elsewhere".** After a lost answer and Move to Unresolved the page says that the decision "was taken
  back elsewhere", although the same reviewer did it in this window. The end is right. It was so before this
  commit.

## What was run

- **Random:** the two tests above.
- **In the whole app:** the case of the table with and without the last two presses, on this commit and
  without it, and the shorter one five
  times.
- **Author's tests:** 1,517 of ui-core and 303 of the shared types pass. Click-throughs: 28 (stopped
  group decisions, lost decisions, the queue) pass.
- **GitHub:** format, clippy and the small gates are green. "Changed crate tests (light set)" was still running.
- **Not run here:** the server's tests (only a call in a test changed there) and the rest of the page's own.

## For the owner

Nothing to decide.
