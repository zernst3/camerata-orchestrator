# Navigation screens, group D1, with D8 and the movement: review 4

Head: 5de146624ac636c51a6a1783fc8e843ff80ea857

VERDICT: CHANGES

Reviewed: the four commits after 484112229: the settings in one overlay (D1, marked ready at a82f66659),
Schedule as a step below the Inspection (D8), the movement between screens (E2) and the two points of
review 3. The overlay holds what it promises in most ways: one copy of every control, what is typed
stays, the keys of the table do nothing under it, and half a reason and the scroll are as they were
afterwards. Three faults need a repair, all of them new with the overlay.

## Must fix

1. **A setting that is changed just before the settings close can be lost without a word.**
   - Files: `crates/ui/src/cockpit/inspection_settings.rs` (`InspectionEvent::Pick`),
     `crates/ui/src/cockpit/rules/editors_policy.rs` (the backend and the client engagement),
     `crates/ui/src/cockpit/scan_exclusions.rs` (**Save list**).
   - Scenario: open the settings, change **Finder** from Agent to Engine and press **Back** while the
     server has not answered. I held the request for 3 seconds. The server still has Agent, the line
     "This run" still says "every file", no message appears, and the next inspection runs with the
     finder that the person had just changed. A refusal that arrives after **Back** is not shown
     either, because the only place for it is in the closed settings.
   - Cause: these writes run in a plain `spawn`, which ends with its component. The settings used to
     stand on the page, so that happened only on leaving the screen. Now every **Back** and Esc ends it.
     If the server did store the change, the page is not told (`on_changed`), and the line, the
     estimate and the pre-flight go on with the old value.
   - **Save list** ends in the same way, but the list is kept and says "Not saved yet.", so nothing
     is lost there without a sign.
   - Smallest repair: send them through `run_to_the_end` with a `LeftBehind`, as the client name and the
     review settings do, and let the late answer still reach `on_changed`, or the toast on a refusal.
     Test: hold `/step-models`, change the finder, close, let it go: the server and the line "This
     run" have the new finder. The same with a refusal: a toast says it.

2. **Esc does nothing while the keyboard is in a field or a select of the settings.**
   - Files: `crates/ui/src/cockpit/esc.rs` (`typedIn` answers "keeps") and
     `crates/ui/src/cockpit/overlay.rs`.
   - Scenario: press **Change the spend limit** beside a refused start. The keyboard is in the field, as
     it should be. Type 40 and press Esc, once or twice: the settings stay open. The same in **Client
     name**, **Excluded by agreement**, **Rate per 1,000 lines** and every select, which is nearly
     everything there is in the settings.
   - The button says "Back (Esc)", the user guide says "**Back** or Esc puts the settings away", and
     the plan (2.1) lets a field keep Esc only when it uses Esc itself. The panel this one replaces
     closed from its number fields too.
   - Smallest repair: let a field inside the overlay pass Esc on (a `data-esc` value on the frame that
     `ESC_JS` reads), except a search box with text in it. Let go of the field first (`blur`), because
     the client name is saved on `change`, and a field that is taken off the page may not send it.
     Test: Esc from the limit closes, and a client name typed before Esc is saved.

3. **After a refused start is put right, the keyboard is on nothing.**
   - File: `crates/ui/src/cockpit/overlay.rs`, `use_drop` with `focus_element_in_place(&opened_by)`.
   - Scenario: a start is refused because of the limit. Press **Change the spend limit**, type 40, press
     **Back**. The new limit closes the pre-flight, so the link that opened the settings is gone, and
     the focus falls on the page itself. A person who works with the keyboard starts again at the top
     bar. It happens every time the link does what it is for. The author's test closes the settings
     without changing anything, so it does not see it.
   - Smallest repair: when the element is not there any more, go on to one that is, for example
     **Change** beside "This run" or **Inspect code against selected rules**. Test: the way above.

## Later

- A client name whose save is refused after **Back** gives an error toast, but the toast does not say that it
  is about the client name, and the typed name is gone when the settings open again.
- When text is marked with the mouse and the button is let go outside the panel, the settings close.
  Nothing is lost.
- After **Change the client name** the old refusal stays under the export button until the next export.
  "The last export was refused" is still true, but the reason is gone by then.
- The two gears on the page have the same name, "Settings", and open different places. D2 ends that.
- `inspection-settings` opened from the gear says nothing about a formula or a list that is not saved
  until one scrolls to it. A sign beside the gear would help.

## How I checked

Everything ran on Linux in debug builds, with a real browser against the running app.

- **My own click-throughs for this group**, 17 of them. These pass:
  - the gear, **Change**, the gear of the review and `S`: one overlay, no id twice, the right part in
    sight, and Esc from the frame gives the keyboard back to what opened it
  - `I`, `C`, `F`, `J`, `S`, the digits and the arrows do nothing to the table under it, and an `s` in a
    reason is a letter
  - half a reason under the overlay: Esc closes the settings, then the prompt, then goes up
  - limit, formula, client name and excluded files are there again after **Back**, after another screen and
    after **Apply**, and another project does not get them
  - the start sends the limit that the line says, and a changed limit closes the old pre-flight
  - a run that ends under the open settings, a help window inside them, and an export without a client name
  - 1440x900 and 1000x800: the panel fits, nothing is cut, no scrolling sideways
  - four of them again with the page slowed down six times
- The ones that meet the three faults fail.
- **30,000 findings** (20,095 rows on the screen): the settings open in about 0.35 seconds and close in 0.3
  to 1. The row, the scroll and half a reason are as before.
- **My earlier cases** for groups B and C pass, but for the one of a decision that only the old draft
  holds, which the dialog on Projects names, as before. Two failed while the machine was busy and pass
  alone. A third expected the command palette over half a reason. The app refuses that and says why, so
  the case was wrong, and I changed it.
- **Do the author's tests notice a fault?** I broke the change in ten places, for example the way back
  of the focus, the old pre-flight after a new limit, a second copy of the settings and the way back
  from Schedule. Tests failed for every one of them.
- **The author's click-throughs** nearest to this change (settings, pre-flight, export, schedule, the
  one table, resume, deterministic only) pass.
- **The unit tests** of `camerata-ui` (2,506) and `camerata-ui-core` (1,592) pass. Clippy, the formatter and
  the guard scripts for early reads, the navigation seam and personal paths are clean.
- Rule files, AI prompts, severities, defaults and the client package are not touched by these commits.
- **Not run:** the rest of the author's click-throughs on this head, macOS, a release build, and the
  reference pictures. The plan asks for pictures of the overlay at both sizes. They are on the author's
  list, and I looked at my own instead.
