Cloud review (Depends on a check, piece 1c: the form in the detail pane, third round)
Head: a03247d9ebee5c3057a7b200ee0b5acba6768761
VERDICT: APPROVE

Reviewed: the difference to `8d9698c18a8d479d30ba79589690bdf431ad5a98`, the head of review 2. Reviews 1 and 2
are on `claude/tender-ride-fkalzu`. The must-fix of review 2 is repaired, and two of its later points too.

## Must fix

None.

## What I looked at

**The refusal of a Save that ends after the reviewer went on.** I saved a check on `export.rs:31`, went to
another row, opened the edit of its Detail, and the decision was refused then.

| Asked | Seen |
|---|---|
| Is it said where a person sees it? | Yes, as an error message at the top right, with file and line in front |
| In a small window too? | Yes, at 1440x900, 1000x700 and 700x600. Nothing covers it |
| Does it stay? | Yes, after Esc, on a third row and 14 seconds later. It goes when the reviewer closes it |
| Does it disturb what is being typed? | No, the form, the text and the keyboard stay where they are |
| With no form open on the next row? | The same message, and no second line in the pane |
| Is the first row as it was? | Yes, the parts of the check are taken back, and the other decision stands |

**A Detail that begins with a blank.** The edit is found again after a lost answer and taken back. The
comparison trims the way the server does.

**The read of a row's edits.** It gives up by itself, so **Save** can't wait for ever.

**The guide** says it as it is now.

## Later

1. The message covers the Settings button of the review until it is closed, in a window 1000 px wide. That
   holds for every message in this corner.
2. The points of review 2 that stand on the design page are still open. I met two of them again: the same
   check saved in two windows with a lost answer, and **Save** right after **Undo**. I agree that neither
   holds this piece back.

## How I checked

- 28 click-throughs of my own in the browser, among them the cases of reviews 1 and 2: 26 pass. One fails
  because of the known fault with two windows (point 2). One can't press **Next** on a card of the Engine
  Check, as in review 2. That is my test's limit, not a fault.
- The four click-throughs of the author pass.
- All tests of `camerata-ui` and `camerata-ui-core` pass on a clean checkout. Clippy and the format check
  are clean.
- I took each of the three repairs out. The test for it failed each time.

Not run: the 30,000-row case again, because this difference doesn't touch the table. A release build.
