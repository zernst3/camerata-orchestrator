Cloud review (Unseen decisions from another window)
Head: 4d5552b6a93d353f082339cd9c5af7a9c60c9427
VERDICT: APPROVE

# Unseen decisions from another window: review 1

Branch `claude/eager-thompson-gbkcu7`, the two commits after 6ee7228889480d7ab3c4953c994f034bece7bce6. Read: the
whole difference since then and the code around it (the queue, the sending of it, the table's way into it and the
server's check of what was seen).

Both "Later" points of the last review are repaired: an undo without an answer notes at once which decision it was
made over, and Move to Unresolved right after a restart takes nothing back that was not shown. The author also
found a wider case of the same fault, where the server answers and fails at the write. That is repaired too.

## What the change does, and why it is right

A row with a decision that waits shows that decision and never what the store got meanwhile. So the next change on
it was made over the record that the first one was made over (`observe`, `ask_again`). The server compares that
record with the row and refuses the change when they differ. The page then says what the row is now. A record that this
queue stored itself still moves the note forward (`live_changed` and the read), so the reviewer's own decision is
never taken for another window's.

## Checks

**Random runs, 100,000 of one row.** Presses as the table makes them, Undo, Move to Unresolved, closing the app,
lost answers and another window that decides or takes back at any moment. In 30,622 of them the other window did
something.

| | code of before | now |
|---|---|---|
| another window's decision gone that was never shown, with the screen's own step after each press | 515 | 0 |
| the same without that step | 1,265 | 0 |
| said "elsewhere" when nothing had happened there | 0 | 0 |
| row ends other than shown, no other window | 0 | 0 |

Both random tests of the undo after a lost answer (30,000 runs each) still have no row that ends other than shown.

**Each half of the repair is needed.** Without the kept note in `observe`, or without the note in `keep_undo`, two
of the author's new tests fail each time.

**In the whole app.** Twelve cases beside the author's two:

- A stored decision taken back while the server is away, decided in another window before or after, by Move to
  Unresolved and by Undo (six cases). The other decision stands and is told each time.
- The server takes no writes, a decision waits over a stored one and the other window decides the row. Then Undo,
  Move to Unresolved, another decision or nothing here (four cases). The other decision stands and is told.
- The same, but the other window takes the stored decision back. Then Undo or Move to Unresolved here (two cases).
  The row is Unresolved in both. After Undo the page says that the decision was taken back elsewhere, which is true.

## Later

- **A note can stay behind on a row where nothing waits any more.** A read that settles an undo puts its note back
  (`restore_stamps`) although the undo is no longer pending. The next change that goes into the queue then takes
  over that old note and is refused. The page then speaks of another window that did nothing since. I reached it only by
  handing the queue a decision that was not sent, on a row where nothing waits. The table never does that: such a
  decision goes to the server first and brings its own note along. Dropping the notes of rows that are not pending
  after a read would close it.
- **Known and unchanged,** as in the author's note: Move to Unresolved on a stopped group decision keeps or takes
  back the group's record depending on whether the decision on top was stored, and an undo that puts a stored
  decision back after a lost answer stores it without a severity.

## What was run

- **Author's tests:** 1,524 of ui-core and 303 of the shared types pass. All 16 click-throughs about lost decisions
  pass, the two new ones too.
- **GitHub:** format, clippy and the small gates are green. "Changed crate tests (light set)" was still running.
- **Not run here:** the server's tests (nothing of the server changed) and the other click-throughs. The author ran
  156 of 315 and says so.

## For the owner

Nothing to decide.
