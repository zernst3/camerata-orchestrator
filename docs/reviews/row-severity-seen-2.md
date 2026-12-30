Cloud review (Row severity seen)
Head: 2f6bb5369689beea9c0b98bf7517e788aa555c31
VERDICT: APPROVE

# A row decided on a screen that showed it less severe: review 2

Branch `claude/eager-thompson-gbkcu7`, the two commits after 679a30ebf688e1ce3616bb20b7c5204ae536d022.

The must-fix of review 1 is repaired. A decision that is changed while it waits for the server keeps the
severity its screen showed, and so does the earlier one when the change is undone. No new must-fix.

## The must-fix of review 1

The same case as in review 1, in the whole app: a row shown as high, the server away, another window makes the
row critical, the server comes back.

| | At review 1 | Now |
| --- | --- | --- |
| False positive pressed once | refused, said | refused, said |
| Confirmed first, then False positive | stored, nothing said | refused, said |
| The same, then Undo | read, not run | Confirmed waits again, refused, said |
| Someone else also confirmed the row | the server named only the severity, page not run | theirs stays, the page says so |

"Said" is the sentence that names the row and "is critical now and was high". In the last line the page says
that the row was decided again elsewhere, what it is now and that the earlier decision was not stored. The
waiting decision gives way and nothing is left waiting. That was a "Later" of review 1.

## What I looked for

- **Another way to lose the severity.** A random test of the queue: pressing, changing, undoing, closing the
  app and being refused in any order. Every request must say the severity of the press it stands for. None of
  22,795 requests was wrong. With the repair taken out 13,488 were, so the test sees the fault.
- **A refusal that hides the severity.** When the row was decided elsewhere and raised as well, the answer names
  only the decision. The table reads again and shows the row as critical with the newer decision on it, so
  the reviewer sees both before the next press.
- **A wrong answer from the new order.** 1,107 random decisions on a row, many from an older screen, against
  a small model. Raised: 54, answered as raised. Decided elsewhere: 123, answered as decided. Both: 20,
  answered as decided. The other 910 were stored. Nothing was written by a refused one.

## Later

- **Undo back to a stored decision.** The row has a stored decision, the reviewer changes it, the change arrives
  but its answer is lost, then Undo. The earlier decision is stored once more and that request says no
  severity, so nothing is compared. It only puts back what was in force before, so nothing new is ruled out
  unseen. It is close to the piece that the commit names as next (an undo after a lost answer), so it
  could go with it.
- **`POST /merge`** still has no field for the severity. The app doesn't use that route.

## What was run

- **Random:** the two tests above, the second in 300 reviews in which table, counts, gate and package also
  matched the model after every step. Another 300 reviews with the earlier model had no fault either.
- **In the whole app:** the four cases of the table.
- **Author's tests:** 15 of the server in the group severity program, 1,516 of ui-core, 303 of the shared types and 19
  click-throughs (lost decisions, group severity, decisions that wait during an export) pass.
- **GitHub:** format, clippy and the small gates are green. "Changed crate tests (light set)" was still running.
- **Not run here:** the rest of the server's and the page's own tests.

## For the owner

Nothing to decide.
