# Navigation map

This is the source of truth for the app's **navigation model**: which screen does which job, and how you move between them. Epic #1179 tracks it.

The navigation model is the same in every theme. A theme changes only the look, never where things are or what you click.

## Keeping this document current

- A story that adds, moves, renames or removes a screen, sub-screen, overlay or menu item states the change in its acceptance criteria.
- The PR that builds the change updates this document in the same PR, including the "Status" column and the decisions log.
- New or changed navigation requirements live in their stories. This document records the result.
- If the code and this document disagree, the document is wrong until a story says otherwise. Fix the document in the next PR that touches that screen.

## Switched-off parts

With the default settings the project menu is: Projects (back), Inspection, Rules, Repository Workspace, Docs and Settings. Governed Development, Routines, Design Canvas and the other parts listed in the User Guide are switched off, so the map below shows them only when switched on with `CAMERATA_FEATURE_<NAME>=true`. A screen that is off opens Inspection.

## Terms

| Term | Meaning |
|---|---|
| **Screen** | Replaces the current screen. The background stays in focus. It slides in, and Back slides it out. |
| **Overlay** | Opens over the current screen and tints the whole background. Used for quick settings and details. |
| **Menu** | The list of choices on a screen. Arrow keys move through it, and Enter opens the choice. |
| **Main screen** | The first screen of a console. |
| **Sub-screen** | A screen opened from a console's main screen. |
| **View** | The one table of a console with other rows and filters. A button chooses it. A view is not a level: Back and Esc do not go through views. |

## Rules

1. **Four levels at most:** Projects, project menu, console main screen, sub-screen. Anything deeper is a pane or a tab inside the screen or an overlay.
2. **Back and Esc go up one level** and return you to exactly where you left: search, filters, page, scroll and the selected row.
3. **One table per console.** Every list is a view of it, chosen with a button. Lists that can pass a screen get a count, search, filters and paging (DEVELOPMENT_PROCESS section 16 in the internal repo).
4. **Always visible on every screen:** the breadcrumb, a running inspection's status, the usage meter, chat and the terminal. Docs and Settings are not on every screen; they live on the menus.
5. **Jump anywhere:** the command palette (Cmd+K) works from every screen and can open any screen on this map.
6. **Animations:** every screen and overlay animates in and out, and reduced motion turns the animation off.
7. **Exit and reopen:** Exit on the menu closes the app, and the next launch starts on Projects. After a crash, the app reopens where you were.
8. **A paused project** (a repo is not linked on this computer) keeps everything open that can be read without the folder: Rules, Governed Development, Design Canvas and an Inspection with results or a run. Only what needs the folder is held, with the reason: a new inspection, a governed run and writing to the repo. Without any inspection the Inspection entry is disabled, with the reason. A project without a repo shows Rules, Governed Development and Design Canvas as disabled, and the Inspection too unless it has results or a run.

## The map

Status: **planned** means designed and approved but not built. **built** means the app matches this row.

### Level 1: Projects (home)

| Screen | Kind | Holds | Today | Status |
|---|---|---|---|---|
| Projects | screen | Every project in one table with a count, search and sort. Row actions: Open, Export, Reset onboarding, Remove from list. Menu: New project, Import project, Docs, Settings, Exit. | "Your projects" home, a list of cards, with search | planned |
| New project | overlay | Name, then brownfield (existing repo) or greenfield (new repo: name, folder, starter ruleset, scaffold). Create and open. | "Create a project" form for an existing repo, and "Create an app" on the Projects home for a new one | planned (#1180) |
| Import project | overlay | Choose a JSON file, with an overwrite check on a name clash. | "Import project (JSON)" | planned |
| Docs | screen | User guide, Technical guide. | Home nav | planned |
| Settings | screen | Cross-project settings only. | Home nav | planned |

### Level 2: Project menu

| Screen | Kind | Holds | Today | Status |
|---|---|---|---|---|
| *project name* | screen | Menu: Inspection, Governed Development, Rules, Repository Workspace, Design Canvas, Docs, Settings, Back to Projects. At a glance: repos linked or paused, rules selected, last inspection and its open major findings, units of work in progress, waiting on you. | The menu with every entry, and the bar with Back, breadcrumb and usage meter on every project screen (#1253). The line "at a glance" is still to come | built |

Routines is not on the menu (retired; removal is #288).

### Level 3 and 4: Consoles

#### Inspection

| Screen | Kind | Holds | Today | Status |
|---|---|---|---|---|
| Inspection | main screen | From top to bottom: the strip with four slots (Status, Cost, Start, Export), the notice line, one row of buttons and the one table with its details. Each button shows the table in another view. The page itself never scrolls. | One long Inspection page with several lists | planned (#1178) |
| Earlier inspection | sub-screen | One saved inspection, read only, in the same table. It exports with the rules and decisions it had. Opened from a row of the view Inspections; Back returns to that row. | Open in the list of saved inspections | planned (#1599) |
| Schedule | sub-screen | Schedule health now; scheduled changed-code inspections later (Govern tier). Opened from the view Inspections, only while that part is switched on. | The screen, opened by "Schedule health" on the page until the view Inspections is there (#1599) | built (#1511) |
| Saved inspections | sub-screen | Every inspection of the project, complete ones included, newest first, with a count, search, state and repository filters and paging. Each row: date, state (complete, stopped, failed, running now), repositories, major problems. Open shows one read only. Also: run what remains, run only these parts, start again on this build, import into a project. | Saved inspections panel, and a list of every inspection under it | component built (#1189), mounted under the Inspection page until the view Inspections takes its place (#1599) |
| Status | overlay | From the Status slot and the run chip: progress, repositories, agent activity, the spend checkpoint, Stop, what failed and what is missing. | Progress and banners on the page | planned |
| Cost | overlay | From the Cost slot: estimate, plan, actual cost, run figures. | Cost panels on the page | planned |
| Start | overlay | From the Start slot: what holds the start, the "This run" line, the pre-flight and the button that spends money. | "2. Inspect" | planned |
| Client package | overlay | From the Export slot: what still holds it, client name (required), title, prepared by, summary override and the export. | Export panels at the bottom of the page | planned |
| Inspection settings | overlay | From the gear at the top of the page, the gear in the progress line, the key S, "Change" beside "This run" and a refusal that names a setting: finder and models, where it runs, engagement, exclusions, this run (checks to run, run mode, spend limit, Deep security review) and the review settings. | The overlay, with a line "This run" on the page. Until the strip (D2) there are two gears | built (#1178) |
| A rule, to read | pop-up | The id of a rule in a long text (a cited standard, a reason, a fix) opens the text of that rule. Another id in it leads on, Back leads back and Esc closes. Nothing can be changed in it. | Over the page it was opened from | built |
| All notices | overlay | From "and N more" in the notice line: every notice with its button. | Banners on the page | planned |

The views of the one table are Queue, Conventions, No convention, Not assessed, Rule options, Patterns, Rules, Repos, Inspections and Process gate, in that order. Buttons that don't fit are under "More". The palette, the rule detail, the stacked view and the code viewer open over any of these places. The full list, with keys, is in [the navigation plan](design/2026-12-25_navigation-plan.md).

Choosing rules and choosing repositories are not part of Inspection. Rules live in the Rules console and repositories in Repository Workspace (#1180).

#### Governed Development

| Screen | Kind | Holds | Today | Status |
|---|---|---|---|---|
| Governed Development | main screen | The one table of units of work (stage, branch, changed-on-board badge), with the waiting-on-you count at the top. | Tab with a left nav of cards | planned |
| Unit of work | sub-screen | Tabs inside the screen: Intake, Investigation and refinement, Development, Ship. Dev status, gate provenance, sign-off, AI history, agent chat per phase. | Selected unit of work panel | planned |
| New unit of work | sub-screen | Draft a story with AI and push it to the board. | "New Unit of Work" | planned |
| Issues | sub-screen | Provider and repositories, the work item table, set parent, comments, open as a unit of work. | "Issue Management" | planned |
| Waiting on you | sub-screen | Escalated decisions and questions. Authorize and unblock. | Decision cards inside each unit of work | planned |
| Remediation | sub-screen | V2 remediation cockpit: starts from a sealed inspection package. | Not built | planned (V2) |

#### Rules

| Screen | Kind | Holds | Today | Status |
|---|---|---|---|---|
| Rules | main screen | The one place rules are chosen, for the whole project, before any inspection. The one table opens on "Selected for this project"; "Show all rules" clears the filter to select more by hand. Views: Selected, All rules, Recommended, Custom, Suppressions. Detect and recommend (scan the repos, accept or skip each rule). Drift and rule-file problems at the top. | Split between Inspection ("Propose rules", "1. Choose rules") and the Rules tab | planned (#1180) |
| Emit to repos | sub-screen | Emit locally or open a PR, CI rules, what is applied in the repos. | Rules tab | planned |
| Import and export | sub-screen | Export the ruleset JSON, import and apply. | Rules tab | planned |
| Rule detail | overlay | One rule: detail, scope, alternatives. | Rule hub and detail popups | planned |

Every inspection runs the project's selected rules and keeps a frozen copy of the list it ran (#1180).

#### Repository Workspace

| Screen | Kind | Holds | Today | Status |
|---|---|---|---|---|
| Repository Workspace | main screen | Choose the project's repos and their local folders (used by Rules and Inspection), the repo table with checkout status and health, detected stacks, workspace folder, clone or update all. | Workspace tab, plus the repo picker inside Inspection, which adds a repo from a local folder or by its GitHub address (#1186) | planned (#1180) |
| Repository | sub-screen | One repo's git: branches, commit, recent commits, cherry-pick, start branch, opened PR. | Repo cards and the git panel | planned |

#### Design Canvas

| Screen | Kind | Holds | Today | Status |
|---|---|---|---|---|
| Design Canvas | main screen | Saved designs table, New design. | Design Canvas tab | planned |
| Design tree | sub-screen | The tree (add child, archive), node author chat and proposed children, mockup panel, publish to GitHub. | Design tree and node author | planned |

#### Docs and Settings (project menu)

| Screen | Kind | Holds | Today | Status |
|---|---|---|---|---|
| Docs | main screen | User guide, Technical guide. | Docs tab | planned |
| Settings | main screen | Two sub-screens: Cross-project and This project. | Settings tab | planned |
| Cross-project | sub-screen | Keys (Anthropic, OpenRouter, GitHub), model lists, data safety, chat backend, router and model, background animation. | First half of Settings | planned |
| This project | sub-screen | Model levels and bands, helper models, L3 review, stall thresholds, limits, commit and PR gate, soft context (product brief, principles, schema, memory). | Second half of Settings | planned |

## Decisions log

| Date | Decision |
|---|---|
| 2026-12-14 | The console moves from one long page to a main screen with sub-screens, in every theme (#1178, epic #1179). |
| 2026-12-14 | Screens and overlays are different things. Only overlays tint the background. |
| 2026-12-14 | Rules live only in the Rules console, chosen for the whole project before any inspection. Inspections keep a frozen copy of the rules they ran (#1180). |
| 2026-12-14 | Greenfield moves to the New project overlay (#1180). |
| 2026-12-14 | Choosing repositories moves from Inspection to Repository Workspace (#1180). |
| 2026-12-14 | Routines is off the menu (#288). |
| 2026-12-14 | Docs and Settings live on the menus only, not on every screen. |
| 2026-12-14 | Reopening: after a crash, where you were; after Exit, Projects. Revisit once in use. |
| 2026-12-14 | Remediation is planned under Governed Development. |
| 2026-12-15 | Saved inspections lists every inspection of the project, not only the ones left unfinished, and opens any of them read only. A new Propose rules never removes one from the list (#1189). |
| 2026-12-21 | The Inspection page is one table with switcher buttons. A list is a view of that table, never a sub-screen (#1178). |
| 2026-12-25 | The client package opens over the table from the Export slot. It is not a screen. |
| 2026-12-25 | The buttons of the Inspection stay in one row, with the rest under "More". |
| 2026-12-25 | "Project quick settings" goes. The view Repos holds the repositories until Repository Workspace takes them (#1180). |
| 2026-12-25 | Esc always goes up one level: from a console to the project menu and from the menu to Projects, after it has closed whatever is open. |
| 2026-12-28 | The project menu replaces the row of tabs (#1253). A project opens on its menu whatever state its onboarding is in, also after "Continue where you left off". |
| 2026-12-28 | Esc is built as decided on 2026-12-25. It closes the window opened last, and with none open it goes one level up. A text field keeps it, and an empty search box lets it through. In the settings of an inspection a field has no use for Esc, so there it closes them and what was typed is kept (review of 2026-12-29). |
| 2026-12-28 | The run chip is in the bar of every project screen and on Projects (#1514). Until the Status overlay is built, a press opens the Inspection at the part of the page that says what the run does. |

## Open questions

None.
