# Review of the navigation logic (`claude/nav-core`)

**Reviewed sha:** `03e13201a79e8bb7120a3b3c13b0390d4cf75cf4` against `ab166bff0`

**VERDICT: CHANGES**

The base is sound and small. No screen uses it yet, so nothing is broken for anyone today. The five points below would reach the person once screens use it. Paths without a folder are under `crates/ui-core/src/`.

The owner's four decisions are in the code. Decision 4 (Esc goes one level) has the gaps of 1 and 2. For decision 2 (one row of buttons) this branch has only text, since the row is in `inspection_views.rs` of the table branch.

## Must-fix

**1. Esc closes the code viewer from under a half-typed reason.** `console_nav/esc.rs:84`
The order is fixed: viewer, stacked view, palette, prompt. But a reason can be open inside the viewer or the stacked view, and the Rule Hub can stand over the viewer. My probe with viewer and prompt open gave `CloseCodeViewer`. One press closes two things and the typed reason is gone. Today the prompt closes first (`docs/USER_GUIDE.md`: "an open prompt closes first"). The tests write the wrong order down as right.
*Fix:* hand in the open layers as a list in the order they were opened and close the last one. Correct the two tests that fix the order.

**2. The ladder does not know about typed text that is not on screen.** `console_nav/esc.rs:43`
The one table keeps a half-typed reason while another button is on (test `a_group_prompt_is_still_there_after_another_button_and_back`). Esc on Conventions then has two outcomes, both bad: with `prompt: true` it throws the hidden reason away and nothing seems to happen. With `false` it answers `UpToMenu`, the page goes, and the reason goes with it. The breadcrumb (`app_nav.rs`, `up_to`) has the same gap. The plan says "An unsaved field asks before it is left", but no step can say "ask".
*Fix:* add a fact "typed text would be lost" and a step "ask first", for Esc, Back and the breadcrumb. If the owner chooses "keep" (question 2), story B4 has to keep the prompt above the page, and `Layers::prompt` has to say that it means a prompt on screen.

**3. An inspection the person stopped has no state.** `inspection_strip.rs:47`
`Run` has not run, running, paused, failed and finished. After **Stop inspection** the screen can only say "Failed" with the chip "Inspection failed", or claim that it finished. The list of inspections already has a state "Stopped" of its own (`inspection_history.rs`).
*Fix:* add `Run::Stopped` with parts and cost: "Stopped, 14 of 40 parts", "Inspect again", "Nothing to export yet" and no chip.

**4. One folder that is not linked closes the whole Inspection.** `project_menu.rs:91` and `:152`
This starts when repositories move to Repository Workspace (#1180). With three repositories and one not linked, Inspection, Rules, Governed Development and Design Canvas are all closed. The person can't read finished results, can't export, and can't reach a run that is going or waits at its spend limit. After a crash `reopen` stops at the menu too. It also contradicts the strip, which has a hold for this case (`Hold::NotLinked`) that nobody could then see.
*Fix:* give `MenuFacts` the fact "has an inspection or a run" and keep Inspection open then. Start stays held. See question 1.

**5. "Inspection" in the breadcrumb does nothing.** `app_nav.rs:105` and `:182`
In an earlier inspection the breadcrumb is `Projects / name / Inspection / date`. "Inspection" is offered as a link to `Level::Console`, and the comment sends the press to `up_to`. The probe shows that `up_to` stays put, because the person is on that level already. The tests check the link and the press apart, never together.
*Fix:* name the call for this part (`ConsoleNav::open_screen` with the main screen) and test a press on every part of every breadcrumb.

## What the one table needs

Tried in a scratch branch and not pushed:

- `feat/audit-report-export` (`3b069f1a5`): **merges clean.**
- `feat/one-singular-table` (`2425144f4`): **two conflicts.** `lib.rs`: keep both new lines. `docs/NAVIGATION_MAP.md`, Inspection table: keep this branch's rows and drop "Review findings" and "Project quick settings". With that, all 1,460 `ui-core` tests and clippy pass.

To adapt after the table has landed:

| What changed | Where to adapt |
|---|---|
| The sixth button is "Patterns across services", not "Patterns". Views have slugs of their own. | Map and plan 2.4. `inspection_views.rs` stays the only list of views |
| Held is a filter of its own, not a status. New: "Below the line", severity, kind, order "Critical first". There is no "Thrown out" filter. | Plan 2.4, 3.6 and 3.7 |
| Review settings open in a panel above the table (gear or `S`) that takes Esc itself. | `cockpit/review_shell.rs` in story D1, as the overlay `inspection-settings` |
| New window for words that sound like a certificate. The Rule Hub, Review time and the help windows are not named in the ladder either. | `Layers` in `esc.rs`: each must count as a layer, or Esc leaves the page under it |
| The page owns the writes (`cockpit/tree/writes.rs`). A decision on its way survives Esc. The Undo bar, the open prompt, the filters and the scroll (`KeptTable` in `cockpit/one_table.rs`) do not. | Story B4: lift `KeptTable` above the page **before** C3 turns on Esc to the menu |
| The export gate also holds split rules and group decisions with missing records (`ExportGateView`). An export now also waits for writes on their way (`WritesOut` in `cockpit/tree/writes.rs`). | `inspection_strip.rs`, `held`: work it out from `ExportGateView` in one function, or "Clear" can show while the export is refused |

## Later

- `inspection_strip.rs:5` says the slots, the chip and the notice line "cannot disagree". They can: notices are handed in separately, so a paused run can come without its notice. Work the notices for paused, failed and incomplete out of `Run`.
- `open_entry` opens a closed or switched-off entry. The menu cursor prevents that, but the palette and the chip don't go through it.
- When the source was deleted the project counts as ready, so Governed Development and Design Canvas open without it. Same as today.
- `MenuFacts` can't say "not known yet". While the folders are still being checked, a restart could land on the menu.
- Esc in a search box that is already empty does nothing if the field is marked `KeepsEsc`. It should then pass the key on.
- "The inspection failed: Is the key set?." has two end marks (`notices.rs:220`).
- From one earlier inspection straight to another, Back lands on the row of the first.

**Planted breaks:** 22, of which the tests caught 14. **Not noticed:**

1. A project with no folder linked at all has no hold. Only "some linked" is tested. **Add this one first.**
2. During a run the Cost slot shows the limit of the next run instead of this one (both are $50 in the tests).
3. After a failed run the holds are ignored.
4. "Read only" is lost when the inspection shown is still running or paused.
5. "5 of 3 parts missing".
6. "and N more" is wrong from four notices on.
7. An amount under one cent shows as $0.00.
8. The reason for one repository in the state "partial" (can hardly happen).

**Fine:** From all 11,539 states reachable inside the Inspection in seven moves, Esc goes exactly one step and gives the focus back. There is no loop, no dead end and no place without a way back. A run with missing parts never reads as "Finished" or "Clear". No dashes, no client names, local paths or hardware names in the added lines. The largest code file has 369 lines. I found nothing built that the plan doesn't ask for.

## Questions for the owner (before December 29)

1. **May a project with results be opened when a folder is not linked?** The map says entries that need a repository are closed. *Recommendation:* yes. Reading and exporting stay open, only Start is held.
2. **You typed half a reason and press Esc until you leave the page. Ask, or keep the text?** *Recommendation:* keep it without asking. It is there when you come back, as it is today between the buttons of the table.
3. **Should "Finished" name files that were left out** (too large, generated, excluded)? Today they don't count as missing, so the strip says "Finished" and "Clear" without a word about them. *Recommendation:* yes, as the small line: "24 Dec 2026, 12 files not read".

## Checks run, and what was not checked

Run for `camerata-ui-core` at the reviewed sha: 1,415 tests pass, `cargo fmt --check` and clippy with warnings as errors are clean.

Not checked: the app itself, the other crates (also not after the trial merge), and the mockup in a browser (its code was read only in part). PR 1846 was read only where it meets the navigation, and it was still changing. What Exit does with a decision that is not stored yet is open: the model says nothing about it.
