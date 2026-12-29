# Depends on a check, piece 1 (the form in the detail pane): review 2

Head: 8d9698c18a8d479d30ba79589690bdf431ad5a98

VERDICT: CHANGES

Reviewed: the difference to `93f555fd85abecda8b3504e3dfe1509675c571cc`, the head of review 1. Both
must-fixes of review 1 are repaired, and so are three of its later points. One fault is left in the
repair of the second must-fix: nothing gets lost on the next row any more, but the person doesn't see
that the first row was not saved.

## Must fix

1. **When a Save is refused after the reviewer went on, the refusal is out of sight.**
   - File: `crates/ui/src/cockpit/site_detail.rs`, `commit`, the closure `here`, the branch for a form
     that isn't open any more: it sets `DetailCtl::notice`.
   - Scenario: fill in a check on `export.rs:31`, press **Save**, go to the next row and open the edit of
     its Detail. The decision is refused, and the parts of the check are taken back. The refusal is
     drawn under the buttons at the end of the detail. In a window of 1440x913 with a form open that
     is at 1,241 px, so more than 300 px below the edge of the window. The pane, the table and the form look
     as if all went well. When the reviewer then goes to the next row, `reset` clears the notice.
   - What it costs: the check with its typed question is gone, the row is as it was, and the reviewer
     believes that it is saved. This holds for every form of the detail. With no form open on the next
     row the notice can be seen (at 738 px), until the reviewer moves on.
   - The guide says "a line above the detail names the place it is about". It is below.
   - Smallest repair: say it as an error toast. `this.left.hear(&place, Err(message))` does that
     already for a Save whose page is gone, with the place in front. Correct the sentence in the guide.
     Test: hold the decision of A, open a form on B, refuse A. The toast is there, also after going on
     to a third row.

## Your questions

**Can the Save take back an edit that isn't its own?** Only in one case that I could find:

| What is on the row | Taken back? |
|---|---|
| An edit of another row | No, only the edits of this row are read |
| An older check, or an edit made before, that the page knows | No, `edits_before` keeps it |
| An edit with other words, another field or another reason | No |
| The same check, saved in a second window, that this page has not read yet | **Yes** |

The last one is easier to meet than it sounds, because both windows propose the same words. I tried it: the
other window saves the check. This window saves the same one, and the answer gets lost. Then the check
of the other window is taken out of the Detail, while its severity and its Confirmed stay. It needs two
windows on one row and a lost answer in the same moment, and the form with the text is still open. So
it is under "Later" and not a must-fix.

**What does the person see when taking back fails too, or the server is gone?** The form stays open with
its text and says "A part of the check may be saved. Look at the edits of this row before you go on."
That is true and enough. If only the decision has no answer, the form says that the texts are taken back
and the decision may be saved.

**A Save that ends late, for every single edit.** I tried headline, Detail, fix, fix type, severity,
category and business reason, each held for 7 seconds. I went on with a click on another row, pressed **E**
and **D** there and typed half a reason. The form, the text and the keyboard stayed each time, and the
bar said which edit was saved. The same holds for a merge followed by "Add finding". **Next** exists only
on the cards of the Engine Check. Those have a form of their own, and by the code **Next** is off there
while a card is being saved. I did not click that through.

**The points the author left open.** None is a must-fix:
- A sentence added by hand in the paragraph of the check goes with it: Undo brings it back.
- The slow Undo among 30,000 findings isn't caused by the check. In the same inspection the Undo of a plain
  edit took 17, 35 and 61 seconds, and the Undo of a check 22 and 37 seconds. Debug build, 520 rows in
  the table. It deserves a look of its own, for all edits.
- `D` on a row with a check now opens that check. That is the better way.

## Later

- The case of the second window above. Smallest repair: read the edits of the row once more right before
  the first write, and use those as `edits_before`.
- The comparison `e.new == req.new` in `stored_edits` fails for a Detail that begins with a blank or an
  empty line: the server stores it trimmed, the request is not. Then the edit stays saved and nothing
  says so. `req.new.trim()` repairs it. Read in the code, not seen in the app.
- `edits_on` reads without a time limit, while each write has 60 seconds. A server that takes the
  connection and never answers would leave the Save waiting, with nothing on the form. Read in the code.
- If the 60 seconds run out while the server is still busy, the edits are read before the edit is stored.
  The form then says nothing of a part that may be saved, and the edit arrives later. Also read in the code.
- A press on **Save** right after **Undo**, before the page has read the row again, is refused with
  "Decided elsewhere after you looked". Nothing is lost or half saved, and a second press works. But
  nobody decided elsewhere, and the form says "The check this row has now" of a check that was just
  taken back. Among 30,000 findings one meets this in ordinary work.

## How I checked

Everything ran on Linux in debug builds, with a real browser against the running app.

- **My own click-throughs.** The ones of review 1 ran again on this head, with these results:
  - the answer lost for the Detail, and for the severity, with the server back at once: all is taken back, Save again
    works, and one Undo takes it all back
  - the same with the server gone: the form says that a part may be saved
  - a decision by somebody else, a row with its own edits and decision, a row under a group decision, three
    quick presses of Ctrl+Enter, `D` in every field, the package, and the small window: as before
  - one case needs a queue that the small test page does not have. It failed on both heads for that reason. The
    same case in the whole app passes
- **New ones:** a late refusal with and without a form on the next row, seven single edits and a merge that
  end late, the same check from a second window, the check that stands with **Undo** of a ready question,
  and Save right after Undo. The keyboard after **Add** and **Remove** is in the author's click-through.
- **The author's four click-throughs** for this piece pass.
- **Do the author's tests notice a fault?** I broke the repair in seven places, in two rounds: the read after a
  lost answer, the edits from before, the comparison of the open form, the keyboard after an answer, the
  keyboard after a Save, the Undo of a ready question and the check that stands. Tests failed for each of them.
- **The unit tests** of `camerata-api-types`, `camerata-rules`, `camerata-ui-core` (1,514) and `camerata-ui`
  (2,433) pass. Clippy and the formatter are clean for the two crates of the app, and the guard scripts pass.
- **With the new navigation:** the branch merges with `claude/nav-screens` without a conflict. I did not run
  the merge this time.
- **Not run:** macOS, the reference pictures, a release build, and choice 8 of the design.
