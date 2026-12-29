Cloud review (Group confirm reason)
Head: aff4d6b4cd2fdde37e3fdb661c720715f7f1b655
VERDICT: APPROVE

# Confirm all without a reason: review 2

Branch `claude/eager-thompson-gbkcu7`. Only the difference to
0f35362164678d6a50d89c029f8bd6d7ab2f589a, the head of review 1.

Two quick presses of Enter no longer confirm a group. The form of a plan stores nothing in the first
350 ms, stays open and says why. It holds on a page slowed down six times too.

## 1. The must-fix: quick double presses

My own click-throughs in the whole app, with the real clock (the author's stand the clock still). The
second press came at pauses from 0 to 600 ms. "After" is the time from the first picture with the plan
to the press.

| What opened the plan | Page | Nothing stored | Stored |
|---|---|---|---|
| Enter on "Confirm all", Enter on the line in the command list, `c` on a row whose place has several rules | normal | 12 presses, 131 to 265 ms after | 9 presses, 342 to 649 ms after |
| the same three | six times slower | 12 presses, 77 to 181 ms after | 9 presses, 292 to 586 ms after |

- **Slow page.** The time starts when the app draws the plan and not when the browser shows it. On the
  slow page that takes about 60 ms away, so 292 ms was the shortest look that stored something. No press
  was held back by the page and let through later: each was handled within 11 ms.
- **The time does not start again** with the same rows, and it does with other rows (by reading, and the
  author's test).
- **More presses after the commit** store nothing more. The group and its rows are written once.
- **A refused Enter leaves an empty line in the field.** It is no reason: the record is stored with an
  empty one, so the package does not say that a reason was recorded.

## 2. The shortcut keys, both windows

| Keys | The table | The form or list of the Queue |
|---|---|---|
| `c` `c` or `t` `t` on a plain row, up to 100 ms apart | one row decided, "The next row has only just come up." Also on the slow page | two rows decided, see Later |
| `c` `c` on a place with several rules | the form opens, the second `c` is a letter in the note, nothing stored | no such row in the test data |
| `c` Enter on such a place, quickly | nothing stored | nothing stored (the author's component test, passes here) |
| `t` Enter and `f` Enter on such a place | nothing stored at any pause | not tried in the browser |

The Queue is on no screen of the product: only a test can switch it on. So its form is covered by the
component test and by reading: it uses the same function as the table.

## 3. The decisions that need a reason

- "Ignore all", "False positive all" and "Tech debt all" with an empty field, pressed 0.7 seconds after
  the plan: refused each time with "This decision needs a reason. Only Confirm can be left without one."
- The server refuses a merge, an Ignore and a False positive of one row without a reason (422). Nothing
  in the difference touches the rules for reasons or the merge.

## 4. The rest of the difference

- The older tests got a pause before the commit and lost no check.
- The comments in `decisions_file.rs` and the guides now say what holds. The three later points of
  review 1 on them are done, apart from the comparison of reasons in `decisions/routes.rs`, which is as
  it was.
- One new sentence on the screen, for the reviewer and not for a client: "The plan has only just come up.
  Read what it writes, then press again."

## Later

- **The Queue decides two rows on a quick `c` `c`.** The pause after a decision that the table has is
  missing there. It was so before this work, and no user can reach that list. It matters only if the
  Queue comes back.
- **A letter pressed twice becomes the reason.** `i` `i` Enter on a place with several rules stores an
  Ignore with the reason "i", which the client would read. It takes a third press, at least 380 ms after
  the plan came up here. The same happens with one row in the Queue. It was so before this work. A
  reason of one letter could be refused.

## What was run

- The author's click-throughs of the group, the place, the quick decisions, the decision keys, the lost
  decisions, the store and the one table: 100 pass.
- `camerata-ui`, the tests of the cockpit: 1,803 pass. `camerata-ui-core`: 1,499 pass.
- My own click-throughs are on no branch.
- GitHub for this commit: format, clippy and the small checks are green. The light set was cancelled when
  the next commit was pushed to the same branch, so it has no result for this one.

Not run: the other click-throughs and the server tests (one comment changed there).
