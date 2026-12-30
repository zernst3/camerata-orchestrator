# Navigation screens: what is built

**Status:** built, reviewed and approved: the groups B and C, D1, D8 and E2, the long texts, the join with the landing branch of December 29 and the part "Nothing hidden, lost or false". It does not land before the owner has tried it. Branch `claude/nav-screens`.
**Plan:** [navigation plan of December 25, 2026](2026-12-25_navigation-plan.md). The names B1 to C4 are its stories.
**For:** the owner, the engineering manager and the reviewer.

## In short

- A project opens on its **menu**. The row of tabs is gone. **Back**, the breadcrumb and **Esc** go one level up.
- Leaving a screen loses nothing. A running inspection goes on, and ticks, filters, open rows, the selected row and half a typed reason are there when you come back.
- A chip in the bar says on every screen what an inspection does.
- "Start over" is now **Set up a new inspection**, with the line "Your earlier inspections and decisions are kept." It does what it did.
- The settings of an inspection open over the page from a gear, with S or from a refusal that names one. The page says the choices of the next run in one line.
- The rest of the Inspection page still looks as before. The strip and the other overlays are group D.

## Built

| Story | What you see | Main files |
|---|---|---|
| B1 | Nothing. The click-throughs reach every screen through shared helpers in `clickthrough/support.rs` | `crates/ui/tests/clickthrough/` |
| B2 | A run is followed above the page, so its progress, a pause at the spend limit, a failure and the report are there after a look at another screen | `scan/run_session.rs` |
| B3 | Ticks, picks, decisions, adopted conventions, staged options and the texts for the package stay | `scan/review_session.rs`, `kept_texts.rs` |
| B4 | The table keeps search, filters, open groups, scroll and the selected row. Half a reason stays, for each place in the code | `one_table.rs`, `kept_texts.rs` |
| C1 (#1252) | Projects can be searched by name and the list says how many there are | `projects_home.rs`, `project_search.rs` |
| C2 (#1253, without #1180) | The project menu, Back, the breadcrumb and one frame for every screen. A folder that is not linked closes no screen | `project_menu.rs`, `top_bar.rs`, `app.rs` |
| C3 | Esc closes what was opened last, then goes one level up. The keyboard is always somewhere useful | `esc.rs` |
| C4 (#1514) | The run chip in the bar and on Projects | `run_chip.rs` |
| D1 (#1520) | One frame for everything that opens over a page, and all settings of an inspection in it | `overlay.rs`, `settings_overlay.rs`, `scan/this_run.rs` |
| D8 (#1511) | Schedule is a screen below the Inspection, with its name in the bar. Nothing changes while that part is off | `schedule.rs`, `top_bar.rs` |
| E2 (#1523) | A screen slides in from its side and an overlay appears. Nothing moves with reduced motion | `style.rs`, `top_bar.rs` |
| Long texts | A long text shows its first sentence, and a button opens the rest. See "Long texts" below | `ui-core/long_text.rs`, `long_text.rs`, `rule_reader.rs` |

## Open

- **D2 to D7, E1, E3, E4** were left out as asked.
- **The line "at a glance" on the project menu.** It needs figures that no route gives in one answer yet.
- **Reopening at the last place after a crash.** The logic is there (`AppNav::saved`, `AppNav::reopen`), nothing writes it down yet.
- **Pictures.** See "Pictures" below: the new ones have to be approved on a Mac.
- **Points of review 3 for later.** In Limits the line "Not saved yet." is far below the first fields. The gallery has no state of the projects list with and without a match.
- **Points of review 4 for later.** The two gears have the same name and open different places, until D2.
- **A point of the review of "Nothing hidden, lost or false" for later.** When a very slow change is stored while the settings are open again, their controls are drawn anew: the keyboard loses its place and an open list closes. What was typed stays.
- **#1180** (repositories and rules leave the Inspection), so no entry of the menu is ever closed yet.

## Nothing hidden, lost or false

The later points of the reviews that hid, lost or falsified something. All of them are done.

| It was | It is |
|---|---|
| A form that was left between **Save** and the answer said "Not saved yet." on a saved value. An imported ruleset stayed in its field, ready to be imported twice | The answer reaches the form above the page, and the message about it comes on whichever screen you are |
| A saved change of a learning that the server refused said nothing | "Could not save the entry." |
| What was typed into a learning while its **Save** was on its way went with the form, which closed when the answer came | The form stays open with the newer text, and a message says "The entry is saved. What stands in the form now is not saved yet." |
| A learning that was opened again while its **Save** was on its way showed the old text, and a second **Save** would have put that back | It shows what was sent, until the server has answered and the list is read again |
| When a learning was refused after its form had been closed, what was written was gone | The entry opens with it and says "Not saved yet.", until it is saved or closed again |
| A summary for the client was thrown away when the server never said which inspection it was written for, or when that inspection already had another one | It stands in the export panel under "You wrote this for an earlier inspection", with **Copy** |
| After **Change the client name** the old refusal stayed under the export button | It goes when the new name is stored. Every other refusal stays |
| Settings that opened again during a very slow change showed the old value as the one in use | "A change is still being saved" stands above them, and they show the new value once it is stored |
| A long text ended after "Prof." or "No.", and "It is safe. Only if the table is public…" showed its first half | The sentence is shown to its end |
| When a changed setting was not stored in time, **Start inspection** was on, promised to say why it does not start, and did nothing | The pre-flight is an old one: Start is off, a message says why, and **Work out the pre-flight again** is there |
| **Start inspection** waited for a change without a word | A message says so. It promises no start, because most changes are for the run. When one is, a second message says that nothing was started and stays until it is closed |
| The page did not say that the settings hold something that is not saved | The line "This run" says "The settings hold a change that is not saved. It is not in use." It means what the form means: an empty line in the list or `7.50` for `7.5` is no change, neither there nor in the form |
| Saving the sample size put the saved escalation formula back over one that was typed and not applied | The formula stays, with "Not saved yet." |
| The message for a client name that did not reach the server ended with the raw error and the address of the app's own server | "The server did not answer. Leave the field once more to try again." When there was an answer that could not be read, it says that instead |

An inspection and an export wait now for every form of the settings and the rules that is on its way, for example a rule of your own. Before, they waited for the settings of the inspection only.

The review asked whether a **Start** that waits gives a wrong reason when another project is opened meanwhile. It can't: a project is opened from **Projects** or **Rules**, never from this page, so the page has gone by then and the waiting with it. Nothing starts and nothing is said, which is why the first message asks to stay on the page.

## Choices

Made without asking, each the careful way.

**Leaving and coming back**

- What is kept lives as long as the app window. After a restart the saved draft and the server have the decisions and ticks as before, and half a reason that was not stored is gone.
- When the saved draft can't be read on the way back, the results stay on the screen with a line above them, and nothing is saved until it could be read. The first time they are not shown until then, as before.
- The kept ticks are merged with what the Rules screen put into the saved draft meanwhile. Neither takes the other's.
- **Set up a new inspection** drops the table's place, the ticks and the picked repositories, and cancels a save that still waits. Half typed reasons stay: they belong to a place in the code.
- An earlier inspection lists the texts that were typed there and never stored, to copy.
- A form with a **Save** of its own keeps what was typed and not saved: the list of excluded files, a rule of your own, a ruleset to import, the product brief, the operating principles, the project memory, the limits, the model bands, the L3 review and the stall thresholds. A ruleset that was refused stays in its field too; before, it was cleared. Beside **Save** such a form says "Not saved yet." while it holds something that is not in use. A form that only adds something (a rule, a ruleset, a learning) has no such line, because nothing in it looks like a setting.
- **Set up a new inspection** and **Complete onboarding** on the results are held while a decision is not stored on the server, and the line beside them says why. Both throw the saved draft away. Otherwise the line "Your earlier inspections and decisions are kept." would not be true in every case. The dialog on Projects names that case instead, as before.
- The forms of Governed Development are not kept. That part is off in version one.
- The project title and **Prepared by** typed for an export are kept for the project. An **Executive summary override** stays with the inspection it was written for: the next inspection starts without one, and the text is there again when the earlier inspection is opened. An export that meets a newer inspection goes without it and says so.
- An undo in the code viewer closes its prompt and keeps the text.
- The dialog for writing a convention into a repository and a prompt that still reads its rows ("Planning") are not kept.
- An edit form of the side pane is kept with its table. Esc in it still cancels it, as before.

**Menu and bar**

- **Continue where you left off** and **Set up a new inspection** land on the menu, like every other way to open a project.
- Routines has no entry. Its code stays until #288.
- A repository that isn't linked holds the same actions as one whose source was deleted: starting an inspection, writing rules into the repository, everything in Governed Development that edits, builds, tests or ships the code, and publishing a design.
- Picked repositories are kept for each project.
- The page reads the open project again when another one is opened on Rules, and when a folder is linked or cloned.
- While the server has not answered yet, the usage meter says "usage …" and no longer shows a dash.

**Esc**

- Every text field and every list to pick from keeps Esc. An empty search box lets it through.
- Esc on the question after **Open** ("Continue where you left off") closes it without an answer.
- Esc over the Start panel's question about the spend limit does nothing. That file belongs to another branch.
- In an earlier inspection Esc goes to the menu. The step back to the list comes with group D.
- A press that is held down counts once, and two quick presses never skip a level.

**Run chip**

- On Projects each project with a run has a chip with its name.
- **Stop here** at the spend limit takes the chip away: the pause was seen and answered.
- "Inspection failed" stays until the next start, also for a start that was refused. The reason is one press away.
- "Status open" is the part of today's page that says what the run does. The Status overlay (D2) takes its place.

**Settings**

- Until the strip is built (D2) there are two gears: one at the top of the page, and the one in the progress line that opens the settings of the review.
- The choices of a run show in the settings once there are rules to run with, as before.
- Changing a choice of the run makes the pre-flight an old one, as the start panel has it since December 29. So does a changed setting of the project now, for example another finder: the figures were for the old one.
- **Inspect** and **Start** wait for a setting that is still on its way to the server. Without an answer they start nothing and say why. After a change for the run itself **Start** starts nothing either: the figures that were read are not those of the run any more.
- Esc in a field of the settings closes them. In the escalation formula and the sample size Esc used to put the saved number back; now what was typed stays, with "Not saved yet." beside it, because closing must not lose it.
- A client name that the server refused stays in its field. It is sent again when the field is left the next time.
- The way to the setting stands above the pre-flight and not in it, because that file belongs to another branch. "Add the Anthropic API key" keeps its own button.
- The two steps of the walkthrough about the client name and the spend limit now point at the gear and at "Change", because the fields themselves are behind them.

**Schedule**

- The plan opens it from a button in the view Inspections, which comes with D7. Until then the button stays where it was.

**Movement**

- The entrance animations of the past were switched off because they flashed. These slide and don't fade, so the dark ground never shows through.
- The page behind an overlay is blurred. It does not step back: the overlay is drawn inside the page, and a page that is scaled would scale it too.

**Checks**

- The server tests ran in batches, because all of them at once need more disk space than there was.
- 31 server tests and the click-through `clickthrough_finish_deleting` check what happens without permission for a folder. They need an ordinary user and ran as one; as root they fail, also without this work.
- A whole inspection takes 20 seconds and more in a click-through, because the server looks for its batches every 10 seconds. That wait has a limit of its own now (`RUN_PATIENCE`), since the ordinary one ran out on a busy machine.
- `scripts/test-cargo-disk-guard.sh` fails on Linux, also without this work: it calls `df -g`, which only macOS has.

## What the row of tabs did, and which test covers it now

| The row of tabs | Now | Test |
|---|---|---|
| Listed the consoles that are switched on, in their order | The menu does | `with_every_part_off_the_menu_is_exactly_version_one`, `with_every_part_on_the_menu_has_every_console`, `the_menu_lists_the_consoles_that_are_on_and_back_in_order` |
| Opened the view of a tab | An entry does | `each_menu_item_opens_the_view_its_tab_opened` |
| Led back to Projects | Back, the breadcrumb and Esc | `the_breadcrumb_goes_to_projects_and_to_the_menu` |
| Carried the usage meter | The bar does | `the_usage_meter_shows_on_the_menu_and_on_a_console` |
| Carried the marks of the walkthrough | The entries do | `the_tour_targets_sit_on_the_menu_items` |
| Opened Inspection for a saved screen that is off | Same | `a_saved_screen_that_is_off_opens_inspection` |

## Long texts

Text that comes from data has no limit. The longest text of the rule library has 1604 words and stood in the side pane as one block. The places below were found by going through every screen. Only the display changes: no stored text, rule text or text for the client.

**How it looks now.** Up to 60 words are shown whole. A longer text shows its first sentence and **Show all** with the number of words. Open, it stands in paragraphs. A list shows its first five lines. **Copy** takes the whole text. Nothing is cut away. The id of a rule in a text opens that rule over the page, to read only.

**What folds and what never does.** Only what a rule, a model, a tool or a person wrote folds. What the app itself says is always whole: a refusal, a warning, an error, an offer and a notice. It says what happened and what to do, and neither may stand behind a press. A test looks for a line of the app that folds again.

**What counts as the first sentence.** "1.", "e.g.", "vs.", "U.S." and a full stop in code or in a link end no sentence. Fewer than four words take the next sentence along, and so does a sentence that the next one takes back ("Unless", "Except", "But", "However", "Only"). A block of code at the beginning shows as one. When a line ends inside a sentence, "…" says that it goes on.

| Place | Text | Longest | Now |
|---|---|---|---|
| Side pane, "Cited standard" | text of the chosen option of a rule | 1604 words (ARCH-SERVER-AUTHZ-1), half have under 40 | folds |
| Rule window, alternatives of a rule | text, why | 1604 and 182 words | folds, the choice stays its own button |
| Rule window, the question and why it matters | question, why | 68 and 387 words | folds |
| Rule window, places of a rule | one line for each place | no limit | first five, then a button |
| Side pane, finding | detail, fix, what it means for the business | no limit | folds |
| Side pane, first and second check | reasons | no limit | folds |
| Side pane, decision, thrown out, possible false positive, why it is in the queue | reasons | no limit | the first sentence always shows |
| Group pane | summary, both reasons, decision | no limit | the first sentence always shows |
| Table, hover of the two checks and the markers | the same reasons | no limit | the first sentence, the pane has the rest |
| Results, notes of a run | every note on one line | no limit | one line for each note, all of them |
| Results, rules checked in CI and not here | ids of rules, only on hover | no limit | a block that opens |
| Banner "Incomplete" | reason and files of each failed pass | 400 characters for a provider's error, else no limit | folds, the count shows |
| Files not read | paths, 100 for each group | no limit on groups | the same block as before, now from the shared component |
| Exclusions | patterns that match nothing or can't be checked | no limit | folds |
| Notices, warnings, refusals and errors | what the app says, with up to 600 characters from a tool | no limit | whole. A long notice waits until it is closed |
| Engine Check | detail, fix, reasons, summary | no limit | folds |
| Words for the client, kept texts, reviewer's findings | texts in full | no limit | folds |
| Resume plan, diagnostic bundle, a plan as printed | a printed text | no limit | wraps and scrolls in its own box |
| Investigation note, drafted story, design draft | Markdown | several pages | scrolls in its own box |
| Agent questions, reasons, gate decisions (switched off in version one) | the agent's words | 500 characters for an option, else no limit | folds |

**Always in sight without opening anything:** severity, why a row is held, every refusal, warning, error and offer of the app, the notes of an inspection and what a deletion takes away.

**Not folded, on purpose**

- A stale edit and a stale decision show whole. They keep their room when they leave, so that no button moves under the pointer, and a text that opens would break that.
- The windows that delete something show every warning and every loss. They scroll.
- The lists of files and patterns that hold a start and have a button on each line.

**Open**

- The start panel and the plan before a start belong to another branch. In the plan the reasons for files left out, the warnings and the refusal are still whole. There the shared component can be used as it is.
- "Not stored" in the table still says why only on hover. The banner above the table says it too.
- The search of the page and marking with the mouse don't find the closed part of a text. **Copy** takes all of it.
- For an id that this version doesn't know, the rule window says "Reading the rule…" for a moment before it says so.
- Half a reason in the list of kept texts folds like any other text. **Copy** has all of it.
- Some hovers are still whole: the earlier wording of an edited text, the sources behind "verified" and "also in".

## Try by hand

1. Open a project. The menu shows. Go through it with the arrow keys and Enter.
2. In the Queue search for something, open a group, select a row and start to type a reason for **Ignored**. Go to Rules and back, then to Projects and back. Everything is as you left it.
3. Press Esc a few times from there: the prompt closes, then the menu, then Projects. Press Enter twice: you are on the same row.
4. Start a small inspection, open Settings and watch the chip. Press it.
5. Untick a rule on the results, go to Rules at once and come back. The tick is still off.
6. Open a project whose folder isn't linked. Read the results and export. Only starting an inspection is held, with the reason.
7. On Projects, search by name.
8. On the Inspection page press **Settings**, type a spend limit and press Esc. The line "This run" says it. Pick another finder and press **Back** at once: the line follows. Clear the client name, try to export and press **Change the client name**.
9. Select a finding with a long "Cited standard". Press **Show all**, then the id of a rule in the text. Esc closes that rule, and the text is still open.
10. On the Inspection page press **Settings**, type a line into the list of excluded files, don't save it and press **Back**. The line "This run" says that the settings hold a change that is not in use. Then in **Limits** type a number, press **Save** and go to another screen at once. Back in Limits the number is saved and no "Not saved yet." stands there.
11. In the project's settings under **Project memory** open a learning, change it, press **Save** and go on typing at once. The form stays open with the newer text, and a message says that it is not saved yet.

## Pictures

The settings overlay in the real app, with the sample project: [1440 by 900](nav-screens/settings-overlay-1440x900.png) and [1000 by 800](nav-screens/settings-overlay-1000x800.png). The click-through `the_settings_fit_a_large_and_a_small_window` takes them.

The committed pictures are taken on macOS, and this work was done on Linux, so no picture is changed on this branch. The pictures before and after were compared on Linux.

New states, to approve on a Mac with `scripts/visual-approve.sh`:

- `nav/project-menu`
- `nav/console-breadcrumb`, with a long project name and the run chip
- `nav/chip-paused`, `nav/chip-failed`
- `nav/settings-overlay`
- `text/standard-closed`, `text/standard-open`, `text/files-closed`, `text/files-open`

Old states whose picture changes, to approve as well:

- `settings/*`: the hint says "Enter saves." and no longer "Esc reverts". A formula that is typed and not applied says "Not saved yet."
- `inspection-settings/*`: the last line names the new place of the escalation budget
- `tree/node-prompt`, `tree/place`: the hint under the table says "Esc closes"

The landing branch of December 29 changes one more line: the status line over the table counts the ignored rows that stay open until the client confirms. So every state with that line changes: `detail/*`, `engine/*`, `export/blocked`, `export/blocked-many`, `export/clear`, `export/one-line-two-reasons`, `queue/*`, `shell/held-count` and `tree/*`.
