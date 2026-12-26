# Last look at the navigation logic (`claude/nav-core`)

**Reviewed sha:** `5464b85bc45717309e42fa155e2f54d51fc54caa`, only the difference since `c10c3765a`

**VERDICT: APPROVE**

No must-fix. The four points are done as I meant them. What is left belongs in the stories and can be written down before they are built. One question is for the owner, best before December 29. Paths without a folder are under `crates/ui-core/src/`.

## 1. The four points

| Second look | Done? |
|---|---|
| 1. A second run hides the results from Export | Yes. Export has a fact of its own (`Results`) and says of which inspection it speaks |
| 2. A run cut off by a crash has no state | Yes. It is "Stopped" and offers "Run what remains", unless the folder is missing or another build started it |
| 3. Story B4 and the three prompts | Yes. All three are named, the text follows its place into a new inspection, and the old line in part 2.4 is gone |
| 4. The files not read | Yes, as story A5. See below |

**The mixed cases**, with a finished inspection of 21 December and 11 held. In all eight, Export says "11 held, From the inspection of 21 Dec 2026":

| Second run | Folder linked | Folder not linked |
|---|---|---|
| Going | "Running", no notice | "Running", notice "Link repo" |
| Waits at its limit | "Decide" | "Decide" first, "Link repo" behind it |
| Stopped or crashed, no report | "Run what remains" and "Inspect again" | "Link repo" first, Start "1 hold" |
| Failed, no report | The reason and "Inspect again" | The reason first, Start "1 hold" |

I planted ten breaks in the new code. The tests caught all ten.

## 2. `from_server.rs`

Every state the list can send is covered: complete, stopped, failed and running, each with and without a report, and waiting at the limit. A new state would not compile until somebody decides what it is.

**The list does not use the same word yet.** It still shows its own, and story D7 changes that. The function for it is there and tested. Three gaps are under Later.

## 3. Story A5

It works for both answers. Images and the like are counted apart, and only `in_the_small_line()` knows the answer. D2 depends on A5 in its text and in the order of the stories, so nobody who follows the plan builds the line first. The test over every reason is in the right crate and does not compile when a reason is missing. One test in D2 fits only one of the answers, see Later.

## Later

For D2:
- **A failed run gets two words.** When a job fails, its saved run stays unfinished, so the list calls it "Stopped" while the open app knows "Failed" and the reason. `ServerRun` takes the state of the list, and nothing says how the state of a job gets into it. Name one function for that too, and keep the reason.
- **"Failed" offers no "Run what remains"** (`inspection_strip.rs`, `Run::Failed`), although the server allows it for such a run. Status should offer it for every run with `resumable_here`, not only for one that was stopped. Otherwise the person starts over and pays twice.
- `the_strip_and_the_run_figures_name_the_same_number` can't hold as written if images count. The strip would say 312, while "Files in scope" leaves images out and the Run figures show no number of files not read. Give them a line of their own for it.

For D4:
- If both inspections are from the same day, "From the inspection of 24 Dec 2026" doesn't tell them apart. Add the time then. The list names the start and the strip the end. Use one of them.

For D7:
- The list doesn't know that a run waits at its limit, so it says "Running" where the strip says "Paused at the spend limit". The comment on `of_row` ("Enough for `Run::word`") is not right there.
- While "Run what remains" goes on with an inspection that has a report, the list keeps the old state (`inspection_history.rs` in the server, `rows`).
- The filter and its counts are worked out in the server by the old states. "Incomplete" and "Failed" are one state there. D7 has to name that file.

For A5:
- "Clash: none" is not right. `feat/audit-report-export` changes the Coverage lines of the same file. Build A5 after it has landed.
- An inspection saved before the engine counted these files does read as 0: the server fills in zeros for missing fields. To show "not recorded" needs more than the one line in `scan_ledger.rs` that A5 lists.

For B4:
- In the stacked view one reason can stand for several ticked places. The story keeps text "by place". Say that it comes back only for the same set of places.

## Question for the owner (before December 29)

**A second run ends at its spend limit and saves a part of its results. Which inspection counts then?** Today the newest one with a report does, so the part takes the place of the finished inspection. That one becomes read only: what was still held in it can't be decided any more, and no package can be built from the part until the rest is paid for. The server does this today, the navigation didn't bring it in. But stories D4 and D7 would build on it. *Recommendation:* the finished inspection stays the one to decide and export until the second run is complete too. The part can be opened and continued.

Still open from the second look: whether the small line counts images and fonts.

## Checks run, and what was not checked

At the reviewed sha for `camerata-ui-core`: 1,436 tests pass, `cargo fmt --check` and clippy with warnings as errors are clean. The conflicts with `feat/audit-report-export` (`8a1040892`) and `feat/one-singular-table` (`3d66c2bf9`) are in the same files as before. I did not run the tests on the merged state again. No dashes, local paths or hardware names in the added lines. Not checked: the app itself and the other crates. What the server does comes from reading its code.

---

# Second look (`c10c3765a`)

What follows is the second look as it was. Its four must-fixes are done.

**Reviewed sha:** `c10c3765ad8b3b351cf6a8b23d5ecf343be8dee5`, only the difference since `03e13201a`

**VERDICT: CHANGES**

All five must-fixes are done as I meant them. The Esc ladder holds, also with the three decisions combined. Four points are left: one in the code, two in the stories, and one in both. The first comes from the wording I gave myself in the first look. Nothing is broken for anyone today, because no screen uses this code yet. Paths without a folder are under `crates/ui-core/src/`.

## Must-fix

**1. A second run that was stopped hides the finished results from Export.** `inspection_strip.rs:361`
The strip knows one `Run` and works out Export from it. A project can have both: a finished inspection from Monday and a run from today. If today's run is stopped, fails or crashes before it saved a report, it has no results of its own. For the server Monday's inspection is then still the latest (`inspection_history.rs`, `rows`). But Export says "Nothing to export yet". If the person opens Monday's inspection from the list instead, it is read only, so they can't decide what still holds the package. That goes against decision 5.
*Fix:* give `StripFacts` a second fact, the latest inspection with a report (complete or not, how many held). Status, Cost and Start speak of the run, Export of the results. "Nothing to export yet" only when there are none. Test: finished, then a second run stopped, failed or crashed. Say in plan 2.3 what Export shows while a second run is going, and that the latest inspection is never the read only one.

**2. A run cut off by a crash has no state.** `inspection_strip.rs:64` and `:70`
`Stopped` means "the person stopped it", `Failed` means "not because the person stopped it", with a reason from the server. After a restart the server can't tell the two apart: both are `Interrupted`, and the list of inspections calls both "Stopped". By the comments the strip would say "Failed" with the chip "Inspection failed" and no reason. **Start** offers only "Inspect again", which starts over. The notice "did not finish" has no button, although "Run what remains" goes on with what is already paid for.
*Fix:* let `Stopped` cover both. Add one function from the server's state to `Run`, so list and strip use the same word. Give a stopped run a way to "Run what remains" (for example the button of `UnfinishedInspection`, which opens Status). Say in D2 that this also needs the folder.

**3. Story B4 keeps only one of the three prompts, and one line of the plan contradicts decision 6.** Plan, B4 and part 2.4
- B4 lifts `KeptTable` above the page. The reason typed in the **code viewer** (`cockpit/viewer/host.rs:462`) and in the **stacked view** (`cockpit/stack/host.rs:42`) is not in it. Both live in the window, and Cancel and Esc empty them alike. The first Esc loses the text, in exactly the place my first must-fix was about. Name both files in B4 and add a test for each.
- A new inspection takes the place of the one with half a reason. That one is then read only, so its text is kept where nobody can use it. Decisions already carry over by place. Do the same with the text: it is there when the same place is opened in the new inspection. If the place is gone, the old inspection shows the text to copy.
- Part 2.4 still says "A switch is refused while a reason prompt has text". D6 says a press hides the prompt and keeps it. Drop the old line.

**4. Story D2 is not exact enough about the skipped files.** Plan, D2 and part 6
The author is right: `run_figures.rs` lacks exactly seven of the engine's 17 reasons, and the sum is too low. The other two branches don't change that. But the story does not stop anyone from building the line first:
- "First" stands only in part 6. D2 itself names no order.
- `the_app_counts_every_reason_the_engine_counts` can't be written in `ui-core`, which does not see the engine. It belongs in `crates/server`, which already uses `ui-core`. D2 does not name that crate.
- `files_not_read` takes any number, and the sum in `RunFigures` is private. So a second sum can appear.

*Fix:* make it a small story of its own before D2, and let D2 depend on it: the seven fields, the test in `crates/server` over every `SkipReason`, and one public function that both the strip and the Run figures call. It also has to say what happens to **Coverage** in the Run figures. That share counts files not read, so it drops as soon as images count: 100 files read and 300 images would read 25%. See the question.

## The five must-fixes of the first look

| First look | Done? | Without the fix |
|---|---|---|
| 1. Esc closes what was opened last | Yes, any order, the same kind twice included | 6 tests fail |
| 2. A hidden prompt | Yes, as the owner decided. The rest is in the stories, see point 3 | 2 tests fail |
| 3. `Run::Stopped` | Yes, word for word. See point 1 for what my wording missed | 1 test fails for the text, 1 for the chip |
| 4. A folder that is not linked | Yes, also after a crash and while nothing is known yet | 2 tests fail |
| 5. "Inspection" in the breadcrumb | Yes, with a press on every part of every breadcrumb | 2 tests fail |

I planted 26 breaks: the fixes taken out one by one, and the eight that nobody noticed last time. **All 26 are caught.** My points under "Later" are done too, except the deleted source, which stays as it is today.

## The three decisions combined

| Case | Result |
|---|---|
| Stopped, folder not linked | Opens. Start says "1 hold, Every repository linked", the notice offers "Link repo". Export: point 1 |
| Waiting at the limit, folder not linked | Opens. Chip, slot and notice agree, "Decide" is there, nothing is held |
| Crash and reopening | The Inspection opens again, also before the folders are checked. What it says there: point 2 |
| Hidden prompt with an overlay open | One Esc closes the overlay, the next leaves the page. The prompt is not touched |
| Two inspections with a prompt each | 96 walks up to Projects: every press does something visible, and only the prompt on screen closes. Keeping both texts is up to B4: point 3 |

So the ladder eats no Esc. A typed reason can still be lost through the gaps in point 3, and finished results can be shut off through point 1.

## Merging

| With | Conflicts | After resolving |
|---|---|---|
| `feat/audit-report-export` (`8a1040892`) | **New:** `lib.rs`. Keep both lines (`project_menu`, `project_inspection`) | 1,443 `ui-core` tests and clippy pass |
| `feat/one-singular-table` (`3d66c2bf9`, which now contains the branch above) | `lib.rs`, now in **two** places, and the Inspection table in `docs/NAVIGATION_MAP.md`, as before | 1,488 `ui-core` tests and clippy pass |

The plan's sentence "there are two conflicts" needs the extra `lib.rs` lines. Nothing was pushed. In one of two full runs `the_tree_of_thirty_thousand_held_rows_is_built_quickly` failed, with 1.56 s against a limit of 1.5 s, while other builds were running. Alone it passed every time. It belongs to the other branches.

## Later

- **C2 has to name the gate of today.** `cockpit/app.rs:558`, `:571`, `:596` and `:648` draw a paused notice in place of the whole Inspection, Rules, Design Canvas and Governed Development, and the window to link a folder opens by itself. An open menu entry leads to that notice until the gate goes. C2's tests would notice, but its file list has only `app.rs`, not the consoles that must then hold their own actions.
- `has_inspection` can come from `ProjectInspections` on the other two branches. C2 should name it, so that nobody builds a second count.
- Rule 8 of the map says a project without a repository "shows all four as disabled". With an inspection the Inspection stays open. The code is right.
- Part 2.4 says Esc in the details gives the keyboard back to the table first. The ladder has no layer for that, so Esc would go to the menu. Add it or drop the line.
- An inspection saved before the engine counted skipped files probably reads as "0 not read", not as "not recorded", because the server fills in zeros. From reading, not tried.

## Question for the owner (before December 29)

**Should "files not read" count images and fonts?** The engine and the client report count them, so a project with 300 images would say "24 Dec 2026, 312 files not read". *Recommendation:* yes, the same number everywhere, and Status names the groups ("300 images and fonts, 12 others"). The Coverage share in the Run figures should then leave out files that are not code, or it looks far too low.

## Checks run, and what was not checked

At the reviewed sha for `camerata-ui-core`: 1,431 tests pass, `cargo fmt --check` and clippy with warnings as errors are clean. No dashes, local paths or hardware names in the added lines. Not checked: the app itself and the other crates, also not after the trial merges. What the server and the screens do comes from reading their code.

---

# First look (`03e13201a`)

What follows is the first review as it was. Its must-fixes are done.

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
