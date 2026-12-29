# Navigation screens, group B: review 1

Head: 60574396e294b22c659fe923940242f2e6eb408b

VERDICT: CHANGES

Reviewed: the whole change of group B (stories B1 to B4) against `fix/rescan-and-runs` merged with
`claude/nav-core`. Leaving a screen and coming back works well: in 23 cases of my own, the decisions,
half typed reasons, filters, rows and running inspections stayed where they belong. Two faults need a
repair. Both are still in 9474a2408, the head marked "Navigation C: ready".

## Must fix

1. **A summary written for one inspection goes into the client package of the next one.**
   - File: `crates/ui/src/cockpit/scan/running_export.rs`, `Exports::texts`. The texts of the latest
     inspection are kept under the project alone, so every later inspection finds them.
   - Scenario: on the results, type "Three critical problems, all in the orders module." into
     **Executive summary override**. Start a second inspection, with or without **Start over**. When it
     has finished, the field still holds that sentence, and the export puts it in place of the
     summary of the new inspection. **Project title** and **Prepared by** are kept in the same way.
   - On the base the field is empty after the second inspection, so this is new with B3. The comment
     in `TECHNICAL.md` ("by project and by the inspection it was typed for") is not true for the
     latest one.
   - Smallest repair: empty the summary of the latest inspection when a new inspection's report arrives,
     and in `KeptAbovePage::start_anew` and the two buttons of `ScanResults`. A trip to another screen
     must still keep it. Test: type a summary, finish a second inspection, the field is empty; the
     same after **Start over**.

2. **Storing a reason in the code viewer crashes the screen, and the decision is lost.**
   - File: `crates/ui/src/cockpit/viewer/host.rs`, `on_prompt_commit` (line 1492 here).
   - Scenario: open a finding in the code viewer, press `I` or `F`, type a reason, press Enter or
     **Commit**. The app panics with `AlreadyBorrowed` (borrowed at line 1493, written at line 794).
     Nothing is stored and the prompt stays.
   - Cause: `if let Some(state) = *prompt.peek() { dispose.call(..) }` holds the read of `prompt`
     while `dispose` sets it to `None`.
   - The base has the same fault, so this change did not bring it in. It is listed because it loses a
     typed reason and a decision, B4 changes this prompt and its text, and the user guide says "Enter
     commits" there.
   - Smallest repair: `let state = *prompt.peek();` on a line of its own, then
     `if let Some(state) = state { .. }`. Test: Enter in the viewer's prompt stores one decision,
     closes the prompt and ends the kept text.

## Later

- `the_export_slot_and_the_table_agree_after_the_menu`, which the plan names for B3, also passes when
  nothing is kept above the page. Its neighbour `a_decision_is_there_again_with_no_read_of_the_draft`
  does fail then, so the behaviour is covered.
- The scroll at 30,000 rows is tested only as a kept number. In the browser it does come back (see
  below), about five seconds after the table in a debug build. A click-through could hold that.
- `ScanResults`' own **Start over** and **Complete onboarding** do not call `KeptTables::start_anew`.
  From reading: a saved run that is resumed without a new proposal could open with the old filter.
- `ReviewNow.saving` gets one entry for each save and is never emptied.
- Group B does not touch `docs/NAVIGATION_MAP.md`, which the plan asks of every story.

## How I checked

Everything ran on Linux in debug builds, with a real browser against the running app.

- **My own click-throughs**, the first 13 written before I saw the change. On the base the cases for
  what B adds fail, as they should. On this head all pass, except those that meet the two faults above:
  - half a reason after another screen, the Projects home, another project, Esc, the code viewer, the
    stacked view and a second inspection, always on its own row and for its own kind of decision;
  - one stored decision each time, also when the page is left while the answer is on its way, when
    the server refuses for a while, after a reload, and after **Start over** with a decision waiting;
  - an inspection that goes on, is stopped or ends while another screen or another project shows, and
    a page that is left before the start was answered;
  - search, order, row and scroll after a trip; Undo after a trip.
- **30,000 findings**: once in one big group and once in many groups (20,095 rows on the screen). The
  prompt with its text is there at once; row and scroll follow within about seven seconds.
- **A slow machine**: 16 of my cases with the page slowed down six times. All pass.
- **The author's tests**: `camerata-ui` (2,443 and the smaller binaries) and `camerata-ui-core` (1,577)
  pass. So do the linter with warnings as errors, the format check, the guard scripts for the
  click-throughs, and the 291 click-throughs that had finished when I wrote this, among them `review_state_kept`, `queue_replaced`, `client_delivery`, `client_run_hold`,
  `one_table` and `no_decision_lost`. Two ran out of time while my own builds held the build lock,
  and passed alone.
- **Do the tests fail without the change?** I switched the kept sessions, tables and texts off, and in
  a second round the rule "same set of places" and "typed text goes first". 16 tests failed in the first
  round and four in the second. Each component test the plan names for B2 and B4 is among them.
- **Existing tests**: I read every changed one. None was deleted, ignored or weakened. Three waits
  (`clickthrough_live_scan_view.rs` and `start_and_finish`) are longer, for the end of a whole
  inspection only.
- **Nothing else changed**: no rule file, AI prompt, severity, default, client package template, start
  panel or picture is in the diff.

## Not run

- About 60 of the author's click-throughs were still running when I wrote this.
- The picture comparison. The committed pictures are taken on macOS; this group changes none.
- The desktop window itself. The click-throughs use the same screens in a browser.
- The two repairs above are proposals from reading the code; I have not built them.
- Point 5 of the task (the button "Set up a new inspection") belongs to group C and is reviewed there.
