# Navigation screens, group C: review 2

Head: 9474a24083e2b3758c687366985f9103a12e89d1

VERDICT: CHANGES

Reviewed: the whole change of group C (stories C1 to C4 and the kept forms) on top of 60574396e. The
menu, the bar, Esc, the chip and the search do what the plan says. Five faults need a repair. The first
two are the open ones of review 1, which this head still has.

## Must fix

1. **A summary written for one inspection goes into the client package of the next one** (review 1,
   number 1). Tried again here with **Set up a new inspection**: the field **Executive summary
   override** still holds the sentence of the inspection before.

2. **Storing a reason in the code viewer crashes the screen, and the decision is lost** (review 1,
   number 2). Same panic here: `crates/ui/src/cockpit/viewer/host.rs`, borrowed at line 1506, written
   at line 807.

3. **A limit that was never saved looks like the one in use.**
   - Files: `crates/ui/src/cockpit/kept_forms.rs` and the forms that use it, `settings/limits.rs` first.
   - Scenario: Settings, Limits, **Agents at once** says 3. Type 7, do not save, go to Rules and come
     back. The field says 7 and every other word of the section is the same as before, but 3 is in use.
     Someone who comes back later takes 7 for the setting and starts a paid inspection on it. Before
     this change the field said 3 again.
   - The same code keeps the model bands, the L3 review, the stall thresholds, the excluded files, the
     brief and the principles. The user guide says "It is not in use until you save it", the screen
     does not.
   - Smallest repair: one line beside each **Save**, for example "Not saved yet.", while
     `Field::text` differs from `Field::saved`. Both are there already. Test: type, leave, come back:
     the line shows. Save: it goes.
   - Mind this with it: the model bands are trimmed before they are stored, so `stored` gets another
     value than the text. A field with an empty row or a space in it would count as "not saved" for
     good, and would no longer follow the saved value.

4. **"Your earlier inspections and decisions are kept." is not true in every case on the results
   screen.**
   - File: `crates/ui/src/cockpit/scan/scan_results.rs`, the button `CTRL_START_OVER` and the line
     beside it (`onboard-anew-hint`).
   - Scenario: the server refuses a decision for a while, the row shows it as decided. Press **Set up a
     new inspection** twice and close Camerata. After the next start the decision is gone: the button
     threw the draft away, and only the draft had it. While the app stays open the decision is sent
     later and nothing is lost.
   - The dialog on Projects names this exception, the results screen does not.
   - Smallest repair: while a decision still waits for the server, hold the button on the results
     screen and say why, as **Complete onboarding** does for the draft. Then the sentence is true.
     Test: a refused decision holds the button, and it opens when the server has taken the decision.

5. **The guided inspection and some messages send people to tabs that are gone.**
   - Files: `crates/ui-core/src/walkthrough.rs` (`how_to_get_there` of the steps `project`,
     `repository` and `backend`), `crates/ui-core/src/readiness.rs` (`deleted_text`, "from the
     Workspace tab"), `crates/ui/src/cockpit/rules/rules_view.rs` line 207 ("the Onboard tab") and
     `cockpit/app.rs` line 531 ("the Inspection tab").
   - Scenario: turn on **Guided inspection** on the Inspection and press Next until step 4. It says
     "Open a project to see the Settings tab in the top bar." A project is open, and the top bar has no
     Settings. Before this change the tab was there and the step pointed at it.
   - Smallest repair: name the way there is, for example "Press the project's name in the top bar,
     then Settings." The same words in `docs/USER_GUIDE.md` (lines 675, 3564, 3694, 6558 and 6624).

## Later

- `docs/TECHNICAL.md` says that up and down "go round" in the menu. They stop at the ends, as #1253 asks
  and as `arrow_keys_move_focus_and_enter_opens` holds.
- #1514 asks for gallery states of the chip for running, paused and failed. There is one for running.
  #1252 asks for pictures of the projects list with and without a match. There is none yet.
- **Import ruleset** and **Save custom rule** empty their fields when the answer comes. What was typed
  between the press and the answer goes too.
- Coming back from Projects to a project with a running inspection shows the run without the results of
  the inspection before it. They come with the end of the run.
- The question of the Start panel still has no Esc. The author names it, the file belongs to another
  branch.

## The points of the task

- **Lost, doubled or on another project:** nothing, apart from numbers 1, 2 and 4.
- **Folder not linked:** the results open, a decision is stored, and the exports are on. **Propose
  rules** and the start of an inspection are held. That Rules, Governed Development and Design Canvas
  open, and hold only what needs the folder, I read in the author's tests, which pass.
- **Keyboard:** Esc closes one thing per press. Two quick presses over a prompt close the prompt and
  leave the page where it is, three on the table go up one level only. Text in a field stays.
- **"Set up a new inspection":** the button has its new name in both places. See number 4 for the sentence.
- **Nothing else changed:** the diff touches `ui`, `ui-core`, documents and two check scripts. No rule
  file, prompt, severity, default, client package template, start panel or picture.

## How I checked

Everything ran on Linux in debug builds, with a real browser against the running app.

- **My own click-throughs**, 38 cases on this head. Those of review 1 now go through the menu. New ones:
  quick presses of Esc, back and forth six times with half a reason open, forms on Rules across two
  projects (also when Rules itself opens the other one), the search, a folder that is gone, the way back
  to a running inspection by the chip and by the card, the guided inspection and an unsaved limit. What
  fails are the five faults above. One more case fails as the dialog says it will: a decision that was
  not saved before a restart goes when a person then sets up anew in the dialog.
- **30,000 findings in many groups** (20,095 rows): Esc to the menu and back gives the keyboard to the same
  row, and the arrow key goes on from there. Scroll and half a reason come back as well.
- **The author's tests:** `camerata-ui` (2,485 and the smaller binaries) and `camerata-ui-core` (1,587) pass,
  so do the linter with warnings as errors, the format check and the guard scripts for the
  click-throughs.
- **Do the tests fail without the change?** I broke the order of Esc, the kept forms, the search, the
  way from the chip to the status, the hold for a folder that is not linked and the focus on the way
  back. 14 tests failed, among them those the plan names for each of these.
- **Existing tests:** the changed ones follow the menu, the new name of the button and the new words. None
  is deleted, ignored or weakened. Two have a new name, because there are no tabs any more.

## Not run

- The author's click-throughs on this head: they are running now. The result comes with the next review.
- The slow machine on this head. It ran for group B.
- The picture comparison. The committed pictures are taken on macOS.
- The desktop window itself. The click-throughs use the same screens in a browser.
- The repairs above are proposals from reading the code; I have not built them.
