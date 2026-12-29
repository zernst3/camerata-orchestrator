# Depends on a check, piece 1 (the form in the detail pane): review 1

Head: 93f555fd85abecda8b3504e3dfe1509675c571cc

VERDICT: CHANGES

Reviewed: the whole change against `55d29a174c3194f771cb961302ec163a9b8ca5e5`, with the design
`docs/design/2026-12-29_depends-on-a-check.md`. The ordinary way works: three records are written, one
undo takes all of them back, a refusal at any of the three leaves nothing behind, and the client
sentences and the severity rule are as designed. Two faults need a repair.

## Must fix

1. **When the answer to an edit is lost, a part of the check stays saved and nothing says so.**
   - File: `crates/ui/src/cockpit/site_detail/check_form.rs`, `write_check` and `not_saved`.
   - Scenario: fill in the form and press **Save**. The server stores the new Detail, but its answer
     does not arrive (the connection breaks, or the 60 seconds run out). The app has no id for that
     edit, takes back the edits it does know, and shows only "The review service did not answer".
     The Detail that goes to the client now holds "Check this first: …" on a row that is still
     undecided. After **Cancel** nothing hints at it. After **Save** again and **Undo** the bar says
     "Undone.", and the text of the check is still there.
   - It is worse for the severity. Its answer is lost, the Detail is taken back, and the row keeps the new
     severity with the reason "The severity depends on a check." and no check. An edited severity
     counts as the reviewer's own decision, so a hold on the row is released by it.
   - Cause: `not_saved` returns the plain refusal when the discards work. It does not look at
     `ReviewSourceError::unanswered` (`outcome_unknown()`), although `take_back` does.
   - Smallest repair: when the refusal has no known outcome, return a text like the one for a failed
     take-back: a part may have been saved, look at the edits of this row before you go on. Better:
     read the edits of the row again, take back those with the texts of this Save, and say it only when
     that fails too. Test: a source that stores the edit and answers with an unanswered error, for
     the Detail and for the severity.

2. **A Save that ends after the reviewer went on closes the form of the next row, and its text is lost.**
   - File: `crates/ui/src/cockpit/site_detail.rs`, `commit`, the closure `here`: `mode.set(Viewing)` and,
     on a refusal, `shown.with_error(message)` act on whatever form is open by then.
   - Scenario: save a check on row A, go to row B and start a reason, an edit or a check there. When the
     Save of A ends, the form of B closes and what was typed is gone. When A is refused, the refusal
     of A stands on the form of B.
   - The line is older than this change, and a single write has the same fault. It is listed because
     the check makes three writes in a row, so the time in which it happens is three times as long, and
     because typed text is lost. In an inspection of 30,000 findings a Save took 4 to 9 seconds in a
     debug build, and no delay had to be added to run into it.
   - Smallest repair: remember the mode that was saved and set `Viewing` only when the open form is still
     that one. Otherwise leave the form alone, and say a refusal as a notice that names the place. The
     branch `claude/nav-screens` has such a comparison for its kept texts already, which can be used.
     Test: hold the decision of A, open and fill a form on B, let A go, for an answer and for a refusal.

## Later

- After **Remove** or **Add an answer** the keyboard is on nothing, because the button that had it is
  gone or was drawn again. The next field would be the right place.
- A press on a ready question replaces a question that was already typed, without asking.
- `D` on a row that already has a check opens the proposal of the engine, not the check that stands.
  The design does not say which one it should be.
- Taking the old check out of the Detail also takes out a sentence that somebody added by hand in the
  same paragraph. It comes back with Undo.
- In the same inspection an Undo of a check took 17 to 87 seconds. I did not measure a
  release build, nor how much of it a plain edit takes as well.

## How I checked

Everything ran on Linux in debug builds, with a real browser against the running app.

- **My own click-throughs**, 21 of them. These pass:
  - the first or the second write cut off: the earlier ones are taken back, the text stays, Save again works
  - the decision refused, and the row decided by somebody else meanwhile
  - a decision that waits without the server: one Undo takes back all three, before and after it is back
  - a row with an edited Detail and severity and a decision with a reason: all come back with Undo. A
    second check replaces the first, and its Undo brings the first back
  - a row under a decision for its group, and a row that leaves the list by the Save
  - three quick presses of Ctrl+Enter: two edits and one decision
  - `D` as a letter in every field of the form, in a reason and in the edit mode, where it still
    opens the Detail. Esc gives the keyboard back to the table
  - the package of a row raised to critical: each sentence is there once, and nothing is held
  - 1440x900 and 1000x800: nothing cut, no scrolling sideways
- The ones that meet the two faults fail: the answer lost for the Detail, the same for the severity, and
  the form of the next row, once with a held answer and once in an inspection of 30,000 findings with
  no added delay. Nearly all of those are in one group, so the table showed 520 rows, not 30,000.
- **Together with the new navigation.** I merged the branch with `claude/nav-screens` at
  484112229fbeceb735d4300364a20f0e62367bf1 in a local copy. There were no conflicts, and `D` is free there. Half a check is
  still in its form after a trip to another screen, and leaving during the Save stores all three.
- **The author's two click-throughs** pass, on the branch and on the merge.
- **The unit tests** of `camerata-api-types`, `camerata-rules`, `camerata-ui-core` (1,511) and
  `camerata-ui` (2,422) pass on this head. On the merge the ones of `camerata-ui` (2,505) and
  `camerata-ui-core` (1,604) pass. Clippy and the formatter are clean for these crates.
- **The guard scripts** for early reads, the navigation seam and personal paths pass.
- **Not run:** macOS, the reference pictures (known to come later), a release build, and choice 8 of the
  design, which is separate work.
