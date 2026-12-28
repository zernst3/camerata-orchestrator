# Navigation plan: levels, screens and the one table

**Status:** agreed by the owner on December 25, 2026 (part 5). The four stories of group A are built in `ui-core`. No screen uses them yet.
**Base:** `feat/audit-report-export` at `ab166bff0`, read on 2026-12-25.
**Mockup:** [navigation-mockup/index.html](navigation-mockup/index.html). Open the file in a browser. It needs nothing else.
**For:** the owner and the builders of epic #1179 after the first version.

## In short

- The four levels stay: Projects, project menu, Inspection and one step below it.
- The Inspection becomes **one screen that never scrolls**: a strip with four slots (Status, Cost, Start, Export), one row of buttons and the one table.
- **Four of the six planned Inspection screens go.** Review findings, Saved inspections and Choose rules are views of the table now. Client package becomes an overlay from the Export slot.
- Two steps below the Inspection stay: an earlier inspection opened read only, and Schedule (only when that part is switched on).
- The plan has 25 stories. Five are logic without a screen: A1 to A4 are built, A5 is next.
- The owner decided the four open points on December 25, 2026 (part 5). The mockup shows them.
- Three more came on December 26, 2026, after the review of the logic (part 6): what stays open without a linked folder, half a reason typed and files that were not read.

---

## 1. What stays, what the one table replaces, what is contradictory

### 1.1 The newest word

Two rulings set the frame. Where an older text disagrees, these two win.

| Date | Ruling | Place |
|---|---|---|
| 2026-12-21 | "the Inspection page is ONE TABLE with switcher buttons, and every list on it is a view of that table" and "a sub-screen that only held a list becomes a view of the one table." | [#1178, comment of 2026-12-21](https://github.com/zernst3/camerata-orchestrator/issues/1178#issuecomment-7899598261) |
| 2026-12-25 | "the review has one table and nothing beside it. The row of buttons (Queue, Conventions, No convention, Not assessed, Rule options) stays and works as filters on that table. The separate Review button, the lane tabs and the old Queue table go from the screen." | [#1771, comment of 2026-12-25](https://github.com/zernst3/camerata-orchestrator/issues/1771#issuecomment-8075613172) |

The owner's sentence in the task for this plan says the same: "there should be one singular table, period, end of story. With the queue and other buttons as filter options, so to speak." It is not in an issue or in the repository, so it has no link here.

### 1.2 The stories were partly reworked already

The task says the rework of the 16 stories never happened. That is half true.

- **Five stories were closed on 2026-12-22**: #1512 (Saved inspections), #1517 (Review findings), #1518 (Client package), #1519 (main screen with Start and the run) and #1521 (Choose rules). The reason on each: "Dropped by the owner on 2026-12-22: the one-table Inspection page (#1624 and the one-table stories) already does what this separate screen was for." ([example](https://github.com/zernst3/camerata-orchestrator/issues/1518#issuecomment-7934322774))
- **#1510** (the model in the core) is built. Step one of **#1509** (click-throughs use shared helpers) is on the branch.
- **Nine stories are still open and still describe the old picture.** #1513 waits for the closed #1512, #1520 for the closed #1519 and #1522 for the closed #1521. #1524 wants "every screen and overlay" walked, #1522 wants "all six screens".
- The code and the map were not updated. `crates/ui-core/src/console_nav/inspection.rs` still names `ReviewFindings`, `ClientPackage`, `SavedInspections` and `ChooseRules`. `docs/NAVIGATION_MAP.md` still lists them as sub-screens.

So what is missing is: new texts for the nine open stories, the model, the map and a home for what the five closed stories held.

### 1.3 What stays

| Ruling | Text | Place | In this plan |
|---|---|---|---|
| Four levels | "Four levels at most: Projects, project menu, console main screen, sub-screen." | `docs/NAVIGATION_MAP.md`, rule 1 | Unchanged |
| Back and Esc | "Back and Esc go up one level and return you to exactly where you left" | Map, rule 2, and #1179 | Unchanged. See 1.5, row C |
| Screen and overlay | "Only overlays tint the background." | Map, decisions log 2026-12-14 | Unchanged. There is no third kind of place |
| Always visible | "the breadcrumb, a running inspection's status, the usage meter, chat and the terminal" | Map, rule 4 | Top bar and bottom bar on every screen inside a project |
| Q1 | "Schedule is built as an Inspection sub-screen here" | [Rulings on #1178](https://github.com/zernst3/camerata-orchestrator/issues/1178#issuecomment-7879732680) | Stays. It shows only while scheduled inspections are switched on |
| Q3, first part | "The one Inspection settings component stays whole in the Inspection settings overlay" | same | Stays |
| Q3, last part | "Client package shows the client name with a "Change" link to the overlay" | same | Stays |
| Q4 | "The run choices (checks, run mode, spend limit, deep compliance) live in the Inspection settings overlay, shown as a "This run" line beside Start." | same | Stays. The line is in the Start slot |
| Q5 | "A screen keeps its place by lifting its state into a shared session context, never by keeping hidden screens mounted" | same | Stays, and is needed more: going to the project menu takes the whole Inspection off the screen |
| Q6 | "Each screen's identity is a kebab-case slug in `data-screen` (overlays: `data-overlay`)" | same | Stays. Views get `data-view` in the same way |
| Q7 | "One generic navigation model in the core (`console_nav`), on signals, without the Dioxus router" | same | Stays. The enum of places changes |
| Q8 | "Esc during the walkthrough still exits the walkthrough; Esc on the main screen does nothing until the project menu (#1179) exists above it." | same | Stays. See 1.5, row C |
| Q9 | "Reduced motion follows the system setting only" | same | Stays |
| Q10 | "every other story waits for the inspection-ready bar and an unattended merge gate" | same | Stays |
| Q11 | "the sci-fi theme changes the look only and builds on these screens" | same | Stays. No story here has a theme branch |
| The strip | "four slots, always in this order": Status, Cost, Start and Export | #1597, "What to build" 2 | Stays as written |
| Never hidden | "Two or more collapse to the most serious plus "and N more"." | #1597, "What to build" 3 | Stays as written |
| Menu and breadcrumb | C1 to C9 | #1253 | Stay, with the item list of 1.5, row H |
| Search on the home | C1 to C8 | #1252 | Unchanged |
| Rules and repositories | "rules belong to the project and live in one place, the Rules console" and "Inspection has no repo step" | #1180 | Stays the goal. Until it lands the two steps are views of the table |

### 1.4 What the one table replaces

| Planned before | Place | Now |
|---|---|---|
| Sub-screen **Review findings** | Map, "Inspection" table, and #1517 | The button **Queue** and the filters above the table |
| Lanes Tree, Escalations, Engine Check, Flat view | `crates/ui-core/src/tree/shell.rs` (`Lane`) | Chips Escalated, Engine Check and Thrown out, and the Order choice "Flat" |
| Lane Settings | same | A section of the Inspection settings overlay |
| Sub-screen **Saved inspections** | Map and #1512 | The button **Inspections**. Opening an earlier one is a step below the Inspection |
| Sub-screen **Choose rules** (interim) | Q2 and #1521 | The buttons **Repos** and **Rules**, until #1180 |
| Tiles Project, Rules, Models and Start on the main screen | Map and #1519 | The strip and the button row |
| Sub-screen **Client package** | Map and #1518 | An overlay from the Export slot (decision 1) |
| Overlay **Project quick settings** | Map, Q3 and #1520 | The view **Repos** (decision 3) |

### 1.5 What is contradictory, and how this plan settles it

| | Text one | Text two | Settled how |
|---|---|---|---|
| A | #1597: five groups, "Findings", "Rules", "Repos", "Inspections" and "Client package", "each with a count, and a small dropdown where a button holds more than one view" | #1771, 2026-12-25: the row is "Queue, Conventions, No convention, Not assessed, Rule options" | The newer text wins. The five names come first, in that order. More buttons follow in the same row. **Decision 2** |
| B | #1624: "Exact labels: Findings, Rule options, Rules, Standards, Not assessed, Patterns across services." #1595 joins two panels into "Standards" | #1771: "Conventions" and "No convention" are two buttons and the first one is "Queue" | The newer text wins. "Conventions" and "No convention" are two filters over the same rows |
| C | Q8 and #1253's PO note: "Esc on the menu does nothing, as on every main screen" | Map rule 2: "Back and Esc go up one level". #1179: "Back and Esc always go up one level" | Q8 itself says "until the project menu (#1179) exists above it". Once it exists, Esc goes up. **Decision 4** |
| D | Q3: "Project quick settings holds project and source only". #1520: "its repositories with readiness and repo health" | #1178, 2026-12-21: "every list on it is a view of that table". #1598 makes Repos such a view | A list of repositories in an overlay would be a second list. The overlay goes. **Decision 3** |
| E | #1518 is closed: the page "already does what this separate screen was for" | The map still lists Client package as a sub-screen. #1597 has an Export slot with a dropdown and also a button "Client package" for two lists | One overlay from the Export slot. The two lists (Process gate, Remediation plan) are views in the button row. **Decision 1** |
| F | #1597: "tables and dropdowns, no new panels, modals or settings" | Q3 and Q4: an overlay for the settings | No conflict once named the same way. A slot's dropdown **is** an overlay, held under its slot. Inspection settings is the one component that exists today, moved |
| G | #1592: review settings "open in a drawer from a gear button" and from `S` | Q3: one settings overlay | One overlay. Review settings are its last section. The gear and `S` open the overlay at that section |
| H | #1253 C2: the menu lists seven consoles, Governed Development and Design Canvas among them | Map, "Switched-off parts": "the project menu is: Projects (back), Inspection, Rules, Repository Workspace, Docs and Settings" | The map wins. A part that is off is not listed. The order of #1253 stays for what is on |
| I | #1597: "the page opens on Rules; after a scan it opens on Findings" | #1597 item 5: the setup with its repositories comes first and "fills the view area as steps" | No repository: the page opens on Repos. Repositories and no finished inspection: on Rules. A finished one: on Queue |
| J | `console_nav`: "The main screen ignores Esc", and its breadcrumb starts at the console | #1253 C5: `Projects / <project name> / <console name>` | The model gets the levels above (story A2) |
| K | #1514: the chip "opens the Inspection main screen, where Stop and the checkpoint are" | The main screen as planned is gone | The chip opens the Inspection with the Status slot open |
| L | Map rule 3: "List sub-screens show the console's one table in a different view." | #1178, 2026-12-21: no list sub-screens | Rule 3 becomes "One table per console. Every list is a view of it, chosen with a button." (story A1 updates the map) |

---

## 2. Screens, overlays and table views after the rework

### 2.1 Rules that hold everywhere

- **Mouse.** Everything is a visible button or a row. Nothing needs a double click or a right click.
- **Moving.** Tab and Shift+Tab go from one area to the next. Arrow keys move inside an area. Enter opens.
- **Back.** A button at the left end of the top bar, on every screen that has a level above it. In an overlay it stands at the bottom left.
- **Esc closes one thing per press**, in this order:
  1. a text field that uses Esc itself. A search box does so only while there is text in it
  2. whatever was opened last: the code viewer, the stacked view, the command palette, a reason prompt, a form, a small window, the walkthrough or an overlay. So a reason typed in the code viewer closes before the viewer. The walkthrough goes before the overlay it stands over
  3. the step below the console (Schedule or an earlier inspection)
  4. the console, up to the project menu
  5. the project menu, up to Projects

  On Projects, Esc does nothing. The steps are in `console_nav/esc.rs`, and `app_nav.rs` goes up. Steps 4 and 5 are decision 4.
- **Coming back** puts the focus on what opened the place, with search, filters, scroll and the selected row as they were.
- **Half a reason typed** is kept without asking (decision 6). Esc, Back and the breadcrumb leave the page, and the text is there when the person comes back. A prompt that is not on the screen takes no Esc.
- **Top bar:** Back, breadcrumb, run status, usage meter.
- **Bottom bar:** the keys that work here, Commands, the assistant and the terminal. Today the assistant and the terminal float over the page. In the bar they never cover a row.

### 2.2 Levels and screens

| Place (`data-screen`) | What for | Mouse | Keyboard | Back and Esc |
|---|---|---|---|---|
| **Projects** (`projects`) | Find, open, create, import, export or remove a project | The app starts here. "Projects" in the breadcrumb | Arrows on the list, Enter opens, typing in the search box filters | Nothing above it. Esc in the search box empties it |
| **Docs** and **Settings** of the home (`docs`, `settings`) | Guides and keys, as today | Menu of the home | Tab to the menu, Enter | Projects |
| **Project menu** (`project-menu`) | One entry per console, for this project | Open on a project card. The project name in the breadcrumb | Up and Down, Home and End, Enter. No wrap at the ends. A letter does nothing | Projects, on the card of this project |
| **Inspection** (`inspection`) | Run, triage and export | Menu entry "Inspection" | Enter on the menu entry | Project menu, on "Inspection" |
| **Earlier inspection** (`earlier-inspection`) | One saved inspection, read only, in the same table | Open on a row of the view Inspections | Enter on the row | The view Inspections, on that row |
| **Schedule** (`schedule`) | Schedule health, install and remove. Switched off by default | A button in the view Inspections | Tab to the button, Enter | The view Inspections, on the button |
| **Rules, Repository Workspace, Docs, Settings** of a project | As today. Their inside is not part of this plan | Menu entries | Enter on the entry | Project menu, on that entry |
| **Governed Development, Design Canvas** | Only when switched on | Menu entries | Enter on the entry | Project menu, on that entry |

Routines has no menu entry (#288). A project without a repository shows the entries that need one switched off, each with its reason, after #1180.

### 2.3 The Inspection, from top to bottom

| Area | Holds | Height at 1440 by 900 |
|---|---|---|
| Top bar | Back, `Projects / name / Inspection`, run status, usage | 40 |
| Strip | Four slots and the gear for the settings | 66 |
| Notice line | The most serious notice and "and N more". Not drawn when there is none | 30 |
| Button row | One button per view, each with its count | 40 |
| Filters of the view | State, chips, area, order, search, Export CSV | 30 to 90 |
| Table and details | The only part that scrolls. Details at the right from 1200 wide, below the table when it is narrower | the rest |
| Bottom bar | Keys, Commands, assistant, terminal | 32 |

**The strip**

| Slot | Before a run | During a run | With results |
|---|---|---|---|
| **Status** | "Not run yet" | "Running, 14 of 40 parts" and a bar | "Finished", the date and the files not read, or "Incomplete" |
| **Cost** | The estimate | Spent so far and the limit | What it cost |
| **Start** | "Inspect" and the "This run" line. "2 holds" when something is missing | "Running" | "Inspect again" |
| **Export** | "Nothing to export yet" | "After the run" | "Clear" or "11 held" |

A run that ended before every part ran is not a failed one: the person stopped it, its limit or an outage ended it or the app went away in the middle. After a restart the server can't tell these apart, so all of them read the same. **Status** says "Stopped, 14 of 40 parts", **Cost** what it cost, **Start** "Inspect again". The run chip goes.

**"Inspect again" starts over. "Run what remains" goes on with what is already paid for.** The notice of a stopped run carries that button. It opens **Status**, where the button that spends money stands with what it should cost. It needs the source on this computer, so a folder that is not linked holds it, with the reason. While that is so, the notice line shows "Link repo" first.

**Status, Cost and Start speak of the run. Export speaks of the results there are:** the latest inspection of the project that saved a report. A second run does not hide them, whether it is going, waits, was stopped or failed. **Export** then says of which inspection they are: "11 held" and under it "From the inspection of 21 Dec 2026". The table shows the same results until the second run has some of its own. "Nothing to export yet" and "After the run" stand there only when no inspection of the project has a report.

The latest inspection with a report is never the read only one. Opened from the list, it is the Inspection itself, so what holds the package can still be decided.

What "latest" means after a second run has saved only a part of its results is open, see the end of part 6.

### 2.4 Table views

One row of buttons. A press swaps the rows, the filters and the details. It never opens a second list. Each view keeps its search, filters, sort, scroll and selected row.

| View (`data-view`) | Rows | Filters above the table | Shown when |
|---|---|---|---|
| **Queue** (`queue`) | Findings, grouped by area, rule and cause, or flat | State: All, Unresolved, Confirmed, Ignored, False positive, Tech debt, Merged, Held. Chips: Escalated, Engine Check, Thrown out, Outliers, Possible duplicates, Possible false positives. Area, Order, search | Always |
| **Conventions** (`conventions`) | One row per convention the code follows | All, To decide, Adopted, Skipped. Search | Always |
| **No convention** (`no-convention`) | One row per rule without one clear way | All, To decide, Accepted, Left. Search | Always |
| **Not assessed** (`not-assessed`) | Rules that could not be checked, with the reason | Search, repository | Always |
| **Rule options** (`rule-options`) | Rules with more than one accepted way | All, To accept. Search | Always |
| **Patterns** (`patterns`) | One row per rule, one column per service | Search | More than one repository |
| **Rules** (`rules`) | The rules this inspection uses | Selected, Show all, Needs option, No findings. Repository, search | Always |
| **Repos** (`repos`) | One row per repository | Repos, Coverage notes, Files not read | Always |
| **Inspections** (`inspections`) | Every inspection of this project | Saved, Run activity. State, repository, search | Always |
| **Process gate** (`process-gate`) | Ignored and tech debt findings, and what happens to each | Search | A finished inspection |
| **CI rules** (`ci-rules`) | #1600 | Search | That part is switched on |
| **Remediation plan** (`remediation-plan`) | #1600 | Search | That part is switched on |
| **Architecture** (`architecture`) | #1677 | By path, by part | After #1677 |

- **Mouse:** press a button. **Keyboard:** `1` to `9` and `0` in the order of the row, or Left and Right on the row.
- **Too many for the width:** the last buttons move into "More", counts included. "More" lists only views, never actions.
- **Before a run** the views that need one say "Nothing yet. Run an inspection to fill this view." and their count is 0.
- **Esc** in a view follows 2.1: a reason prompt that is on the screen first, then up. The details are no layer of their own, so Tab and Shift+Tab lead from them back to the table.
- **A press on another button** hides an open reason prompt and keeps its text (decision 6).

### 2.5 Overlays

| Overlay (`data-overlay`) | What for | Mouse | Keyboard | Back and Esc |
|---|---|---|---|---|
| **New project**, **Import project** (home) | The two forms that fill the bottom of the home today | Buttons on the home | Enter | The button on the home |
| **Status** (`run-status`) | Progress, repositories, agent activity, checkpoint, Stop, what failed | Status slot | `Shift+1` or Enter on the slot | Status slot |
| **Cost** (`run-cost`) | Estimate, plan, actual cost, run figures | Cost slot | `Shift+2` or Enter on the slot | Cost slot |
| **Start** (`start`) | What holds the start, the "This run" line, the pre-flight and the button that spends money | Start slot | `Shift+3` or Enter on the slot | Start slot |
| **Client package** (`client-package`) | What still holds it, the text fields and the export | Export slot | `Shift+4` or Enter on the slot | Export slot |
| **Inspection settings** (`inspection-settings`) | The one settings component, this run and the review settings | Gear in the strip. "This run" and "Change" links. A refusal that names a setting | `S` from the table or Enter on the gear | What opened it |
| **All notices** (`notices`) | Every notice of the line, with its button | "and N more" | Tab to it, Enter | The notice line |
| **Command palette** (`palette`) | Go to any place, run any command | Commands in the bottom bar | Cmd+K or Ctrl+K | Where the keyboard was |
| **Rule detail and Rule Hub** (`rule-detail`) | One rule: text, sources, options, repositories, all its places | A rule name in any row | Enter on a rule row | That row |
| **Commit conventions** (`commit-conventions`) | Type the repository name and write | "Save N" in the view Conventions | Tab, Enter | The view |
| **Review time** (`review-time`) | The review statistics | Time in the filter line of Queue | Palette | Queue |
| **Stacked view** (`stacked-view`) | The places of one rule, one under the other | Stack | `B` | The row |
| **Code viewer** (`code-viewer`) | The whole file, with the decisions | Code | `O` | The row, or the card in the stacked view |
| **System map** | #1677 | "Show map" in Architecture | Tab, Enter | Architecture |
| **Help** | The text behind a "?" button | "?" | Tab, Enter | The "?" |

At most one overlay is open. The palette, the stacked view and the viewer can stand above one, as today. Opening an overlay from another one replaces it, and Back then returns to the first ("Change" in Client package, then Back).

`Shift+1` to `Shift+4` are new keys. No screen uses them today.

### 2.6 What a person sees, in one walk

1. Projects. Arrow down, Enter.
2. Project menu, focus on Inspection. Enter.
3. No repository yet: the view Repos with the step "Add a repository". After the first one: "Propose rules", then the view Rules.
4. Start slot. The pre-flight shows the figures. "Start inspection".
5. The Status slot counts. The table stays usable: rules, repositories and earlier inspections can be read. The menu and the other consoles too, and the chip in the top bar keeps counting.
6. The run ends. The view changes to Queue by itself only if the person did not pick another view since the start.
7. Triage. The Export slot counts down from "11 held" to "Clear".
8. Export slot, Client package, "Export product".
9. Esc, Esc, Esc: overlay, project menu, Projects.

---

## 3. Everything on the Inspection page today, and its new home

Taken from the code at `ab166bff0`. Paths are under `crates/ui/src/cockpit/`. "Off" marks a part that is switched off by default (`crates/api-types/src/features.rs`). It keeps its switch and moves with its neighbours.

**Homes in short:** *Top bar*, *Bottom bar*, *Notice line*, *Status*, *Cost*, *Start*, *Client package* and *Settings* are the places of part 2. A name in **bold** is a table view.

### 3.1 Head of the page

| Today | Code | New home |
|---|---|---|
| Title "Inspection" and the line "Choose rules, inspect, then review and export." | `scan/onboard.rs` | Breadcrumb. The line goes to the Help text of Start |
| Tabs: Projects, Inspection, Rules, Repository Workspace, Docs, Settings. Off: Governed Development, Routines, Design Canvas | `app.rs` | Project menu. Routines gets no entry |
| Usage meter with the split by model and the rate limit badge | `app.rs` | Top bar |
| "No repo linked" banner with **Link repo** and its Resolve window | `app.rs` | Notice line. The button opens **Repos** |
| New version banner, rule library age banner, each with its close button | `app.rs`, `freshness.rs` | Stay above every screen, as today |
| Switched-off notice when a screen is off | `app.rs` | Notice line of the screen that opens instead |
| Testing mode banner, server line with **Start again**, toasts, wrong build notice | `provider_safety.rs`, `server_line.rs`, `toast.rs`, `build_guard.rs` | Stay above every screen, as today |
| Assistant button and window (question, Send, New chat, model, what it sees, see more, Add to learnings, Go to the key) | `chat.rs` | Button in the bottom bar. The window opens above it |
| Terminal button and window (new terminal, tabs, close) | `terminal.rs` | Button in the bottom bar. The window opens above it |
| Notice "a draft waits" | `scan/onboard.rs` (`DraftWaits`) | Notice line |
| Lines for inspections of other projects, each with **Stop inspection** | `scan/running_inspection.rs` | Top bar chip for this project. Status lists the others, each with Stop |
| "Camerata is starting the inspection…" | same | Status |
| Switch **Guided inspection**. Off | `walkthrough.rs` | Project menu and palette |
| Walkthrough popup: Exit, Back, Next, its 12 steps and the offer on the home with Guide me and No thanks. Off | `walkthrough.rs` | Unchanged. Each step names the place it points at and opens it first |
| Button **Schedule health** with status, Check again, Install, Remove (and its question), Show, Copy, Cancel and Close. Off | `scan/onboard.rs`, `schedule.rs`, `schedule/scheduler_entry.rs` | Screen Schedule, opened from **Inspections** |

### 3.2 Inspection settings

| Today | Code | New home |
|---|---|---|
| Finder and models: a choice per model and effort, "show unused" button | `inspection_settings.rs` | Settings |
| Where it runs: a choice per backend, conflict lines | same | Settings |
| Engagement: **Client name**, engagement type | same | Settings. Client package shows the name with "Change" |
| Excluded by agreement: list, **Save list**, **Reload**, notes on lines that match nothing | `scan_exclusions.rs` | Settings |
| Each run: the limit lines | `inspection_settings.rs` | Settings |
| "Locked while an inspection runs", saved and error lines | same | Settings, at the same field |
| **Checks to run**, **Run mode**, **Full inspection** ("Inspect every file"), **Spend limit (USD)** | `scan/inspection_run.rs` | Settings, section "This run". Start shows them as one line with a link |
| **Deep security review (opt-in)**. Off | same | Settings, section "This run" |
| Help buttons "?" beside each of these | same, `help.rs` | Beside the same control |
| Hint "The Inspection settings are at the top of this screen." | `review_shell.rs` | Gone, with the lane |

### 3.3 Path, repositories and rules

| Today | Code | New home |
|---|---|---|
| Choice **Brownfield** or **Greenfield**. Off | `scan/onboard.rs` | New project overlay, with #1180. Until then above **Repos** |
| Greenfield: New repo name, Local directory, **Choose parent folder…**, Starter ruleset, **Scaffold repo**, result. Off | same | New project overlay, with #1180. Until then above **Repos** |
| Note on writing rules to GitHub. Off | same | **Rules**, beside the button it explains |
| Numbered steps before the first inspection | same | One line above **Repos** and **Rules**: "Step 1 of 3" |
| Repository chips with ✕ | same | **Repos**: one row each. Remove is in the details |
| **Browse for a local repo folder…**, with Use NAME instead, Change for all, Cancel and the refusal texts | `scan/repo_picker.rs` | **Repos**, button "Add a folder" above the table. The questions show in the details |
| GitHub address field, **Clone from GitHub**, progress, error, **Go to the GitHub Token**, **Use this folder**, **Choose another folder…** | `scan/repo_address.rs` | **Repos**, field above the table. Progress and offers in the details |
| Branch note and **Fetch the source again** | `scan/onboard.rs` | **Repos**, details of the repository. A block also shows in the notice line |
| "Inspection not run" banner | same | Status slot |
| **Propose rules**, its progress, the note on a partial result, the failure with **Retry** | `scan/onboard.rs`, `scan/propose.rs` | **Rules**, button above the table. A failure shows in the notice line |
| Detected stacks, "AI app" mark and "Found in" | `scan/detected_stacks.rs` | **Repos**, columns and details |
| "1. Choose rules" and its text | `scan/scan_results.rs` | **Rules** |
| Choice **Repo ruleset** | same | **Rules**, repository filter |
| Rules table: tick per rule, "Needs option", search, column filters, column "Checked by" with its key, **Export CSV**, page buttons | same | **Rules** |
| Row opens the rule: text, sources, options, "Applies to repos" | same | Rule detail |
| Custom rules: **+ Custom rule (this repo)**, **+ Global custom rule**, Edit, Delete, editor with Save and Cancel | same | **Rules**, buttons above the table. The editor is in the details |
| Rules that contradict each other: "Use X in every repository" | `scan/rule_draft.rs` | **Rules**, details of the first rule. Notice line names the count |
| "Draft saved" and "Draft not saved" | same | Bottom bar, left end. A failure shows in the notice line |
| **Start over** and its confirm | same | Start, at the bottom |
| **Complete onboarding** and its confirm | same | **Rules**, right end above the table |
| Add rules to the repositories, the overwrite question and **Open governance PR**. Off | `scan/start_panel.rs` | **Rules**, right end above the table |

### 3.4 Start, cost and the run

| Today | Code | New home |
|---|---|---|
| Missing source line | `scan/start_panel.rs` | Start, as a hold with a link to **Repos** |
| Files over the read limit, **Exclude by agreement**, **Remove pattern**, fold "Files not read" | same | **Repos**, filter "Files not read". Start shows one line with a link |
| **Inspect code against selected rules** | same | Start |
| Estimate: figure, model, stages, notes and "?" | `scan/inspection_run.rs`, `scan/cost_panel.rs` | Cost. The figure is in the slot |
| Pre-flight: figures per repository, warnings, "The plan as the command line prints it", **Start inspection**, **Back** | `scan/preflight_panel.rs` | Start. Back returns to the first part of the overlay |
| Pre-flight refusals: missing key with **Go to the KEY**, rule library with **Show rule file** | same | Start |
| Actual cost, also per repository | `scan/cost_panel.rs` | Cost |
| Progress bar, repositories, "Camerata is inspecting your code…", detail lines | `scan/scan_results.rs`, `scan/banners_panels.rs` | Status. The bar is in the slot |
| **■ Stop inspection** | `scan/running_inspection.rs` | Status, and on the slot itself while a run is going |
| "The provider asks to wait" and "No answer for N minutes" with **Stop** | same | Notice line and Status |
| Progress of the checks that need no model | `scan/banners_panels.rs` | Status |
| Spend checkpoint: **Approve and continue**, **Stop here**, **Confirm and resume**, **Back** | `scan/cost_panel.rs` | Notice line with "Decide", which opens Status at the checkpoint |
| Failed inspection with its reason, **Show rule file** and **Reinstall tool** | `scan/banners_panels.rs`, `scan/reinstall_button.rs` | Notice line, whole text in Status |
| Agent activity: one tab per agent, prompt and output | `../agent_activity.rs` | Status during a run. **Inspections**, filter "Run activity", at any time |
| Run figures: Summary, Stages, Agent roles, Models, Batches, **Copy** | `scan/run_figures_panel.rs` | Cost |
| Changed rules bar: **Re-run inspection for N changed rules** | `scan/rescan.rs` | **Rule options**, above the table |

### 3.5 Results: notices and counts

| Today | Code | New home |
|---|---|---|
| Saved review cannot be read. Decisions not read, with **Retry**. Decisions not sent. Save gave way to a newer one. Save errors | `scan/decision_desk.rs`, `scan/scan_results.rs` | Notice line |
| Message of the inspection, compliance warnings | `scan/scan_results.rs` | Notice line. All of it in Status |
| Review by AI did not run, incomplete parts with their reasons, **Copy as JSON**, **Run what remains**, spend limit, **Start: run only these parts**, **Make a diagnostic bundle** | `scan/banners_panels.rs` | Notice line with "Show what is missing", which opens Status |
| Rows with a kind that does not fit | same | Notice line. The button filters **Queue** |
| Rows with no kind ("N unspecified") | `scan/scan_results.rs` | Red mark on the button Queue |
| Counts: repositories, findings, high severity, enforced, preview, suppressed, files, left out as noise, checks by tools | same | Status, section "Counts" |
| Fold **Scan coverage** with groups and **Reinstall tool** | `scan/coverage_groups.rs` | **Repos**, filter "Coverage notes" |
| Text above the queue | `scan/banners_panels.rs` | Help text "?" beside the button row |
| Buttons **Queue**, **Conventions**, **No convention**, **Not assessed** | `scan/scan_results.rs` | Button row |
| Button **Patterns across services** | same | Button row, **Patterns** |
| Button **Review** (`#review-open`) | same | Gone. The id moves to the button Queue |

### 3.6 Queue: the old table

| Today | Code | New home |
|---|---|---|
| Tabs Unresolved, Confirmed, Ignored, Tech debt, False positive, Merged with counts | `scan/scan_results.rs` | **Queue**, state filters |
| Tab **Rule options (N)** | `scan/rule_options.rs` | Button row, **Rule options** |
| Counts per repository | `scan/scan_results.rs` | **Queue**, repository filter with counts |
| Progress line with the time left | `scan/queue_table.rs` | **Queue**, right end of the state filters |
| Review timer, **Pause** and **Resume** | `review.rs` | **Queue**, right end of the state filters |
| **Review time** with the statistics, the advice on rewriting, **Save stats JSON** and **Close** | `review.rs` | Overlay Review time |
| Choice of the order (4 presets) and **Default order** | `scan/queue_table.rs` | **Queue**, Order: "Area first" and "Flat". A click on a column sorts |
| Ticks, **Confirm →**, **Ignore with reason →**, **Save as tech debt**, **Mark false positive →**, **Move to Unresolved**, **Move to Tech debt**, **Move to Ignored with reason →**, **Mark: resolve later**, **Mark: resolve now** | `scan/findings_table.rs` | **Queue**, bar over the bottom of the table while a row is ticked. Critical, high and unsure rows keep the owner's rule of 2026-12-21 |
| **Export CSV** | same | Every view, right end of the filters |
| **Commands** | same | Bottom bar |
| Column sort, column filters, column "Held", column widths, **Reset widths** | same, `table.rs` | Every view |
| Rule heading: rule name, **Review stacked**, **Confirm all N**, **False positive all N**, option menu | `scan/queue_table.rs`, `scan/rule_options.rs` | **Queue**, details of the group |
| Place cells, "newer inspection" lines, held lines | `scan/findings_table.rs` | **Queue**, same cells |
| **Export product** beside the table | same | Export slot |
| Details: **Code**, **Stack**, **Full detail**, **Undo**, the five decisions, the reason with **Commit →** and **Cancel** | same | **Queue**, details |
| Window with one finding: code, "Show full block", **Open in viewer**, recommended fix, related standards, a jump | `scan/repo_health.rs`, `scan/queue_table.rs`, `framework_refs.rs` | **Queue**, details. The window goes |
| Notes under a code block: source deleted with **Open Workspace**, newer source, commit not available, file not found | `scan/repo_health.rs` | **Queue**, details. The button opens Repository Workspace |
| **Ask** on each row | `ask.rs` | **Queue**, same cell. The assistant opens on that finding |
| **Process ignored + tech-debt buckets** with its hold and result | `scan/queue_table.rs` | **Process gate**, button above the table |
| Rule options: **Why?**, choice of the option, **Accept alternatives** | `scan/rule_options.rs` | **Rule options** |

### 3.7 Review: the one table and its lanes

| Today | Code | New home |
|---|---|---|
| Lane tabs **Tree**, **Escalations**, **Engine Check**, **Flat view**, **Settings** | `review_shell.rs` | Gone (#1592). Chips, Order "Flat" and Settings |
| Count line: undecided, confirmed, ignored, false positive, tech debt, merged, Tasks, **Held N** | same | **Queue**, state filters. "Held" is one of them. The Tasks text is in Client package |
| Timer button of the tree | same | **Queue**, right end of the state filters |
| Read only line with **Open latest** | same | Notice line |
| **Back to** after a jump | same, `tree.rs` | Notice line, left end |
| Loading text, **Retry**, empty text | `tree.rs`, `tree/review_table.rs` | In the table |
| State tabs All to Held | `tree/review_table.rs` | **Queue**, state filters |
| **All areas** and one button per area with its open count | same | **Queue**, Area choice with counts |
| Chips **Escalated**, **Outliers**, **Possible duplicates**, **Possible false positives** | same | **Queue**, chips |
| Search "Search rule, file or text" | same | **Queue** |
| **Order**: Area first or Flat | same | **Queue** |
| "N of N rows shown", "N places are not read yet" with **Read them**, progress of the reading, its error with **Retry** | same | **Queue**, right end of the filters |
| **Clear filters** | same | **Queue**, when nothing matches and beside the search |
| **Show the flat list** and its text | `tree/table_extras.rs` | Order "Flat" |
| Group rows with counts, "Show next N of N remaining" | `tree.rs`, `tree/review_table.rs` | **Queue** |
| Group details: path, summary with **Edit**, why it matters for the business and technically with **Edit**, outliers, **Confirm all**, **Ignore all**, **False positive all**, **Tech debt all**, counts | `tree.rs` | **Queue**, details of the group |
| **Apply to them too**, **Keep their own**, **Undo**, **Close** | same | **Queue**, details |
| Forms: edit the summary, why it was wrong, reason, **Commit →**, **Cancel** | same | **Queue**, details |
| Place details: heading, marks, **Code**, **Stack**, position "22 of 22" | `site_detail.rs` | **Queue**, details |
| Fields with **edit**: headline, severity, detail, fix, fix type, why it matters, rule, kind, category, rule group | same | **Queue**, details |
| **Also matches** with ticks and **Decide alone** | same | **Queue**, details |
| Possible duplicate: **Go to it**, **merge into** | same | **Queue**, details |
| Merged and carried rows: **Go to carrier** | same | **Queue**, details |
| **record acknowledgement** (who, note) | same | **Queue**, details |
| "Include this outlier in the next batch decision" | same | **Queue**, details and the tick in the row |
| Decisions **Confirmed**, **Ignored**, **Tech debt**, **False positive**, **Merge into**, **Add finding** | same | **Queue**, details |
| Merge form, move to a rule group with a new name, add form (Repo, File, **Choose file**, Line, **Load code**, Rule, Kind, Severity, Headline, Detail, Fix, reason) | same | **Queue**, details |
| Thrown out rows: **Put it back**, **Confirm thrown out** | same, `engine_check.rs` | **Queue**, chip "Thrown out", details |
| Stale edits and "decision is older than the text" | `site_detail.rs` | **Queue**, details |
| Stored reasons, "accept with reason" for a client acknowledgement | `review_findings.rs` | **Queue**, details |

### 3.8 Escalations, Engine Check and review settings

| Today | Code | New home |
|---|---|---|
| Budget line with **Change** | `queue.rs` | **Queue**, line under the filters while the chip Escalated is on. "Change" opens Settings |
| Needed me count, tick "Needed me: I needed to see this row" | same | Same line. The tick is in the details |
| **Possible false positives first**, **Possible duplicates together** | same | Chips of the same name |
| **Dismiss** | same | **Queue**, details |
| **Show N more**, **Show below the line**, **Hide the candidates** | same | Same line. The table loads rows as it scrolls |
| Reason ticks "this rule" and "whole" group | same | **Queue**, details |
| **Open in the tree**, **Go to the node** | same | Not needed. The row is in the table already. "Show in its group" sets the order to Area first |
| Engine Check: sample line, rates, **Prev**, **Next**, **Yes (Y)**, **No (N)** | `engine_check.rs` | **Queue**, chip "Engine Check". Up and Down move, the two answers are in the details |
| "As the client would see it", "What the engine did" | same | Details |
| "What was wrong?" with eight answers and the correction form (severity, merge into, rule group, field, summary, reason, **Commit the correction →**, **Leave uncorrected**) | same | Details |
| **Engine Check report (operator only)** | same | **Queue**, right end of the filters while the chip is on |
| "Engine Check is off" with **Open Settings** | same | Text of the empty table |
| Escalation formula: Rate per 1,000 lines, Floor, May exceed the budget with its reasons, **Apply** | `review_settings.rs` | Settings, section "Review" |
| Engine Check: Sample size per run | same | Settings, section "Review" |

### 3.9 Conventions, no convention, not assessed, patterns

| Today | Code | New home |
|---|---|---|
| Conventions: **Show all**, rule link, **Open** and "Opened", **Adopt**, **Skip**, **Review the N exceptions in the Queue** | `scan/banners_panels.rs` | **Conventions**. The exceptions open **Queue** filtered to the rule |
| Bar "Save N to this project's rules…" or "Write N into…", **Review the N not opened** | same | **Conventions**, right end of the filters |
| Commit window: type the name, **Write**, **Cancel** | same | Overlay Commit conventions |
| No convention: choose an option, "Accept: X (N sites)", **Leave**, **Withdraw** | same, `scan/queue_table.rs` | **No convention**, details |
| Not assessed: rule and reason | `scan/banners_panels.rs` | **Not assessed** |
| Patterns: table and themes | same | **Patterns**. The themes are in the details |

### 3.10 Windows over the page

| Today | Code | New home |
|---|---|---|
| Rule detail and **Rule Hub** with its places and viewer | `scan/scan_results.rs`, `scan/queue_table.rs` | Rule detail |
| Stacked view: page buttons, timer, **Confirm checked**, **Tech debt**, **Ignore with reason**, **False positive with reason**, **Code**, **Undo**, **Close** | `stack/view.rs`, `stack/cards.rs` | Unchanged, opens over the table |
| Code viewer: Find, "Where is this symbol used?", Go to line, decisions, reason, timer, **Undo**, ✕ | `viewer/code_viewer.rs` | Unchanged, opens over the table |
| Command palette | `palette.rs` | Unchanged, plus "Go to" lines for every place |
| Help windows | `help.rs` | Unchanged |

### 3.11 Export and what follows

| Today | Code | New home |
|---|---|---|
| Heading and "?" | `scan/exports.rs` | Client package |
| **Project title**, **Prepared by**, **Executive summary override**, **Client name** | same | Client package. The client name with "Change" |
| Export button | same | Client package |
| Line for an incomplete inspection | `export_gate.rs` | Client package, first line |
| What blocks the export with **Show them** and **Open Review** | same | Client package, one button per reason. It closes the overlay and filters **Queue** |
| **Held work by Fix** with its folds, their buttons and **Open Fix** | same | Client package shows the count and a link. The list is **Queue** with the state Held |
| **Check this inspection for key values** | `scan/key_value_check.rs` | Client package |
| **Reinstall tool** after a refusal | `scan/reinstall_button.rs` | Client package |
| **Download triage log** and its text (operator only) | `scan/exports.rs`, `scan/export_dialog_triage_log_box.rs` | Client package, last section "For you, not for the client" |
| Deep security review: text, **Export deep report (Markdown)**, window with **Save to file**. Off | `scan/exports.rs` | Client package, section of its own |
| Remediation plan: **Include tech debt**, **Plan remediation work**, table, create the units. Off | `remediation.rs` | **Remediation plan** |
| CI rules, shown twice. Off | `uow/ci_rules.rs`, `scan/scan_results.rs` | **CI rules**, once |

### 3.12 Saved inspections

| Today | Code | New home |
|---|---|---|
| Newest unfinished inspection: heading, summary, **Run what remains**, spend limit, **Start: run only these parts** | `saved_inspections.rs` | **Inspections**, details of its row. A notice line names it when the project opens |
| **Start again on this build** with its spend limit | same | **Inspections**, details |
| Runs of Claude Code with their files, **Delete source** and its confirm | same | **Inspections**, details |
| Runs that can be imported with **Import into a project**, note on runs that live elsewhere | same, `outside_runs.rs` | **Inspections**, filter "Can be imported" |
| The list "Runs outside every project" is not on this page. It stands on the Projects home | `projects_home.rs`, `outside_runs.rs` | Stays on the Projects home, under the projects |
| List: count, search, state, repository, **Clear**, **Previous**, **Next**, **Open**, **Retry** | `inspection_history.rs` | **Inspections** |
| An opened one: **Back to saved inspections**, title, "Latest inspection" | `inspection_history/opened.rs` | Screen Earlier inspection. Back is in the top bar |

### 3.13 Shortcuts

From `docs/USER_GUIDE.md` section 19 and the key handlers (`crates/ui-core/src/tree/keys.rs`, `queue.rs`, `engine_check.rs`, `viewer.rs`, `stack.rs`, `palette.rs` and `crates/ui/src/cockpit/`).

| Key today | Where | After the rework |
|---|---|---|
| `1` to `5` | Lanes | Views, `1` to `9` and `0`, in the order of the row |
| Cmd+K, Ctrl+K | Results | Everywhere |
| Up, Down, Enter, Esc, Tab, Shift+Tab | Palette | Same |
| Up, Down | Queue, tree, escalations, Engine Check, flat details | Same in every view |
| Right, Left | Tree | Same, on group rows |
| Shift+Left | Tree, close all | Same |
| Enter | Tree: into the places. Escalations: open in the tree | Open the group or go to the details |
| `C` `I` `F` `T` | Place, group, escalation, flat details, viewer, stacked view | Same. A group always asks for a reason |
| Space | Tick an outlier. Viewer: page. Stacked view: tick | Same |
| `E`, then `H` `D` `X` `T` `S` `R` `K` `G` `B` `U` | Edit a field of a place. On a group `E` edits the summary | Same |
| `M` | Merge, in the tree and in Engine Check | Same |
| `A` | Add a finding | Same |
| `U` | Move to a rule group | Same |
| `O`, `B` | Code viewer, stacked view | Same |
| `G` | Old queue: to the heading. Escalations and Engine Check: to the group | To the group of the row, in every order |
| `N` | Escalations: Needed me. Engine Check: No | Same, each only while its chip is on |
| `S` | Escalations: Settings | Settings at "Review", from every row |
| Shift+Down | Escalations: more rows | Not needed, rows load as the table scrolls |
| `Y` | Engine Check: Yes | Same, while the chip is on |
| `1` to `8` | "What was wrong?" | Same while that question is open. The views do not listen then |
| Enter, Esc | Reason prompt, correction form, number field in the settings | Same |
| `]` `[` `}` `{` `,` `.` `J` `K` `G` `/` `S` `Y` `H` `?` Backspace, Alt+Left, Page Up, Page Down, Home, End, Esc | Code viewer | Same, inside the viewer |
| `J` `K` `<` `>` Space, Enter, Esc | Stacked view | Same |
| Enter, Shift+Enter | Assistant | Same |
| Esc | Walkthrough | Same |
| Cmd+C, X, V, A, Z | Text fields | Same |
| | New | Shift+1 to Shift+4 for the slots. Home and End in menus. Esc from a console and from the project menu (decision 4) |

**Palette lines today**, all kept: the decisions, Next finding, Previous finding, open the viewer, stacked view, full detail, Rule Hub, Undo, the order choices, timer, review time, Start walkthrough, Export CSV, first escalated row that needs a decision, table order, "Go to" each lane. The lane lines become one "Go to" line for each view, overlay and console.

---

## 4. The stories, in build order

**Rules for all.** One pull request each, about 400 changed lines without tests. Tests first and red first. No test is weakened, deleted or ignored. No theme branch. `docs/NAVIGATION_MAP.md`, `docs/USER_GUIDE.md` and `docs/TECHNICAL.md` change in the same pull request. Click-throughs reach a place only through `crates/ui/tests/clickthrough/support.rs`.

**Before any screen story:** the first version is out, the one table has had "a test round of its own on a finished inspection" (#1771) and the merge gate runs unattended (Q10).

**Not in this list, because their stories stand:** #1624, #1592, #1595 and #1596 (being built now), then #1584, #1585, #1594, #1598, #1599, #1600, #1677 and #1593. They fill the views. Three of them need a small new text: #1595 (two filters instead of "Standards"), #1597 (split into D2 to D6 below) and #1600 (its two lists are plain buttons, not a group).

**Clash** says whether the story touches files the table work touches: `cockpit/tree*`, `scan/exports.rs`, `export_gate.rs`, `app.rs`, `projects_home.rs`. Files at the page root (`scan/scan_results.rs`, `scan/onboard.rs`) are named too, because the table work edits them.

### What the one table needs

From the independent review of group A, which tried the navigation together with the branch of the one table (`feat/one-singular-table` at `2425144f4`). That table was not finished then, so read it again before the first screen story. Each line names the story that carries it.

| What changed with the table | Where to adapt | Story |
|---|---|---|
| The sixth button is "Patterns across services", not "Patterns". Views have slugs of their own | The map and part 2.4. `inspection_views.rs` stays the only list of views | D6 |
| Held is a filter of its own, not a status. New: "Below the line", severity, kind and the order "Critical first". There is no filter "Thrown out" | Parts 2.4, 3.6 and 3.7 | D6 |
| Review settings open in a panel above the table (gear or `S`) that takes Esc itself | `cockpit/review_shell.rs`, as the overlay `inspection-settings` | D1 |
| New window for words that sound like a certificate. The Rule Hub, Review time, the help windows and the code viewer's box for a symbol had no name in the Esc ladder either | Each of them reports itself as `Layer::Window` in `console_nav/esc.rs`, or Esc leaves the page under it | C3 |
| The page owns the writes (`cockpit/tree/writes.rs`). A decision on its way survives Esc. The Undo bar, the open prompt, the filters and the scroll (`KeptTable` in `cockpit/one_table.rs`) do not | Lift `KeptTable` above the page **before** C3 turns on Esc to the menu | B4, before C3 |
| The export gate also holds split rules and group decisions with missing records (`ExportGateView`). An export also waits for writes on their way (`WritesOut` in `cockpit/tree/writes.rs`) | `held` in `inspection_strip.rs`: work it out from `ExportGateView` in one function, or "Clear" can show while the export is refused | D4 |

When the branches meet there are conflicts in two files. The second look tried it with `feat/one-singular-table` at `3d66c2bf9`, which contains `feat/audit-report-export`. In `ui-core/src/lib.rs` there are two places now: keep both lines at each (`project_menu` and `project_inspection` at one of them). In the Inspection table of `docs/NAVIGATION_MAP.md` keep the rows of the navigation and drop "Review findings" and "Project quick settings".

### Group A: pure logic, no screen touched

A1 to A4 live in `crates/ui-core` with no Dioxus. A5 also touches `crates/server` and waits for `feat/audit-report-export`. The others clash with nothing. A1 and A2 rest on the decisions in part 5.

**A1. The model knows the new places** · pure `ui-core` · clash: none
- *The owner sees:* nothing in the app. The map shows the new picture.
- *Files:* `ui-core/src/console_nav/inspection.rs`, `ui-core/src/console_nav.rs` (an overlay opened from another one returns to it), their tests, `docs/NAVIGATION_MAP.md`, `docs/TECHNICAL.md`.
- *What:* screens Inspection, Earlier inspection, Schedule. Overlays Status, Cost, Start, Client package, Inspection settings, Notices. Three of the four old screens and Project quick settings go. Saved inspections stays until #1599, because the page of today already carries `data-screen="saved-inspections"`. No screen uses the enum yet, so nothing else changes.
- *Tests:* `the_places_match_the_map`, `every_slug_is_unique_and_kebab_case`, `an_overlay_from_an_overlay_returns_to_the_first`, `back_from_an_earlier_inspection_returns_to_its_row`.
- *Depends on:* decisions 1 and 3. *Replaces:* the place list of #1510 and what #1512, #1517, #1518 and #1521 added to it.

**A2. The levels above a console** · pure `ui-core` · clash: none
- *The owner sees:* nothing.
- *Files:* new `ui-core/src/app_nav.rs` and its tests, `ui-core/src/console_nav/esc.rs`, `ui-core/src/lib.rs`.
- *What:* where the person is (Projects, menu, console), one step up, the breadcrumb `Projects / name / console`, the focus to return to, and what to reopen after a crash and after Exit. The Esc ladder gets its last two steps.
- *Tests:* `esc_goes_up_one_level_at_a_time`, `esc_on_projects_does_nothing`, `the_breadcrumb_has_every_level`, `coming_back_focuses_the_entry_that_opened_it`, `after_exit_projects_opens`, `after_a_crash_the_place_opens`.
- *Depends on:* A1 and decision 4. *Replaces:* a part of #1253 (C5) and of Q8.
- *Decision 6:* only a prompt on the screen is a layer (`Layer::prompt`), and no step asks. *Tests:* `a_hidden_prompt_never_eats_an_esc_and_is_never_thrown_away`, `a_prompt_under_an_overlay_closes_only_when_it_is_on_the_screen`.

**A3. The entries of the project menu** · pure `ui-core` · clash: none
- *The owner sees:* nothing.
- *Files:* new `ui-core/src/project_menu.rs` and its tests. It uses `console_nav/menu.rs`.
- *What:* the entries in order, from the switched-on parts, with a reason when one is off for this project.
- *Tests:* `the_default_menu_has_five_consoles_and_back`, `a_switched_off_part_is_not_listed`, `routines_is_never_listed`, `a_project_without_a_repository_says_why`.
- *Depends on:* nothing. *Replaces:* C2 and the order part of C4 in #1253.
- *Decision 5:* a folder that is not linked closes only an Inspection with nothing in it. *Tests:* `a_project_with_an_inspection_or_a_run_keeps_the_inspection_open`, `after_a_crash_the_inspection_opens_although_a_folder_is_not_linked`.

**A4. What the strip and the notice line say** · pure `ui-core` · clash: none
- *The owner sees:* nothing.
- *Files:* new `ui-core/src/inspection_strip.rs` and its tests.
- *What:* the text of the four slots, the holds before a start, the run chip and the order of the notices, all from plain facts handed in.
- *Tests:* `each_slot_in_each_state`, `a_paused_run_beats_every_other_notice`, `two_notices_become_one_and_a_count`, `the_chip_says_the_same_as_the_status_slot`, `the_text_never_says_scan`.
- *Depends on:* nothing. *Replaces:* the texts of #1514 and of "What to build" 2 and 3 in #1597.
- *Decisions 5 and 7:* `a_folder_that_is_not_linked_holds_only_the_start`, `a_finished_run_names_the_files_it_did_not_read`.
- *After the second look:* Export has a fact of its own (`Results`). *Test:* `a_second_run_never_hides_the_results_there_are`.
- *After the second look:* `Run::from_server` is the one way from the server's state to the strip, and `Run::word` the one word for it. *Tests:* `every_state_of_the_server_becomes_one_run`, `the_list_and_the_strip_say_the_same_word`, `a_stopped_run_offers_to_run_what_remains`, `what_remains_is_held_only_by_what_it_needs`.

**A5. The files not read are counted in full** · `ui-core` and `server` · clash: `run_figures.rs`, with `feat/audit-report-export`
- *The owner sees:* the Run figures count every file the engine left out. The number grows for a project with images or packaged builds.
- *Files:* `ui-core/src/run_figures.rs` and its tests, new `crates/server/src/scan_ledger/app_counts_tests.rs`, `scan_ledger.rs` (the test file, and what older inspections need, see below).
- *What is wrong today:* the app's copy of `SkippedTotals` lacks seven of the engine's 17 reasons, so its sum is too low. They are `smart_contract`, `unrecognized_type`, `binary_file`, `compiled_build`, `symlink`, `submodule` and `name_not_text`.
- *One public function:* `files_not_read(&ReportFigures)`, used by the strip and by the Run figures. It answers `FilesNotRead` with two numbers kept apart: `not_code` (images, fonts and the like) and `other`. It is `None` when the run did not record them. No other place adds them up.
- *Open, the owner decides:* whether the small line counts images and fonts. Only one method knows the answer, `FilesNotRead::in_the_small_line()`. With yes it is both numbers together. With no it is `other`. Both ways **Status** names the two groups: "300 images and other files that are not code, 12 others".
- *What the engine can tell apart:* it counts images and fonts in one number with audio, video, archives, office documents and data files (`binary_file`). So `not_code` is that whole group. Images alone would need a new count in the engine and would be unknown for every inspection saved before.
- *Coverage in the Run figures* leaves `not_code` out, and "Files in scope" with it. 100 files read and 300 images read 100%, not 25%. Packaged builds and types not recognized stay in, because they can be code. That branch also counts files that were read but not reviewed in full by the AI (`NotReviewed`). They are no part of the files not read, and Coverage goes on taking them off.
- *Tests in `server`,* where the engine and the app's copy are both in reach: `the_app_counts_every_reason_the_engine_counts` goes over every `SkipReason` by a `match` without a catch-all, so a new reason does not compile until it is counted. A pattern that removed nothing (`ExcludedNeverRead`) is no file and counts 0.
- *Tests in `ui-core`:* `images_and_the_like_are_kept_apart`, `coverage_leaves_out_files_that_are_not_code`, `the_small_line_can_count_them_or_not`, `a_run_that_did_not_record_them_says_so`.
- *Older inspections:* one saved before the engine counted these files reads as 0, because the server fills in zeros for missing fields. It has to read as not recorded, so `scan_ledger.rs` must keep "missing" apart from 0. *Test in `server`:* `an_inspection_from_before_the_count_is_not_recorded_and_never_0`.
- *Depends on:* `feat/audit-report-export` having landed, because it changes the Coverage lines of the same file. It comes before D2.

### Group B: ground work, no visible change

**B1. Click-throughs, step two** · tests only · clash: with the click-throughs of the table, so after #1592
- *The owner sees:* nothing.
- *Files:* `crates/ui/tests/clickthrough/support.rs`, `inspection_places.rs`, `scripts/check-clickthrough-nav-seam.sh`.
- *What:* `InspectionPlace` gets the views and overlays of part 2, and the last tests with selectors of their own move to the helpers.
- *Tests:* `every_place_of_the_inspection_opens_through_the_one_helper` stays, its list grows. The guard script gets the new names.
- *Depends on:* #1592, #1595, #1596. *Replaces:* the rest of #1509.

**B2. The run lives above the page** · clash: `scan/scan_results.rs`, `app.rs`
- *The owner sees:* nothing. A run goes on while they are in the menu.
- *Files:* `scan/audit_jobs.rs`, `scan/scan_results.rs`, `app.rs`, a new `scan/run_session.rs`.
- *Tests:* as in #1513, plus `a_run_goes_on_in_the_project_menu`. `clickthrough_live_scan_view.rs` and `client_run_hold.rs` stay green.
- *Depends on:* the table round. *Replaces:* #1513, without its wait for #1512.

**B3. Decisions live above the page** · clash: `scan/scan_results.rs`, `scan/exports.rs`, `export_gate.rs`
- *The owner sees:* nothing.
- *What:* as #1515. The reason is new: not two screens, but the overlay Client package and the way to the project menu.
- *Files:* `scan/decision_desk.rs`, `scan/scan_results.rs`, `scan/exports.rs`, `export_gate.rs`.
- *Tests:* as in #1515, plus `the_export_slot_and_the_table_agree_after_the_menu`.
- *Depends on:* B2. *Replaces:* #1515.

**B4. The table keeps its place** · clash: `tree/review_table.rs`, `tree.rs`
- *The owner sees:* after a trip to the menu the same rows, filters, scroll and selected row.
- *Files:* `tree/review_table.rs`, `tree.rs`, `cockpit/one_table.rs`, `cockpit/viewer/host.rs`, `cockpit/stack/host.rs`, the view host of #1624.
- *Tests:* as in #1516, once per view, with 30,000 rows for Queue. New click-through `review_state_kept.rs`.
- *Depends on:* B3 and #1624. *Replaces:* #1516.
- *From the one table:* `KeptTable` goes above the page, with the Undo bar, the open prompt, the filters and the scroll.
- *Decision 6:* one kept table for each project and inspection, above the page. Esc in a prompt keeps its text. *Tests:* `half_a_reason_is_there_after_the_page_was_left`, `another_inspection_or_project_does_not_replace_half_a_reason`, `a_prompt_closed_by_esc_opens_again_with_its_text`, `cancel_or_a_stored_decision_ends_the_text`.
- *Three prompts, one place for the text.* A reason is typed in the table (`TreePrompt` in `tree.rs`), in the code viewer (`prompt_reason` in `viewer/host.rs`) and in the stacked view (`reason` in `stack/host.rs`). The last two live in their window today, and Cancel and Esc empty them alike. All three keep their text above the page, by project, place and kind of decision. *Tests:* `esc_in_the_code_viewers_prompt_keeps_its_text`, `esc_in_the_stacked_views_prompt_keeps_its_text`.
- *Kept text goes before a filled-in reason.* The viewer and the stacked view open their field with the reason a finding already has. Half a reason typed since then wins. *Test:* `kept_text_wins_over_the_reason_filled_in`.
- *A new inspection:* the text follows its place, as decisions do. It is there when the same place is opened in the new inspection. If the place is gone, the old inspection shows the text to copy, because it is read only by then. *Tests:* `half_a_reason_follows_its_place_into_a_new_inspection`, `a_reason_whose_place_is_gone_can_be_copied_from_the_old_inspection`.
- *Several places at once:* in the stacked view one reason can stand for several ticked places, and in the table for a group. Its text comes back only for the same set of places, never for one of them or for a larger set. *Test:* `a_reason_for_several_places_comes_back_only_for_the_same_set`.

### Group C: the outer levels

**C1. Search and count on the Projects home** · clash: `projects_home.rs`
- Exactly #1252, with its eight tests. *Replaces:* nothing, it is #1252.
- *Depends on:* the first version being out.

**C2. The project menu and the top bar** · clash: `app.rs`
- *The owner sees:* Open leads to a menu. Every console has the breadcrumb, Back and the usage meter on top.
- *Files:* `app.rs`, `readiness_gate.rs`, `scan/onboard.rs`, `rules/rules_view.rs`, `uow/governed_page.rs`, `design.rs`, a new `project_menu.rs` and `top_bar.rs` in `cockpit/`, `style.rs`, `clickthrough/support.rs`.
- *Tests:* the eight of #1253. C2's test reads the list of A3, so its name becomes `the_menu_lists_the_consoles_that_are_on_and_back_in_order`. Plus `a_running_inspection_goes_on_in_the_menu`, `results_open_from_the_menu_although_a_folder_is_not_linked`, `without_the_folder_each_console_holds_only_what_needs_it`.
- *Depends on:* A2, A3, B1, B2, B4, C1. *Replaces:* #1253.
- *With it lands* #1180, per its note of 2026-12-22: "It lands together with the new navigation (#1252, #1253) and before the Inspection page loses its rule step." If #1180 is late, C2 can go first. The views Repos and Rules then keep today's two steps.
- *The gate of today goes.* `app.rs` draws `gated_notice` in place of the whole Inspection, Rules, Design Canvas and Governed Development while a folder is not linked, and the window to link one opens by itself. Behind an open menu entry that would be all there is to see. So the notice in place of the page goes, the window opens only by "Link repo", and the four consoles hold their own actions. *Test:* `no_console_is_replaced_by_the_paused_notice`.
- *Decision 5:* the menu asks whether the project has an inspection or a run. `has_inspection` comes from `ProjectInspections` (`GET /api/projects/inspections`, on the two branches above): true when any of its four counts is there, not known until it has answered. There is no second count. Rules, Governed Development and Design Canvas open without the folder, so each holds its own actions that need it, with the reason and the way to Repository Workspace.
- *Decision 6:* Back and the breadcrumb leave without asking. *Test:* `back_and_the_breadcrumb_keep_half_a_reason`.

**C3. Esc and Back go up** · clash: `app.rs`
- *The owner sees:* Esc on a console opens the menu, Esc on the menu opens Projects. Focus is where they left.
- *Files:* `app.rs`, `top_bar.rs`, `project_menu.rs`.
- *Tests:* `esc_with_a_reason_open_only_closes_the_reason`, `esc_on_the_table_opens_the_menu_and_enter_returns_to_the_row`, `esc_while_typing_stays`, `esc_with_a_hidden_prompt_goes_up_and_the_reason_is_there_again`, `esc_over_a_hidden_prompt_closes_only_the_overlay`, `every_window_closes_before_the_page_is_left`. Click-through by keyboard only.
- *Depends on:* A2, B4, C2, decision 4. *Replaces:* the part #1253 left out ("Esc going up a level").
- *From the one table:* every window reports itself as an open layer, in the order it was opened. The window for words that sound like a certificate, the Rule Hub, Review time, the help windows and the code viewer's box for a symbol are `Layer::Window`.
- *Decision 6:* the page hands in the prompt with `Layer::prompt(on_screen)`, true only while the table that holds it is drawn. An overlay over the table does not hide it.

**C4. The run chip in the top bar** · clash: `app.rs`
- *The owner sees:* "Inspection running: 14 of 40 parts" on every screen of the project and on Projects. A click opens the Inspection with Status open.
- *Files:* `top_bar.rs`, `scan/running_inspection.rs`.
- *Tests:* as in #1514, plus `the_chip_opens_the_status_slot`.
- *Depends on:* A4, B2, C2. *Replaces:* #1514.

### Group D: the Inspection becomes one screen

**D1. The overlay, first with the settings** · clash: `scan/onboard.rs`, small
- *The owner sees:* a gear. The settings open over the page and are gone from its top. `S` opens them at "Review".
- *Files:* new `cockpit/overlay.rs`, `cockpit/review_shell.rs`, `inspection_settings.rs`, `review_settings.rs`, `scan/inspection_run.rs`, `scan/onboard.rs`, `style.rs`.
- *Tests:* `the_overlay_keeps_the_focus_inside_and_gives_it_back`, `settings_open_by_gear_by_s_and_by_link`, `the_settings_component_is_mounted_once`, `a_refusal_opens_the_field_it_names`. Baselines at both sizes.
- *Depends on:* A1, #1592. *Replaces:* the frame and the Models half of #1520. The Project half goes (decision 3).
- *From the one table:* the panel with the review settings, which takes Esc itself today, becomes a part of this overlay.

**D2. The strip with Status and Cost, and the notice line** · clash: `scan/scan_results.rs`
- *The owner sees:* the run, its cost and what went wrong in one row at the top. The banners between the sections are gone.
- *Files:* new `scan/strip.rs` and `scan/notice_line.rs`, `scan/banners_panels.rs`, `scan/cost_panel.rs`, `scan/run_figures_panel.rs`, `scan/scan_results.rs`.
- *Tests:* `every_banner_of_today_has_a_notice`, `the_checkpoint_is_on_screen_without_opening_anything`, `stop_is_one_press_away_during_a_run`, `status_and_cost_open_by_click_and_by_key`. Baselines for running, paused, failed and finished.
- *Depends on:* A4, A5, B2, D1. *Replaces:* a part of #1597 and the run part of #1519.
- *Decision 7:* the files not read stand beside the date, and Status names the groups. The number comes from `files_not_read` of A5 and from nowhere else. The Run figures get a line of their own for it, "Files not read", with both groups. They show no such number today, and "Files in scope" leaves images out. *Test:* `the_strip_and_the_files_not_read_line_name_the_same_number`, for both answers to the question about images.
- *A run that was stopped or cut off:* Status offers "Run what remains" for every run the app can go on with (`resumable_here`), a failed one included. Today `Run::Failed` in `inspection_strip.rs` has no `can_resume`, so the person would start over and pay twice. It gets one, and its notice the button. It needs the folder: `resume_holds` says what is in the way. An inspection that another build started keeps its sentence of today and "Start again on this build". *Tests:* `after_a_crash_the_strip_says_stopped_and_offers_what_remains`, `what_remains_is_held_until_the_folder_is_linked`, `a_failed_run_the_server_can_resume_offers_what_remains`.
- *One word for a failed run:* when a job fails, its saved run stays unfinished. The list then calls it "Stopped", while the open app knows "Failed" and the reason. `ServerRun` takes the state of the list only. One more function, beside `from_server`, brings the state of the job into it and keeps the reason, so both say the same. *Files:* also `ui-core/src/inspection_strip/from_server.rs`. *Test:* `a_failed_job_is_failed_in_the_strip_and_in_the_list_with_its_reason`.

**D3. The Start slot** · clash: `scan/scan_results.rs`
- *The owner sees:* one place that says what holds a start, what this run does and what it should cost.
- *Files:* `scan/strip.rs`, `scan/start_panel.rs`, `scan/preflight_panel.rs`, `scan/inspection_run.rs`.
- *Tests:* `the_slot_counts_the_holds`, `this_run_reads_the_settings`, `a_folder_that_is_not_linked_holds_only_the_start`, `nothing_starts_before_start_inspection`, `back_in_the_pre_flight_returns_to_the_holds`. The pre-flight tests keep their assertions.
- *Depends on:* D2. *Replaces:* a part of #1597 and the Start part of #1519.

**D4. The Export slot and Client package** · clash: `scan/exports.rs`, `export_gate.rs`
- *The owner sees:* "11 held" or "Clear" at all times. The overlay lists what holds it, and each reason leads to its rows.
- *Files:* `scan/strip.rs`, `scan/exports.rs`, `export_gate.rs`, `scan/key_value_check.rs`.
- *Tests:* `every_refusal_leads_to_its_rows`, `the_slot_and_the_gate_count_the_same`, `the_texts_survive_closing_the_overlay`, `change_opens_the_client_name_and_back_returns`. `client_delivery.rs` stays green.
- *Depends on:* B3, D2, decision 1. *Replaces:* #1518 and a part of #1597.
- *From the one table:* one function works out the held number from `ExportGateView`, split rules and group decisions with missing records included, and the export waits for writes on their way (`WritesOut`).
- *After the second look:* the slot gets the latest inspection with a report, also while another run is on screen. *Test:* `after_a_second_run_was_stopped_the_first_one_can_still_be_decided_and_exported`.
- *Two inspections on one day:* "From the inspection of 24 Dec 2026" doesn't tell them apart. Then the time stands there too. The list names when an inspection started, the strip when it ended. Both use the start from then on. *Tests:* `two_inspections_of_one_day_are_told_apart_by_the_time`, `the_list_and_the_slot_name_the_same_time`.
- **Open, so don't build this on today's behaviour:** which inspection the slot speaks of after a second run has saved only a part of its results, see "Open with the owner" at the end of part 6.

**D5. The page no longer scrolls** · clash: `scan/scan_results.rs`, `scan/onboard.rs`, `style.rs`
- *The owner sees:* only the table scrolls. Adding repositories and proposing rules happens in the views Repos and Rules.
- *Files:* `scan/onboard.rs`, `scan/scan_results.rs`, the view host, the views Repos and Rules, `style.rs`, the walkthrough targets.
- *Tests:* measured in a click-through at 1440 by 900 and 1000 by 800: no repository, rules proposed, running, paused, failed, finished, overlay open. `nothing_of_part_three_is_missing` walks the list of part 3.
- *Depends on:* D1 to D4, #1598. *Replaces:* the rest of #1597, #1521 and "Numbered steps".

**D6. The button row holds every view** · clash: the view host of #1624
- *The owner sees:* one row with counts, digit keys and "More" when it gets too long.
- *Files:* `ui-core/src/inspection_views.rs`, the view host, `style.rs`.
- *Tests:* `the_five_named_buttons_come_first`, `digits_follow_the_row`, `digits_answer_what_was_wrong_while_it_is_open`, `more_holds_only_what_does_not_fit`, `a_switched_off_view_has_no_button`.
- *Depends on:* #1624, #1592, decision 2. *Replaces:* "What to build" 4 of #1597.
- Its first half (order, digits, what goes into "More") is pure `ui-core`. It waits, because #1624 creates that file.
- *From the one table:* the names, filters and orders the table has by then win over part 2.4. The map and part 2.4 follow in the same pull request.
- *Decision 6:* a press on another button hides the prompt and keeps it. *Test:* `half_a_reason_survives_every_button_of_the_row`.

**D7. An earlier inspection is a step with Back** · clash: `scan/scan_results.rs`
- *The owner sees:* the breadcrumb ends with the date and "read only". Back returns to the row in Inspections.
- *Files:* `inspection_history/opened.rs`, `inspection_history.rs`, the view host, `ui-core/src/inspection_history.rs`, `ui-core/src/inspection_strip/from_server.rs`, `crates/server/src/inspection_history.rs`.
- *Tests:* `back_returns_to_the_row_that_opened_it`, `nothing_can_be_decided_in_an_earlier_one`, `it_exports_with_its_own_rules`, `the_latest_keeps_its_filters_meanwhile`.
- *Depends on:* A1, C2, B4, #1599. *Replaces:* #1512.
- *Decision 6:* an earlier inspection has a kept table of its own. *Test:* `half_a_reason_in_the_latest_is_there_after_an_earlier_one`.
- *After the second look:* the latest inspection with a report opens as the Inspection itself, never read only. *Test:* `the_latest_with_a_report_can_be_decided_after_a_stopped_run`.
- *The same word:* the list of inspections takes its word from `Run::from_server(ServerRun::of_row(row)).word()`, its filter too. So an inspection with a failed part reads "Incomplete" in both places. Today the list calls it "Failed". *Test:* `a_row_says_what_the_strip_says_when_it_is_opened`.
- *What the list doesn't know yet,* all from `crates/server/src/inspection_history.rs`:
  - That a run waits at its limit. The list says "Running" where the strip says "Paused at the spend limit". The row has to carry it. Until then the comment on `ServerRun::of_row` ("Enough for `Run::word`") is not right. *Test:* `a_run_that_waits_at_its_limit_says_so_in_the_list`.
  - That "Run what remains" is going on with an inspection that has a report. `rows` keeps its old state. *Test:* `an_inspection_that_goes_on_reads_running_in_the_list`.
  - The filter and its counts use the server's four states, in which "Incomplete" and "Failed" are one. They have to be two there as well. *Test:* `the_filter_and_its_counts_use_the_words_of_the_rows`.
- **Open, so don't build this on today's behaviour:** which inspection is read only after a second run has saved only a part of its results, see "Open with the owner" at the end of part 6.

**D8. Schedule is a screen of its own** · clash: `scan/onboard.rs`, small
- *The owner sees:* nothing while the part is off. When it is on: a button in Inspections.
- *Files:* `schedule.rs`, `scan/onboard.rs`.
- *Tests:* `scheduler_entry.rs` through the helper, `schedule_opens_and_back_returns_focus`, `no_button_while_the_part_is_off`.
- *Depends on:* A1, C2, #1599. *Replaces:* #1511. Its frame is in C2.

### Group E: the finish

**E1. The palette and the key line everywhere** · clash: `app.rs`, `palette.rs`
- *The owner sees:* Cmd+K on every screen, with a line for every place. The bottom bar names the keys that work here and holds the assistant and the terminal.
- *Files:* `ui-core/src/palette.rs`, `palette.rs`, new `cockpit/bottom_bar.rs`, `chat.rs`, `terminal.rs`.
- *Tests:* `the_palette_reaches_every_place_of_the_model`, `the_key_line_matches_the_handlers`, `no_key_has_two_meanings_in_one_place`, `the_assistant_never_covers_a_row`.
- *Depends on:* C3, D6. *Replaces:* #1522.
- The list of keys per place and its test for double meanings are pure `ui-core`. They can be built alone after A1.

**E2. Movement** · clash: none
- *The owner sees:* screens slide, overlays fade, the page behind steps back a little. Nothing moves with reduced motion.
- *Files:* `style.rs`, `overlay.rs`, `top_bar.rs`.
- *Tests:* as in #1523.
- *Depends on:* C3, D1. *Replaces:* #1523.

**E3. New project and Import open over the home. Exit** · clash: `projects_home.rs`
- *The owner sees:* the list fills the home. Two buttons open the forms. Exit closes the app, and the next start is on Projects.
- *Files:* `projects_home.rs`, `overlay.rs`, `ui-core/src/app_nav.rs`.
- *Tests:* `import_asks_before_it_overwrites` and the create tests keep their assertions, `both_forms_open_by_key`, `exit_forgets_the_place`.
- *Depends on:* C1, D1. *Replaces:* the map rows "New project" and "Import project". Greenfield joins with #1180.

**E4. The walk through everything** · clash: none
- *The owner sees:* new pictures in the user guide.
- *Files:* `clickthrough/inspection_nav.rs`, the gallery, `docs/`.
- *Tests:* `every_screen_view_and_overlay_and_back`, by mouse and by keyboard only, with everything as it was. The pull request holds part 3 of this plan with one test per line.
- *Depends on:* all others. *Replaces:* #1524.

After E4 the sci-fi look (#1177) can start. It changes tokens, the look of states, movement and the background, and nothing in this list.

### Order at a glance

| Step | Stories | Can run at the same time |
|---|---|---|
| Now | A1, A2, A3, A4 | A3 and A4 with everything. A2 after A1 |
| After `feat/audit-report-export` has landed | A5 | everything that comes before D2 |
| After the table's test round | B1, B2, B3, B4 | C1 beside them |
| Then | C2 with #1180, C3, C4 | D1 beside C3 |
| Then | D2, D3, D4 in this order | D6, D7 and D8 beside them |
| Then | D5 | nothing, it moves everything around the table |
| Last | E1, E2, E3, E4 | E2 and E3 beside E1 |

That is 25 stories, C1 among them, which is #1252 as written. If the pure halves of D6 and E1 are built alone, it is 27 pull requests.

### Where each old story went

| Old | Now | Old | Now |
|---|---|---|---|
| S1 #1509 | B1 | S9 #1517 (closed) | Queue, #1624 and #1592 |
| S2 #1510 (built) | A1, A2 | S10 #1518 (closed) | D4 |
| S3 #1511 | C2 (frame), D8 | S11 #1519 (closed) | D2, D3 |
| S4 #1512 (closed) | #1599, D7 | S12 #1520 | D1 |
| S5 #1513 | B2 | S13 #1521 (closed) | D5, then #1180 |
| S6 #1514 | C4 | S14 #1522 | E1 |
| S7 #1515 | B3 | S15 #1523 | E2 |
| S8 #1516 | B4 | S16 #1524 | E4 |
| #1252 | C1 | #1253 | A3, C2, C3 |
| #1597 | A4, D2 to D6 | | |

---

### What the mockup shows of this

- Four made-up projects, one for each state: results, a run that is going, rules proposed and no repository yet.
- Everything in part 2 except what is switched off by default (Schedule, CI rules, Remediation plan, Architecture) and the inside of the other consoles.
- Mouse and keyboard as in part 2. The run counts by itself, pauses once at the spend limit and ends with results.
- Two things came after it: it still refuses to leave a half-typed reason (decision 6 keeps the text), and it calls a stopped run "Incomplete".
- It is a drawing, not a design of the look. Colours, type and buttons are copied from the app of today.

---

## 5. The owner's decisions of December 25, 2026

The owner said yes to all four recommendations of this plan.

**1. The client package opens over the table from the Export slot.**
You see what still holds it, press a reason and land on those rows. Closing it brings you back to the table. It is not a screen of its own.

**2. The buttons stay in one row.**
Queue, Conventions, No convention, Not assessed and Rule options come first, then Patterns, Rules, Repos, Inspections and Process gate. What does not fit goes into "More". There are no five groups with small menus.

**3. The overlay "Project quick settings" goes.**
The button Repos shows, adds and removes repositories until they move to Repository Workspace.

**4. Esc always goes up one level.**
From the table to the project menu and from the menu to Projects. It first closes whatever is open, and Enter brings you back to the same row. This starts once the menu exists.

The mockup is drawn with all four.

---

## 6. The owner's decisions of December 26, 2026

The independent review of the navigation logic left three questions. The owner answered each as recommended.

**5. A folder that is not linked does not close what can be read.**
A project with an inspection or a run keeps its Inspection open. Results can be read and exported, and a run that is going or waits at its limit can be reached. After a crash the app opens there again. Only a new inspection is held, and **Start** says "1 hold, Every repository linked". Without any inspection the entry stays closed, with the reason.

The other three entries follow the same thought. This is how they were settled, from what each console reads today:

| Entry | Without the folder | Held until it is linked |
|---|---|---|
| Rules | Open. The rules, the choices and the changes of a rule belong to the project | Writing rules into the repository |
| Governed Development | Open. The units of work, their stories, the history and the issues belong to the project | Everything that edits, builds, tests or ships the source |
| Design Canvas | Open. The designs belong to the project | Publishing a design |

A project without any repository keeps Rules, Governed Development and Design Canvas closed, because there is nothing in them yet. While the app does not know yet whether the folders are there or whether there is an inspection, nothing is closed because of it.

**6. Half a reason typed is kept, and nothing asks.**
There is no "ask first" step. Esc, Back and the breadcrumb leave the page, and the text is there when the person comes back. Only a prompt that is on the screen takes an Esc. One whose table is not drawn takes none and is never thrown away.

What the screens have to do for it is in the stories B4, C2, C3, D6 and D7:

- The kept table lives above the page, one for each project and inspection. Today a second inspection takes the place of the first, and its prompt is gone.
- The text belongs to its place in the code, not to the inspection. That holds for the prompts of the table, the code viewer and the stacked view. A new inspection finds it at the same place. If the place is gone, the old inspection shows it to copy.
- The page asks `Layer::prompt` with whether the prompt is drawn at that moment.
- Esc in a prompt closes it and decides nothing, as today. Its text is kept as well, or the first press of "Esc until you leave the page" would lose it. The same prompt on the same rows opens with it again. Only a stored decision or **Cancel** ends the text.
- It is kept while the app is open. After Exit or a crash it is gone, as today.

**7. "Finished" names the files that were not read.**
Too large, generated, excluded and the like. The small line reads "24 Dec 2026, 12 files not read", or "1 file not read" for one. When every file was read, only the date stands there. The run still counts as finished, and **Export** still says "Clear". A run that did not record the number says "files not read: not recorded", as the Run figures do, so nobody takes it for none.

The number is the engine's own total (`SkippedTotals::total` in `scan_ledger.rs`). The copy the app reads in `ui-core/src/run_figures.rs` lacks seven of its reasons: smart contracts, binary files, compiled builds, types not recognized, symbolic links, submodules and names that are not text. Story A5 brings it up to date before D2 draws the line.

### Open with the owner (before December 29)

**Does a finished inspection stay the one to decide and export while a second run has saved only a part of its results?**
Today the newest inspection with a report counts. So a second run that ends at its spend limit takes the place of the finished one, which becomes read only. What was still held in it can't be decided any more, and no package can be built from the part until the rest is paid for. The server does this today. The navigation didn't bring it in.
*Recommendation:* the finished inspection stays the one to decide and export until the second run is complete too. The part can be opened and continued.
*Waits for it:* D4 and D7. Until it is answered, neither is built on today's behaviour.

**Does the small line count images and fonts?**
*Recommendation:* yes, and **Status** names the groups. A5 works for both answers, so nothing waits.
