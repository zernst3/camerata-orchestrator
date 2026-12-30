Cloud review (Depends on a check, open points)
Head: 9f8470cc61fe8c8781eec2b6f9a16b15f8f33c30
VERDICT: CHANGES

Reviewed: the difference between `b30db7399` and this head, without the look-up, which has its own file (`look-up-in-the-code-3.md`). It holds
"Depends on a check, open points 1" (`e90d1efc7`) and the join. The answer whose undo stopped half way is right in every case I tried. The half-typed forms come
back on their row, but there are two ways left on which the text is gone, and the guide says otherwise. Both repairs are small.

## Must fix

1. **The letter key `E` throws half a question away.** `crates/ui/src/cockpit/site_detail.rs`, `DetailCtl::form`, and `DetailAction::opens_a_form` in
   `crates/ui-core/src/edits.rs`.
   - Tried in the running app: open **Depends on a check**, type half a question, click the same row in the table (the form and the text stay) and press `E`. The pane asks
     for the letter of a field. Now open **Depends on a check** again, straight away or after `D` or `R` opened another form and that was cancelled.
     The form is filled in anew. What was typed is gone and nothing says so.
   - Why: `PickField` is not one of the actions that open a form, so nothing is kept when it takes the pane. The next form calls `leave` with
     `PickField` in hand. That is no form, so the entry ends without its text.
   - The buttons of the pane are right. The new test tries only those: "Another form of the same row does not end it either."
   - Smallest repair: call `half_typed.leave(&mode.peek())` for `PickField` as well, before the mode changes. The same place could take `BeginThrowOut`, although
     I found no row on which both forms can open. Test: `E`, then `D`, Cancel, and the question is back. The same with half an answer.
2. **The guide promises more than is kept.** `docs/USER_GUIDE.md`, "Half a question."
   - It says that the text waits on its row and that **Cancel** and closing the app end it. A look at another screen ends it too. Tried in the whole app: half a question, one row
     further and back, it is there. Then **Docs** and back to **Inspection**, and it is gone.
   - It was lost there before this step as well, and the design says that the list of kept texts of the navigation will take it in. But whoever reads the guide leaves the screen and relies on it.
   - Smallest repair: say it, for example "**Cancel** throws it away, and so does going to another screen or closing the app." Correct "both wait on their row until **Save** or
     **Cancel**" in the design in the same way. Or keep `HalfTyped` where it outlives the screen.

## Later

1. A Save that was refused, pressed again and answered late: if the reviewer went to another row and opened the form again meanwhile, the form stays open with the text that is saved by then. `still_open`
   compares the form with its old error against one without. Tried in the author's test page. Nothing is lost, and comparing both without the error settles it.
2. Nothing on a row shows that half a question waits there. One finds it only by opening the form.
3. Esc in the form throws the text away as **Cancel** does. The guide names only the button.
4. While the pane asks for the letter of a field it says "Esc cancels". In my browser runs Esc did not end it while the table had the keyboard. This is not part of this step, and I did not
   look for the reason.

## What I looked for and did not find

- **An answer that was being taken back:** one row or a group of three, "no problem" or a severity, stopped at the decision, the severity or the check, the app started again and then a new
  inspection with changed code. **Reapply** brings the check over open, with its question, its Confirmed and its severity. The rows of the group whose code did not change keep what they had, and
  their undo can still be finished.
- **A text on the wrong row:** a question belongs to its row and an answer to its check. On another row the form is empty of it.
- **A Save that ends late:** the form that was opened again closes with it, a refused one keeps its text, and an answer typed on the next row stays.
- Nothing in rule files, prompts, severities or defaults changed.

## How I checked

- Read the whole difference.
- **All tests** of `camerata-ui` (2,488), `camerata-ui-core` (1,534) and the API types (309) pass. In the server, 1,021 tests around the chat, the look-up, the checks, the edits and the release gate pass.
  One fails here only because this checkout lies under the folder for temporary files. Clippy is clean.
- **The author's 5 click-throughs** for the check and **13 of my own** in the running app, with a refused, a lost and a late answer, two windows, groups and the export.
- **Eight cases of my own** on the server for the undo that stopped half way in a group.
- **Six faults** put into the code: five are noticed. The sixth, a **Cancel** that doesn't end the kept form, changes nothing a person sees, because the next form drops the text anyway.

Not run: macOS, a release build and the reference pictures.
