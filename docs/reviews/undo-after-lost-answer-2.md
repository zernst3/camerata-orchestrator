Cloud review (Undo after a lost answer)
Head: 6ee7228889480d7ab3c4953c994f034bece7bce6
VERDICT: APPROVE

# Undo of a decision whose answer was lost: review 2

Branch `claude/eager-thompson-gbkcu7`, the two commits after d3fa64728fd4098e86f7b98e3b79e963c0cc3579. Read: the
whole difference since then.

The must-fix is repaired and nothing new is hidden, lost or false in the app.

## The must-fix of review 1

**A decision that was taken back comes back after an Undo: repaired.** `left_under` leaves a record only when it
does not count as the row's decision. When an undo waits there already it leaves what that one leaves.

- The steps of review 1 in the whole app now end Unresolved with nothing left on the row in the store. Before,
  they ended False positive.
- Both random tests of review 1, 30,000 runs each, have no row that ends other than shown. It was 140 and 19.
- With the change in `decision_queue.rs` taken out three of the author's new tests fail, the random one too.

## The point from "Later"

**"Taken back elsewhere" for the reviewer's own decision: repaired** (`revoke_all`). Only the answer about the last
record counts. That is right for the server: it names a row only when a decision newer than the record is in force
(`seen::decided_since`), so an `Ok` for the last one means that nobody decided after it.

A sentence that is no longer said could also be one that was needed. So I let another window decide the row or take
back what is on it, at any moment, in 60,000 runs. In 41,522 of them there was no other window. It was named all
the same in 4,287 before and in none now.

Half of the runs had the screen's own step after each press, as in the app. There 58 runs are silent now and were
not before. In 57 nothing waited when the other window decided, so the old sentence was the false one. The last
one is the second point below.

## Later

- **An undo that waits is safe only through the screen's own step.** `DecisionQueue::keep_undo` doesn't note which
  decision the undo was made over. The app makes up for it right after, when it hands its rows to the queue
  (`want`). In the runs without that step the queue took back 309 decisions that another window had made
  meanwhile. That was so before, but the false sentence used to cover it and now 305 of them go without a word. In
  the app all six cases I ran keep the other decision and say so. `keep` makes its note at once (`observe`), so
  `keep_undo` could do the same.
- **Move to Unresolved in the moment after a restart.** A decision's answer is lost, another window decides the
  row, the reviewer decides again and closes the app. Opened again, the row shows the reviewer's decision until the
  first send, which finds the other one and says so. Move to Unresolved between that read and that send takes the
  other decision back without a word. The app sends right after the read, so there is hardly time for the press.
  Before this commit the decision went too, with the sentence about another window.
- **As in review 1 and in the author's note:** Move to Unresolved on a stopped group decision keeps the group's
  record or takes it back, depending on whether the decision on top was stored. The row is open either way. An
  undo that puts a stored decision back after a lost answer stores it without a severity.

## What was run

- **Random:** the three tests above, the last one with the sending code of before too.
- **In the whole app:** the steps of review 1 with and without the last two presses. A stored decision taken back
  while the server is away and decided in another window before or after that, with one or two decisions of the
  reviewer on the row, by Move to Unresolved and by Undo (six cases).
- **Author's tests:** 1,521 of ui-core and 303 of the shared types pass. Click-throughs: 57 (lost decisions,
  stopped group decisions, the queue, every undo) pass.
- **GitHub:** format, clippy and the small gates are green. "Changed crate tests (light set)" was still running.
- **Not run here:** the server's tests (nothing of the server changed since review 1) and the rest of the page's
  own.

## For the owner

Nothing to decide.
