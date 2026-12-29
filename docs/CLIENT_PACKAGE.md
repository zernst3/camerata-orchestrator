# The client package

This page says what a Codebase Inspection delivers: every file in the package, what each one holds, who it is for and how to read it. It describes what the export writes today, and it was checked against a real package built from a fixture repo. How the inspection runs is in [`PLATFORM.md`](../PLATFORM.md). What the operator does with the export is in [`USER_GUIDE.md`](USER_GUIDE.md) section 11a. What leaves the operator's machine is in [`DATA_HANDLING.md`](../DATA_HANDLING.md).

## What the package is and who reads it

The package is one ZIP. It holds a PDF, an Excel workbook, files for tools and a README. The PDF, the workbook, `README.txt` and `manifest.json` sit at the top level; every JSON file is in `json/` and every CSV file is in `csv/`. The path of each file is written once, in `crates/api-types/src/package_paths.rs`, and every other part of the product names a file through it. Every file comes from the same inspection of the same commit, and the release gate refuses the export if the files disagree with each other.

Three kinds of reader use it, each with a different file:

- **The client's leadership** reads the PDF. It is a summary of 20 pages at most, written for a person who will not open a spreadsheet. It does not carry every row, and that is by design.
- **The client's engineers** work from the workbook and the files for tools. The workbook holds every problem once, the fixes in the order to do them and the reason for each. The CSV and JSON files and the ticket file hold the same rows for scripts and issue trackers.
- **The architect who reviewed the report** reads the reviewer sheets at the end of the workbook, which show how problems were grouped and what each reviewer decision was.

The words are the same in every file. Four of them are the levels of the package, smallest to largest: a **place** is one file and line where a problem was seen, a **problem** is what was found at a place, a **fix** is one cause and one change that clears a set of problems in one repo and a **Task** is one thing a developer needs to do, covering one or more fixes. A **rule** is one thing the inspection looked for. The glossary at the end of this page defines every term, starting with a short list of key terms in plain language, and the workbook carries the same glossary. How the groups fit together (a row, a place, a problem, a rule group, a fix and a Task, with a worked example and a diagram) is in the [key to the grouping words](GROUPING_KEY.md).

**The top level is Tasks.** The PDF, the Start here sheet and the ticket file speak in Tasks, so a reader is not handed every fix at once. The workbook holds everything beneath them: each Task opens to its fixes and each fix to its problems. A problem is at exactly one place and lists every rule broken there. Nothing is hidden or dropped, and the number of fixes does not change.

**How Tasks are drawn.** Four rules, applied to each fix in this order. Every fix lands in exactly one Task.

1. **Dependency upgrades: one Task for each repo**, named "Upgrade dependencies in <repo>". Every package and advisory is listed beneath it, and the Task has the worst severity among them.
2. **Tool-fixable lint: one Task for each repo and tool**, named "Apply the eslint configuration with auto-fix in <repo>". A fix is tool-fixable when a linter (eslint, ruff or clippy) found every place of it and nothing else did, and the tool itself said it offered an automatic fix for every rule it breaks (the fix an eslint message carries or a ruff fix marked safe or a clippy machine applicable suggestion). A linter's security checks are never tool-fixable. A rule that was folded into another row has no row of its own to carry the tool's answer, so it is not tool-fixable once any row of the fix carries an answer. Only rows of older saved runs, saved before the tool's answer was recorded, keep the fixed list of rules each tool's auto-fix rewrites. A tool-fixable rule found in two repos is two Tasks, one for each.
3. **The same rule in several fixes: one Task**, named for the rule, whether the fixes are in one repo or in several, with no limit on how many. Each repo's fix is listed beneath it and the Task names every repo it touches. The Task's own text says what the rule asks, how many fixes that is and where they are. It never repeats the instruction of one of its fixes, because those fixes have different causes: each fix keeps its own text beneath the Task.
4. **Anything else: one Task for each fix.**

A Task counts once, at the highest severity among its fixes.

**Dependency advisories group by upgrade.** A dependency advisory fix is one upgrade, not one lockfile. When a package is a direct dependency, the fix is to upgrade that package to the highest fixed version among its advisories, and it lists every advisory that upgrade closes. When a package comes in through another package, the fix is to upgrade the package that brings it in. The lockfile does not say which release of that package carries the fix, so the fix states the lowest fixed version of the package that has the advisory and suggests an override as the alternative. When no package of yours reaches it, the fix is an override. An advisory with no fixed version yet has its own fix, named for the package. When the dependency files could not be read as a tree, the fix says to upgrade the package itself.

**Each upgrade states its versions.** The fix names the version you have and the version to reach, for example "Upgrade lodash from 3.10.1 to >= 4.17.21". When several versions are installed it names the lowest. It then says how many advisories still to fix the upgrade closes, counting an advisory in two lockfiles once. The Covers column and the ticket state the same number. "Major version: check the release notes before upgrading." means the upgrade crosses a major version, or a minor version of a 0.x package. "Version change unknown: check the release notes before upgrading." means a version could not be read or the fix upgrades another package whose fixed release is not known. An upgrade with neither sentence stays within one major version. The inspection does not check whether the upgrade breaks your code. The PDF lists these upgrades in its Dependencies section, the workbook has them in the Fix plan and `json/inspection.json` gives each of these fixes `current_version`, `target_version`, `version_change` (`major`, `within_major` or `unknown`) and `advisories_closed`. No other fix has these fields. A fix for a package with no fixed version has no target and no change and closes 0 advisories.

**A problem the finder named itself can sit in a library rule's group.** When the finder sees a problem that none of the rules on the checklist covers, it gives the problem a short name of its own. Before the report is made, each such problem is compared with the whole rule library, and when a library rule genuinely describes it, the problem is grouped with that rule: it sits in that rule's rule groups on How problems were grouped and counts in that rule's fix on Fix plan, so the same kind of problem is one fix and not several. It is named and counted under that rule in the counts and in these lists: the Rule and Rules columns show the library rule, its fix on Fix plan, the Task that holds that fix on Tasks and its ticket list that rule once, "N of M rules" counts it as that rule, the count of rules with problems counts it there too and the PDF scorecard, its three things this week (the place and the impact sentence) and its what's healthy list use the same rule. The All source rows and Ruled out sheets name it by that rule too. It sits in that rule's area, as the rule's own problems do: its Area, its fix and its Task are in that area, and the PDF scorecard counts the rule in that one area. It cites that rule's standard, so it is never held back as a problem with no standard behind it when the rule has one. A place merged into another problem under a name the finder gave it counts under the library rule that name was grouped with, so a fix never lists that name beside the rule. The finder's own name stays on the problem as detail, in its Rule ids column ("filed by the finder as" that name), and in the fitted_rule_id field of the files for tools, where rule_id keeps the finder's name. Otherwise the problem is unchanged: its own wording, severity and decision, and it is still marked as found by the model. When the rule it is grouped with is one of the rules we checked, Rules checked shows that rule with what it found, never Clean. A problem that no library rule describes stays in a group of its own, exactly as found. Two such problems are never put together because their names look alike. Nothing in the package says which problems were compared or why one was grouped: that record is the operator's. A package is made for a client only once every problem the finder named itself has been compared with the library, including a name that is left only as a place merged into another problem.

**Every problem stands in one area.** There are nine, in the same words in the PDF, the workbook, the files for tools and the list of rules checked: Security, Sign-in and permissions, Database, API and server, Architecture, AI, Interface, Tests, Build and delivery. The rule a problem breaks decides its area, so a problem about AI in your product is under AI, whatever the rule is called. Known problems in the packages you use are under Security. **Other** is only for a check of an outside tool, or a name the finder gave a problem itself, that nothing places in one of the nine. An area with no rule and no problem in this inspection isn't listed.

**A problem whose area a reviewer changed** is shown in the area the reviewer chose. Its rule still counts as having found a place in the rule's own area on the PDF scorecard, so that area never calls the rule clean while Rules checked says it found something. Such a rule is counted as checked in both areas, and its own area reads Attention while the problem is open.

**How dependency severity is set.** An advisory's severity comes from its published rating. The inspection also records whether the package ships to production or is only used to build, test or lint the product (production, development or unknown), read from the dependency files in your repo. A package counts as development-only only when those files prove it; anything else is unknown. An advisory in a development-only package is lowered one level, never below low, because it rarely reaches your users. The severity it had is kept and printed beside the new one, for example "Severity lowered from high to medium: development-only package", in the report, the workbook and the JSON. On the Dependencies sheet the scope is in the Dependency scope column and the reason is in the Why the severity changed column; `json/dependencies.json` and `csv/dependencies.csv` carry the same two facts as `scope` and `severity_adjustments`. An advisory is lowered only when we can confirm the package runs no install script, because install scripts run in your build pipeline, where secrets live. Only an npm lockfile of version 2 or 3 and a Bun lockfile of version 2 record install scripts. For an npm or Bun version 1 lockfile, Yarn, pnpm, Cargo, pub, Poetry and Pipenv we cannot confirm it, so a development-only advisory there keeps its full severity and the row says "Not lowered: this repo's lockfile doesn't record install scripts." A production or unknown package carries no such line. These are never lowered, even in a development-only package: an advisory for a package published to attack its users (an advisory id that starts with MAL-), a package that runs an install script, an advisory listed as known to be exploited and an advisory whose rating the source did not publish. When the scope cannot be told (a lockfile format that is not read, a missing lockfile or a file we cannot fully read), the advisory keeps its full severity. Scope is read from `package-lock.json` and `npm-shrinkwrap.json` (the `dev` flag; a package that is also an optional dependency of a production package is production), classic `yarn.lock`, `Cargo.lock` with the `Cargo.toml` of every local package, `pubspec.lock` (where only a direct main dependency, or a package no development dependency could bring in, is read as production), `pnpm-lock.yaml` (version 9.0), `bun.lock`, `poetry.lock` (version 2.1) and `Pipfile.lock`. For Poetry and Pipenv, a package needed only by a group or a category you named yourself is unknown, because the lockfile does not say whether it runs in production.

## Every file in the package

| File | What it holds | For |
|---|---|---|
| `<stem>.pdf` | The summary report: cover, executive summary, key terms, the three things to do first, the scorecard by area, the most serious problems, the Tasks (the critical and high ones one by one, the rest counted), conventions, what is healthy, dependencies, next steps and the method with its limits | Leadership |
| `<stem>-findings.xlsx` | The workbook: every Task, every fix, every problem, every rule checked and everything not checked. Sheets are listed below | Engineers, then the architect |
| `json/inspection.json` | Every row that was not ruled out, of every kind: the rows behind All problems, Your conventions and Not checked together, before All problems shows each problem once. Wrapped with provenance, summary counts, coverage, the grouping tree, the fixes and the Tasks (a `tasks` list: each Task with its id, its name, the rule that drew it and the ids of the fixes it covers). When dependency files were checked, a `dependency_files_checked` list names each with its `repo`, its `path` and whether it is `vendored`. When Semgrep was ended because it took too long and left large files out, a `files_left_out_for_time` list names every one of them with its `repo` and its `path`; the texts name the first ten. A project of several repos adds a `patterns_across_services` key. A package where a finding relates to a published framework item gives every row a `framework_references` list (each item's `framework`, `framework_name`, `reference`, `title`, `url`, `relation` and `label`, empty for an unmapped row) and adds the disclaimer as `framework_references_note` and a `framework_items` list (one entry for each framework item an open problem relates to: `framework`, `reference`, `title`, `relation` and `finding_ids`, the Row ids on All problems of the problems that relate to it); a package with none carries none of them. An `open_beside_ruled_out` key is a backstop and is absent from a normal export: a place of another rule that a ruled-out row carried becomes a row of its own, held for a decision, and the release gate refuses a package whose key lists anything | Scripts, CI and other tools |
| `json/decisions.json` | Every decision record the report was reviewed with. The workbook's Reviewer decisions sheet lists the same records, with these two fields in its own columns: Ruling scope shows This rule or Whole place and Carrier shows the Row id of the row that headed the place. A record that rules a problem out or ignores it says what it was about in `ruling_scope`: `this_rule` (only the rule it names, so the other rules at the place stay open) or `whole_place` (nothing is wrong at the place, for any rule). A ruling on a place also names, in `carrier`, the row that headed the place when the ruling was made: the row the inspection put at the head of the place, or, once that row was ruled out by name, the next open rule there (the row the review showed at the head). Both are absent on every other record and on a record written before they existed | Tools; the architect |
| `csv/tickets.csv` | One ticket for each Task, ready to import into Jira, Linear or GitHub Issues. Every fix that still has places to change is on exactly one ticket | Engineers and project managers |
| `csv/all-findings.csv` and `json/all-findings.json` | The same rows as `json/inspection.json`, as a flat table. In a package where a finding relates to a framework item, every row carries `framework_references` (the CSV joins the labels with "; ") | Tools |
| `csv/deviations.csv` and `json/deviations.json` | The same rows as the Departures sheet | Tools |
| `csv/conventions.csv` and `json/conventions.json` | The same rows as the Your conventions sheet | Tools |
| `csv/not-assessed.csv` and `json/not-assessed.json` | The rules that could not be completed, which are also listed on the Not checked sheet | Tools |
| `csv/dependencies.csv` and `json/dependencies.json` | The same rows as the Dependencies sheet. An advisory the reviewer decided carries the decision in `disposition_kind` and `disposition_label`; both are empty in the CSV and absent from the JSON while it is open | Tools |
| `csv/false-positives.csv` and `json/false-positives.json` | The same rows as the Ruled out sheet | Tools |
| `csv/coverage.csv` and `json/coverage.json` | One row for each rule of the Rules checked sheet, with a `result`: `found`, `clean`, `not_shown_clean` (it found something that is not on the working list), `partly_checked` (it ran on part of the code or in some repos, or a model read the code and the rule's tool did not run), `not_checked` or `nothing_to_check` (no file it applies to). `not_fully_checked` is true for every rule the Not checked sheet names as not run, run on part of the files or checked in part, and for a rule that found something in a repo where its check could not be completed. `how_checked` says what ran for the rule in this inspection, in the words of the How we checked column | Tools |
| `csv/rules-applied.csv` and `json/rules-applied.json` | For each rule with several accepted ways to do a thing, the way the inspection judged the code against, with the evidence | Tools |
| `manifest.json` | At the top level, because it describes the whole ZIP: the list of the files in the ZIP, each with its purpose, its schema version and a checksum, and the facts of the inspection: the commit of each repo, the build the inspection was made with (`scanned_with`) and the build that made the package (`package_built_with`), the engine version, the rule library version and the models used | Anyone checking that the package is whole and unchanged |
| `README.txt` | What each file is and how to import the tickets | Whoever opens the ZIP first |

An internal export of an inspection that did not run to completion is never a client package: a client export of such a run is refused and nothing is written. The internal one says INTERNAL INCOMPLETE on the PDF's first page and in the first row of every workbook sheet, and names every part that failed or did not run.

`<stem>` is `camerata-inspection-<repo>-<short commit>`, so the file names the repo and the commit it describes. A folder that is no GitHub repository is called by its own name. A project of several repos is named `camerata-inspection-<project>-<N>-repos`.

The files for tools keep their own field names (`severity`, `rule_id`, `site_id`, `fix_id` and so on) and their own wire values, so that scripts written against them keep working. Those names are for tools. A person reads the workbook, where every column carries the vocabulary of this page. Each machine file is built from the same rows as the sheet it matches, so they cannot disagree.

### The ticket file

`csv/tickets.csv` has one row for each Task and the columns Title, Description, Priority, Labels, Estimate, Task id, Fix ids, Places and Place list. Places counts the places of the ticket. Place list names the first 50, then points to the All problems sheet. Task id names the ticket's row on the Tasks sheet. Fix ids lists the Fix id of each fix the Task covers, one to a line, and each is a value to filter the All problems sheet on. A ticket of one fix carries that fix's own text, and its title is the Task's title on every other surface: what is wrong, in the words all its places share, or the worst of its problems with the number of similar ones ("..., and 3 similar problems"). A ticket of several fixes opens, for each fix that waits for a decision, with a line that says so and gives the reason, then says what to do once, names every repo it touches, lists each fix with its severity, its places, its fix order, that fix's own instruction and why it matters, and every rule the ticket closes. A Task that holds a fix waiting for a decision is never First: its fix order reads Needs a decision. Its priority is the highest among its fixes. Estimate, for a ticket of one fix, is the estimate for one place. For a ticket of several fixes it is the true total: each fix's estimate for one place times its places, added up and stated for the places and fixes it covers ("18 to 36 hours in total for 3 places in 2 Fixes"), with the fixes that have no estimate counted apart. Priority is Highest, High, Medium or Low. Estimate is text, not a duration. A place ruled out or accepted as a risk is on no ticket. `README.txt` gives the column mapping for each of the three trackers.

## The workbook, sheet by sheet

The sheets are in reading order and in four colour groups. Every table has a frozen header row with filters and a link back to Start here. The header is on row 1, or below the fixed lines of a sheet that has some (All source rows, Not checked, and All problems and Framework items when they carry a disclaimer). The columns at the right edge, headed "Technical (ids for tooling)", hold ids for tools and are collapsed until opened. A column that only some inspections have a value for (Also found at, Carried from, Merged into, Same change in and Carrier) is left out of a sheet when no row has one. The CSV and JSON files always have every column, so an importer sees the same ones each time. No cell carries markdown: code stands in it without backticks.

**Start (dark tabs)**

1. **Start here.** The title, who it was prepared for and by, a linked list of every sheet with its row count, the Tasks by severity (the headline: each Task once, at its highest severity), the Fixes by severity under it (equal to the rows of the Fix plan, with a "Fixes with nothing left to do" row for those Fixes; a Fix that waits for a decision is a plan row and is counted), the scorecard by area (the same areas, numbers and status words as in the PDF) and the facts of the inspection, among them every model stage of the run with the model it ran on and its reasoning effort (the same list as the PDF's How this was done).
2. **Glossary.** What every word and column in the workbook means. It opens with the Key terms diagram, "How the key terms fit together": a Task, then each of its two Fixes (the same change in two repos), each Fix's problems and each problem's place, set in one step further for each level, with the package's own counts beside the heading ("This report: 14 Tasks covering 31 Fixes. It has 412 problems in all, not counting dependency advisories.") and two lines under it: a problem can break more than one rule, and a Fix is one cause in one repo. The same picture and the same counts are on the PDF's Key terms page. The rows under "Key terms" follow: the few words to know first, in plain language. Every term follows below them.

**What to fix (red tabs)**

3. **Tasks.** One row per Task, in the order to do them: its name, its fix order and severity, how many fixes and places it covers, its repos, what to do and the list of its fixes, with a link to the first on the Fix plan. The ticket file has the same rows.
4. **Fix plan.** One row per fix, in the order to do them, with what is wrong, why it matters, what to do and an example written for the client's own code. The Task column names the Task the fix belongs to and links to it. In a package where a problem relates to a published framework item, a Framework references column after Rules lists every item the fix's problems relate to. A fix whose places wait for a decision is a row too, marked Needs a decision in the Fix order column, and so is a fix that is information only; both are counted with the fixes to do. A fix whose problems are all accepted is not a row.
5. **All problems.** Every problem once, at the place it was seen, with every rule it breaks, what to do there and the code seen. Sorted by fix order so the places of one fix sit together. When the rule of a problem relates to a published framework item (an article of the EU AI Act, a subcategory of the NIST AI RMF and so on), a Framework references column after Standard cited names each item, one per line, as "EU AI Act, Article 50 (relates to)", so the client can filter for one item; an unmapped problem's cell is empty. The disclaimer sits in a row above the header: "These references name the published framework items each finding relates to. They are material for your own review and say nothing about whether your product or organization follows any framework." A package with no reference has neither the column nor the row.
6. **Needs a decision.** The problems a reviewer must rule on before the client acts, each with why it is waiting.
7. **Your conventions.** What the code already does consistently, and where it has no single habit.
8. **Departures.** Where the code departs from a convention it mostly follows. Places departing is the number of places under Where, and of the places a row counts without saying where. A place the reviewer ruled out is on the Ruled out sheet and is in no number here, in the sentence beside it, in the PDF or in the machine files.
9. **Dependencies.** Known vulnerabilities in the packages the code depends on, with the version that fixes each, the package's dependency scope (Production, Development or Unknown) and why its severity changed.

**What we checked (gray tabs)**

10. **Rules checked.** Every rule the inspection set out to check and what came of it. Clean means the rule ran on everything it applies to and found nothing. A rule that did not run, or ran on part of the code, says so and is on Not checked with the reason. A rule with no file to look at says there was nothing to check. "Found N places" counts the places with a problem, each once, accepted risks included; a convention the code follows and a file that was not read are none.
11. **Framework items.** Only in a package where a problem relates to a published framework item: one row for each such item (Framework, Reference, Title, Relation), with how many problems relate to it and their Row ids on All problems. A problem counts once; a ruled-out problem does not count. An item no problem relates to is not listed, so the sheet says nothing about the rest of a framework. The disclaimer and the limits note sit in two rows above the header. The Glossary defines Framework references and Framework items in such a package only.
12. **Patterns across services.** Only in a project of several repos: how each service follows each rule. An observation with no severity, in no count.
13. **Ruled out.** What was looked at and is not a problem, with the reason.
14. **Not checked.** The rules that did not run, ran on part of the files or could not finish, the files that were not read and the dependency manifests that could not be checked, so nothing is dropped silently. Two lines above the table say, in the words of the PDF, that no penetration test was done and that legal and regulatory requirements, such as HIPAA, were not assessed. They are not rows, so the number on Start here counts only what this inspection left out.

**For reviewers (light tabs)**

15. **All source rows.** The raw record: every row the engine produced, including the source rows behind a merged problem. It is the one sheet where a problem can be listed more than once.
16. **Reviewer decisions.** Every decision a reviewer recorded.
17. **How problems were grouped.** How problems were gathered into areas, rules, rule groups and fixes, with the counts at each step. Places is the number of places to do, as in the Fix plan and the tickets: each once, so two problems on one line are one place, and without the risks that were accepted. A convention that is followed, a file that was not read and a place the reviewer ruled out are not in it; Ruled out counts those the reviewer ruled out.

Every other sheet shows a problem once.

## The PDF, section by section

The PDF is a summary. Its outline has sixteen sections, in this order:

1. **Cover.** Client, repos, commit, the report version with the date its inspection finished ("Report version 1, inspection finished <date>"), the day it was inspected on and the day this package was made on, each on its own line, and the Tasks by severity, each once at the highest severity among its fixes: the dependency upgrades of a repo are one Task, not one for each advisory. A Fix with nothing left to do (every problem accepted as risk or covered by a waiver or a baseline record) is stated apart, a Fix that waits for a decision counts in its Task at its severity, and the dependency advisories are counted beside the Tasks. When this report replaces one you already received from the same inspection (it was checked again on a newer build of Camerata, for example with a wider search for secrets), its report version is the next number, dated the day it was sealed, and the cover adds exactly one line: "Replaces the report dated <date>.", with the date the replaced version was sealed. The manifest states the same version and both dates, and the release gate refuses a package where the cover, the manifest and (internal) README disagree. The earlier report's seal is not in a client package; "How this was done" names the builds this report was made with.
2. **Contents.** A clickable outline.
3. **Executive summary.** What was inspected, how many problems there are and how many are for action, need a decision or are information only, and how many Tasks they make up by severity, with the number of Fixes those Tasks cover. A last sentence states in words the Fixes with nothing left to do, those whose problems are all accepted as risk or covered by a waiver or a baseline record: "Not counted above: ..." or, when no Fix is left to do, "No Fix is left to do: ...". A Fix that waits for a decision is counted, at its severity, and the Fix plan marks it Needs a decision. In a package where a problem relates to a published framework item, one sentence for each framework follows ("Findings in this inspection relate to 3 items of the EU AI Act."), with the disclaimer under them; the Framework items sheet lists the items.
4. **Key terms.** One page: the few words to know first, in plain language, for a reader who may not be a developer. Beside the first four (Task, Fix, Problem and Place) a small diagram shows how they nest: a Task box holds its Fixes, each Fix holds its problems and each problem names its one place. It draws one Task with two Fixes, because a Fix is one cause in one repo and the same change in two repos is two Fixes in one Task. Rules are not drawn; a line under the diagram says a problem can break more than one rule. Under it the package states its own counts: the Tasks of the cover, the Fixes they cover and every problem ("This report: 14 Tasks covering 31 Fixes. It has 412 problems in all, not counting dependency advisories."). It says "in all" because a problem accepted as risk, a problem that is information only and a place beside a ruled out row are in no Task, so the Tasks do not cover every problem. "Not counting dependency advisories" is there because the advisories of the dependency rule are listed apart (they are in the Tasks as dependency upgrades, and the cover counts them beside the Tasks) and a row ruled out is no problem. The same list and the same picture head the workbook's Glossary sheet, and the release gate refuses a package whose diagram counts in the PDF or on the Glossary sheet differ from its own recount.
5. **If you only do three things this week.** One entry for each of the first fixes.
6. **Area scorecard.** For each area, the problems by severity, the rules checked and the rules clean, then how many were not fully checked and how many had nothing to check. A rule that found something and was not checked everywhere counts in both. Only a rule the run record shows as run counts as checked. An area where none ran reads Not checked and one where some of it was read reads Partly checked, never Clean. An area with a problem still open reads Action-needed (critical or high) or Attention, never Clean. The Security row also counts every known vulnerability in a package you use, once for each row of the Dependencies sheet, and doesn't read Clean when the package can't say that every dependency was checked. A rule of your own that is in no area stands in the area of what it found. These count problems (places); the cover counts Tasks.
7. **Severity by effort matrix.** How many problems sit at each severity and effort.
8. **The most serious problems.** The places reviewed in person, worst first, at most eight: what is wrong, where, what to do and the effort. The fix always answers the heading above it: when a place has no fix text of its own, the report prints the rule's own fix, or says which place the text was written for ("Written for src/a.ts:12: ..."). A critical or high problem never stands here with nothing under What to do. A line points to the Fix plan sheet for the rest.
9. **Tasks.** A sentence that ties the Tasks to the Fixes they cover, then one line for each critical or high Task, grouped by area, with its severity, the fixes and places it covers, every repo it touches and its fix order (at most 150 lines; past that the least severe are left out first, never a critical Task before a high one, and a line points to the Tasks sheet), then the medium and low Tasks counted by repo and area (called "other" Tasks only when some are listed above). A Task whose fixes are in several repos is counted once, under "Several repos". Every Task is a row of the Tasks sheet and a ticket.
10. **Your conventions.** The conventions followed consistently and the departures from them.
11. **What is healthy.** The rules that came back clean, at most 25.
12. **Dependencies.** The most serious dependency advisories, at most five, with the rest on the Dependencies sheet. An advisory the reviewer ruled out is on the Ruled out sheet and in no dependency count. One that was accepted as a risk stays listed with that decision beside it, and it is on no list of first tasks and on no ticket. The report says that no known vulnerable dependency was found only when the audit ran on every dependency file and found none. When the audit failed, was turned off or left files out, the PDF and the sheet both say it was not fully checked.
13. **Next steps.** What happens after the report. It speaks of fixes to do only when there is one.
14. **Where the details are.** Which sheet answers which question, using the exact tab names.
15. **How this was done and its limits.** The method and what it cannot show, with every model stage the run used, the model each ran on and its reasoning effort, read from the run's own record. Each stage keeps a fixed reasoning effort, for example "Finder: acme-scan-model, high reasoning effort, batch and live." A stage whose model takes no effort setting reads "default reasoning effort". A run saved before the effort was recorded says "effort not recorded" for each stage, never a guessed level. The rule fit judge reads "Rule matching". A client package never lists a stage that ran through the Claude CLI: client projects run on the API alone, so such a package is refused at release, and only an internal export says "the Claude CLI's default reasoning effort". The Key term "Model stages" points to this list.
16. **Disclaimer.** The report is an assessment and not an assurance, warranty or guarantee. The
    package never says a client is compliant or certified with a framework: the release gate's
    `framework_claim_words` check holds every client file to the framework wording contract (#487).

The sections follow each other on the page. Only the cover, the contents and the key terms start a page of their own, so no page stands almost empty. A table and the small print under it stay together on one page unless the table is taller than most of a page; then it runs on, with its header row printed again.

A report that no human reviewer has reviewed yet carries a draft banner on every page.

The PDF closes with a block that names the preparer (#1107). A reviewed report reads "Prepared and reviewed by: <name>", with the day this package was made on the line below. An unreviewed draft reads "Prepared by: <name> (unreviewed draft)" with no date. The block never says "signed off": the report is not an attestation that the code is secure, and the preparer's act is a review.

The closing block prints the day the package was made, the same date as the cover's "Package made on" line: the decisions in the package are the ones of that day, which can be days after the inspection.

A problem, a dependency advisory or a convention that nobody decided reads "Reported by the inspection, not individually reviewed" in every file. How this was done, Start here and `counts.review.not_individually_reviewed` of `json/inspection.json` give the counts with the one sentence that explains it, and the Glossary has the term. One the reviewer edited and did not decide reads "Reviewed and edited by the reviewer, no decision made" instead and is counted on its own (`counts.review.edited_not_decided`): a person read it, but an edit is no decision. A problem a reviewer decided never stands on Needs a decision.

The last page, after the closing block, carries one sentence naming the build of Camerata that inspected the code: "Inspected with Camerata <version> (reference <12 characters>). The full technical record is in the manifest file included with this report." It names the build that made the inspection, even when a later build exported the package, and nothing else in the PDF identifies a build. An inspection that recorded no build carries no such sentence. A build without a version number is named by its reference alone, never as "0.0.0".

### When a tool did not run

The report names the tool, the repo, the reason in plain words and the rules it would have checked, one line for each reason: "The Clippy check did not run on acme/web: the code could not be built in the inspection. It covers 2 rules: A-1 and B-1." It never says what your own build would do with these rules, and it never repeats the tool's own output. The Not checked sheet lists every one of the rules that no other automatic check covered. It heads such a line "Tool did not run". A line about places the tools read and left out is headed "Tools ran, places left out", and one about the reach of a check "What the tools covered".

Semgrep is a second check for four rules that Camerata's own code checks as well. When it did not run, its line counts and names those too and says what is missing: "Another automatic check ran for SEC-NO-RAW-SQL-CONCAT-1: what only Semgrep would have found there is not in this report." These rules read as checked in the rest of the package, because the other check ran.

### One place, several problems

When several rules flag one place, the fix written for a row stays the first fix of that row. Where the fix of another rule at that place is printed beside it, each of the two names the problem it answers, the first one too: "Flagged as <rule>: ..." and then "Also flagged as <rule>: ...". A fix that stands alone needs no name. When the place has two problems of one rule and the one in the heading has no fix, the other one's fix says so: "Written for another problem of this rule: ...".

The short list of the most serious problems prints the row's own fix. It prints a second one only when the heading, by its words, may be about the other rule. Words cannot settle that, so both fixes stand there, each under the name of its problem and each with its own first sentence.

The release gate refuses a package where a fix stands under a heading it does not belong to, and one where a row no longer opens with the fix written for it.

### Who found a problem

"Source" says who found the row, by what ran in this inspection. For some rules a fixed check picks out candidates, such as two pieces of code that look like copies, and a model decides which of them are real. Those rows read "Model-reviewed", because the decision is the model's, and "How we checked" on Rules checked reads "Deterministic, Model-reviewed". The files for tools keep their own words for the same thing in `provenance`: `Deterministic`, `AI-advisory` (Model-reviewed), `Reviewer` and `Preview: <tool>` (Tool).

### How code in a Fix prints

The What to do text of a Fix can hold code. The PDF sets code in a fixed width font and keeps every character of it. The workbook, the CSV files and json/inspection.json print the same text with the code marks dropped, so the words and the code read the same on every surface.

- A short name such as `NODE_ENV` prints as the name alone.
- Code that holds its own backticks keeps them. A JavaScript tagged template such as sql`select id from posts limit 30` prints whole with both backticks. A shell command substitution such as echo `date` and a Markdown fence such as ```rust print with their backticks too.
- When a text cannot be read one clear way, the whole text prints as written with every backtick in place. Nothing is dropped and the code can still be copied.
- The PDF shortens a long What to do text but never cuts inside its code.

## What Coverage says about files that are not read

Coverage names every file the inspection did not read and says what each class got. Generated files that declare themselves generated are searched for secrets and by the linters and not billed. Build output (`dist/`, `build/`, minified bundles), vendored code (a committed `node_modules/`) and lockfiles are never read, billed or counted; the secret checks search their contents by pattern with no model call, and Coverage states how many files of each class were searched and how many were not (a file over 20 MB, a file that is not text, or a file past the search limits of 256 MB in one run and 100,000 files per repo). Generated code in a `generated/` folder or with a `.gen` or `.generated` suffix may still be given to the architectural check as reference text, which is not billed or counted.

Files of a type the inspection does not read yet are listed as not read, never dropped. Smart contract code (`.sol`, `.vy`, `.move` and `.cairo` files) is listed as "Smart contract code (outside this inspection)", images, fonts and other binary files (archives, office documents, binary data) are listed by type with a count under their own group, for example "Images, fonts and other binary files (not code) (.png, 2 files)", and every file of a type nothing recognizes is listed by type with a count, for example "File type not recognized (.zzz, 2 files)". Coverage also says, per repository, which areas' rules were applied ("Rules applied: Security, API and server, Tests.") and, for each language or framework found that has no rules of its own, that it was read under the general rules only ("Kotlin: read under the general rules only; no rules written for Kotlin yet."). The Rules applied line is a statement of what was checked, not a gap: the PDF prints it under "Checked against:" in Coverage and the workbook as a row of Rules checked, so a run with nothing left out still says "Everything in scope was checked." The other lines are gaps and sit on the Not checked sheet and in the PDF's "Coverage, not reviewed this scan" card. Compiled code and packaged builds (`.dll`, `.class`, `.jar`, `.wasm` and the like) are code, so they are never in the binary group: they are listed by type with a count under their own group, for example "Compiled code and packaged builds (not source code) (.dll, 2 files)". Text files with no extension named LICENSE, LICENCE, COPYING, NOTICE, AUTHORS, CONTRIBUTORS, CHANGELOG or README are read as documentation, as a `README.md` is. A file of a type nothing recognizes is listed after every other file not read, then compiled code and packaged builds, and a binary file after that, so a repository full of images never pushes another repository's files, a file type not recognized or a compiled build out of the PDF's list.

## What a counted line is

A counted line is a non-blank line in a file the inspection reads. Files it does not read (generated, vendored, minified, lockfiles, binaries and the listed not-read types) are not counted, even where a deterministic search still covers them (secrets, lockfile advisories). Comments and test files count, because they are read. `camerata count` is the one implementation; the full inspection estimate (`camerata count --estimate`), the Agent finder's estimate, the quote, the report and the site use its number, and the Engine finder's estimate is sized in characters instead.

## How the escalation line works

The inspection finds more problems than a person can read one by one. A group reviewer first reads each rule's problems together and sorts them into rule groups, one for each shared cause. Rule groups whose places are the same, or sit inside one another, are one fix. The reviewer then ranks the places that most need a person's eyes. A budget decides how many of those places the architect reads in person. By default it is one place for every 1,000 counted lines of code, with a minimum of 20. The places above that line are the escalated places. A place with a major problem (one rated critical or high) whose reason is one of the severe kinds (unauthenticated reach, a secret exposed, data loss, cross-tenant access, authorization bypass, injection, unverified evidence) is escalated even past the budget. A major place the review marked unsure passes it when its reason is one of the six security reasons: unauthenticated reach, a secret exposed, data loss, cross-tenant access, authorization bypass or injection. Places with a security reason take the budget first, and the other places take what is left. Each one is read in person, and the workbook marks it "Reviewed in person".

A place below the line is not left unchecked. The engine checked it against the code where it quotes a line of it, and it is on the workbook like any other problem, with the Reviewed in person cell blank. The PDF's "The most serious problems" section prints the escalated places, worst first. The Start here sheet and the PDF's most serious problems section print how many places were reviewed in person and the review budget, so a blank cell is explained. A place with a major problem and a place the review marked unsure are never left below the line unread: the release gate refuses a package until each carries a reviewer's decision. That decision is made on the place itself, or once on its fix: the reviewer sees every major and unsure place of the fix, rules on the fix and takes any outlier out to decide it alone. A place decided with its fix reads Reviewed with others like it, and an outlier left undecided blocks the package. A decision on a whole rule, an area or one location does not count for these places. Changing the severity of a place is a decision too. Every open row whose severity the reviewer changed carries the label, whatever bucket it sits in: the Decision so far column of Fix plan and All problems reads "Severity set by the reviewer", and the disposition of the row in json/inspection.json and the CSV files reads "Severity set by the reviewer (recommended: ...)" with the fix order. A row the reviewer also confirmed or ruled on keeps that ruling's own label. The Reviewer decisions sheet and json/decisions.json record the edit as a `severity_set` row with no reason text. In the PDF the place counts as reviewed in person in the review line of the "most serious problems" section, and it is listed there like any other escalated place; the PDF does not print the label itself. The doubt the engine had about an unsure row stays as the engine stated it in every export.

## What is not in the package

- A certification, warranty or guarantee. The report is an advisory assessment of the repo at one commit and says so.
- Anything about the live system. The inspection reads the code, not the production environment.
- Fixes already applied. The package says what to change and where. It changes no code.
- The reviewer's working notes, the group reviewer's reasons and ranks, the escalation budget, the time spent on review and any cost figure. These are the operator's and are left out of every client file.
- Problems the engine or the reviewer ruled out, apart from a count and the Ruled out sheet that gives the reason for each.

## Problems that depend on a check

Some problems can't be rated from the code around them. The reviewer then writes down what to check, how to check it and what each answer means. Such a problem is confirmed and counts once, at the severity shown, in every total. The package says it in these places:

- **All problems** has the columns Check first (the question and how to check it) and What the answer changes (a line for each answer). Decision so far says "Confirmed, depends on a check".
- **Start here** has the line "Problems that depend on a check" with their number.
- **Fix plan** and **Tasks** have the column Check first, for example "2 of 14 places depend on a check".
- **Tickets:** the description opens with "Check this first:", the question, what each answer means and "Until this is checked, we rate it" with the severity. If only some places of the ticket depend on it, they are named above it.
- **The PDF** has a line under such a problem in the executive summary and lists up to ten checks under the next steps.
- **`json/inspection.json`** has a `check` on the row, with `question`, `how_to_check` and `answers`. Each answer has a `result`: `critical`, `high`, `medium`, `low` or `no_problem`. `counts.problems.depend_on_a_check` is their number.

Once the answer is in, the problem is an ordinary one again. Why the severity changed says "Checked:" and the answer. If the answer was that there is no problem, the row is on the sheet Ruled out with the question and the answer as its reason. Who answered and the reviewer's note are in no file. A package in which nothing depends on a check has none of these columns, lines and keys.

## What changed in the layout

Tasks became the top level of the package. The ticket file has one ticket for each Task where it had one for each fix, and its Fix id column is now two columns, Task id and Fix ids. The workbook has a Tasks sheet before the Fix plan, the PDF's "The other fixes" section is the Tasks section and a Key terms page follows the executive summary. `json/inspection.json` has a `tasks` list and its `counts` object a `tasks` entry. The manifest states the new schema versions: `inspection/1.1` for `json/inspection.json` (the list and the counts were added) and `tickets/2.0` for `csv/tickets.csv` (its columns changed). The other files stay at 1.0. Packages exported before this change no longer pass `camerata release-gate`, because the gate holds every one of these to the others.

The whole inspection moved from `findings.json` at the top level to `json/inspection.json`, and `decisions.json` moved to `json/decisions.json`. Every JSON file is now in `json/`, and only `manifest.json` and `README.txt` stay at the top level beside the PDF and the workbook. The manifest lists `json/inspection.json` with the schema version `inspection/1.0` (it was `findings/1.0`). Packages exported before this change no longer pass `camerata release-gate`, because the gate looks for the files at their new paths.

Two keys were added to `json/inspection.json`, and nothing was removed: `check` on a row and `counts.problems.depend_on_a_check` (see "Problems that depend on a check"). Its schema version is now `inspection/1.2`. The other files keep their versions.

Two keys were added to `json/inspection.json`, and nothing was removed: `dependency_files_checked` names the dependency files that were checked, which only the PDF and the workbook did before, and `counts.review.edited_not_decided` counts the rows a reviewer edited and did not decide. A package without checked dependency files has no `dependency_files_checked`.

The key `files_left_out_for_time` was added to `json/inspection.json`, and nothing was removed. A package in which no file was left out for its time doesn't have it.

## Glossary

The glossary below is generated from the same vocabulary the workbook's Glossary sheet prints, so the two cannot differ. Because the workbook speaks to the client, its definitions address the reader as "you". To change a definition, change the vocabulary and regenerate this block.

To regenerate it: `UPDATE_CLIENT_PACKAGE_DOC=1 cargo test -p camerata-server client_package_doc_glossary_block`.

<!-- glossary:start -->

**Key terms.** The few words to know first, in plain language. The Glossary sheet of the workbook defines every term and every column.

| Term | Plain meaning |
|---|---|
| Task | One thing a developer needs to do. It covers one or more Fixes and counts once, at its highest severity. Each Task is one ticket. |
| Fix | One change that clears a set of problems with the same cause in one repo. |
| Problem | Something wrong that we found at one place in your code. |
| Place | One file and line, or one whole file, where a problem was seen. |
| Rule | One thing we looked for in your code. |
| Severity | How bad a problem is if it is left alone. Critical is the worst, then High, Medium and Low. |
| Major problem | A problem rated critical or high. |
| Fix order | When to do a fix. First means before the others, Next means after those and Later means it can be planned for a later time. |
| Needs a decision | A person who reviews the report must decide whether this is a real problem before you act on it. |
| Ruled out | Looked at and found not to be a problem. The reason is written down. |
| Dependency advisory | A dependency is a package your code uses. An advisory is a published warning about a weakness in one. |
| Development-only | An advisory in a package used only to build or test your code. Its severity is lowered one level, never below Low, only when an npm lockfile confirms no install script runs. The original severity is still shown. |
| Confidence | How sure the review is that a problem is real. |
| Model stages | The stages of the inspection that called a model. Each names the model it ran on and its reasoning effort. The list is in How this was done and on the Start here sheet. |

**Every term.**

| Term | Plain meaning | Where you meet it |
|---|---|---|
| Fix | One cause and one change that covers a whole set of problems in one repo. A Fix counts once, at the severity of the highest problem or advisory it covers, however many it covers. | Fix plan; the Fixes row on Start here; the Fix column on All problems |
| Covers | What a Fix covers: the places still to fix and, for a package upgrade, the advisories still to fix. | Fix plan; the Fix lines of the PDF; the tickets file |
| Rule group | The rows of one rule that share one cause. A fix is made of one or more rule groups. | How problems were grouped |
| Reported by the inspection, not individually reviewed | The inspection reported it, and no reviewer has confirmed it, ruled it out or decided it in any other way. Where only a part of a fix or a place is decided, the cell counts both parts. How many there are is on Start here. | The Decision so far column of Fix plan, All problems, Your conventions and Dependencies; How this was done in the report; the files for tools |
| Reviewed and edited by the reviewer, no decision made | A reviewer read it and changed its text or another detail of it, but has not confirmed it, ruled it out or decided it in any other way. These are counted on their own on Start here. | The Decision so far column of Fix plan, All problems, Your conventions and Dependencies; How this was done in the report; the files for tools |
| Mixed | Shown as Mixed, see rules: the rules of a fix were decided differently, so the Rules column and the reviewer decisions say which way each went. | The Decision so far column of Fix plan and All problems |
| Same change in | The other fixes that are the same change in another repo: a fix is in one repo, so a change found in several is one fix for each. | Fix plan; the tickets file |
| Task | One thing a developer needs to do. It covers one or more Fixes, sometimes in several repos. Counted once, at its highest severity. A Task is one ticket in csv/tickets.csv. | The Tasks sheet; the Tasks row on Start here; the Task column of Fix plan; the tickets file; the PDF |
| Tasks | One row for each Task, with the Fixes it covers, how many they are and their highest severity. The tickets file has the same rows. | The What to fix tabs |
| Task id | A code that names one Task. It matches a row of the Tasks sheet and one ticket. A Task of one Fix has the Fix id of that Fix. | The technical columns; the tickets file |
| Fix ids | The Fix id of every Fix a Task covers, one to a line. | The technical columns of Tasks; the tickets file |
| Fix list | The Fixes a Task covers, one to a line, each with its severity and its places. | Tasks |
| Fixes | How many Fixes a Task covers. | Tasks; the Fixes row on Start here |
| Shares places with | The other fixes that list the same place without one containing the other, with how many of this fix's own places to do each of them lists too. A whole file counts as one place. | Fix plan |
| Place | One file and line, or one whole file, where a problem was seen. | File and Line columns; every Places count |
| Problem | What was found at a place. A problem lists every rule it breaks there. | All problems; the Problem column |
| Area | The part of your system a rule belongs to, such as Security or Tests. | Area columns; the scorecard on Start here |
| Rule | One thing we looked for. | Rules checked; the Rule and Rules columns |
| Also matches | A rule that another problem at the same place also breaks. The problem that heads the place lists it, and each such rule keeps its own severity, kind and decision. | All problems; the Rules column; the also_matches field of json/inspection.json |
| Rule id | The short code that names a rule. Tools read it, and you can quote it when you ask us about a rule. | The technical columns at the right of every table |
| Fix order | When to do a fix: First, Next or Later. First is every critical problem, every high problem whose effort is low or not estimated and every problem the reviewer marked as tech debt to resolve now. Next is every high problem whose effort is medium or high. Later is every medium, low or info problem and every problem the reviewer put off as tech debt. A fix with several problems has the earliest order among them. A fix with no place for action says its class instead: Needs a decision, when a reviewer must rule on it first, or Information only. | Fix plan; All problems; Needs a decision |
| First | Fix order: do this fix before the others. Every critical problem, every high problem whose effort is low or not estimated and every problem the reviewer marked as tech debt to resolve now. | Fix plan; All problems |
| Next | Fix order: do this fix after the First ones. Every high problem whose effort is medium or high. | Fix plan; All problems |
| Later | Fix order: plan this fix after the Next ones. Every medium, low or info problem and every problem the reviewer put off as tech debt. | Fix plan; All problems |
| Information only | A fix or a place with nothing to change now, only something to read. A fix that is information only is a Fix plan row and is counted with the fixes to do. | Fix plan; All problems |
| Severity | How bad the problem is if it is left alone: Critical, High, Medium or Low. Info marks an observation that is not a defect, such as a convention noted. | Every table of problems; the scorecard on Start here |
| Major problem | A problem rated Critical or High. The reviewer is shown every major problem and decides it, whatever the review budget. | Start here; How this was done in the report |
| Info | A severity for an observation that is not a defect, such as a convention noted. It counts in the Low column of the scorecard. | The Severity column; the scorecard on Start here |
| Effort | A rough size of the change for one place: low, medium or high. | Fix plan; All problems |
| Estimated hours | The range of hours the effort stands for, for one place. | All problems |
| Confidence | How sure the review is that the problem is real: High, Low or Disputed. Low has three causes. One is that the review marked the problem unsure. Another is that no published standard backs it. The third is that it reads as a convention to consider. Only the first means the review was unsure, and only those problems are always read in person. Disputed means the review judged it probably not a real problem. A Low problem waits on Needs a decision until a reviewer decides it. | All problems; Needs a decision |
| Model stages | The stages of the inspection that called a model, listed as Inspection models by stage on the Start here sheet and in How this was done in the report. The stages are Finder (Finder and the checks across repos on a project of several repos), Rule matching (whether a problem the finder named itself matches a rule in the library), Group review, Duplicate check, Clone check, Fix text, Calibration, Problem detail, Alternative options and Deep security review. A stage that made no model call is left off. Each stage names the model it ran on, its reasoning effort and whether it ran in batch or live. Reasoning effort is how much the model was asked to think before it answered; it is not the Effort of a fix. Batch means the calls went through the model provider's batch service; live means each call was answered as it was made. A stage that says effort not recorded is from an inspection saved before the effort was recorded. | Start here (Inspection models by stage); How this was done in the report |
| Needs a decision | A reviewer must rule on the problem before you act on it. On the Fix plan, a fix whose places wait for a decision says Needs a decision in the Fix order column and is counted with the fixes to do. | The Needs a decision sheet; the column of that name on All problems; the Fix order column of Fix plan |
| Ruled out | Looked at and not a problem. The reason is on the Ruled out sheet. | The Ruled out sheet |
| Convention | A habit your code already follows, everywhere or in most places. | Your conventions; Departures |
| Departure | A place where your code departs from a convention it mostly follows. | The Departures sheet |
| Source | Who found it: Deterministic, Model-reviewed, Reviewer or Tool followed by the tool's name. The files for tools write AI-advisory for Model-reviewed and Preview for Tool. | All problems; Needs a decision |
| Deterministic | Found by a fixed check and not by a model. The same code gets the same answer every time. | The Source column; Rules checked |
| Model-reviewed | Found by a model reading your code, or found by a fixed check and confirmed by a model. A second inspection can decide it differently. It may cite a related standard. | The Source column; Rules checked |
| Tool | Found by an outside analysis tool that ran during the inspection. | The Source column; Rules checked |
| Related standard | A published standard matched to a model-reviewed problem by topic. It is not a rule we checked. | The Standard cited column |
| Standard cited | The published standard, such as an OWASP or CWE entry, behind the rule. | All problems; Rules checked |
| Reviewed in person | Yes when a person read the problem in your code. Blank means it was not reviewed in person: the engine checked it against your files where it quotes a line of them. | All problems; Dependencies |
| Review budget | How many places a person reads in person in one inspection, set from the amount of code. Every place with a major problem and every place the review marked unsure is put before the reviewer, whatever the budget. Start here says how many places still wait for a decision. | Start here; the PDF's most serious problems |
| Engine verified | Checked by the engine against your files, without a person reading it. | How problems were grouped |
| Example from your code | A fix written for the code at one place in your repo. | Fix plan |
| Standard fix | The rule's own guidance, not written for your code. | The Fix type column |
| Tailored fix | A fix written for your code that passed our checks. | The Fix type column |
| Fix type | Whether the fix text is a Tailored fix or a Standard fix. | All problems; Departures |
| Kind | What a row is: a defect, a departure, a convention, no convention, a rule that could not be completed or a dependency advisory. Tools read it; people use the sheet it sits on. | The technical columns |
| Carried from an earlier inspection | A problem carried forward unchanged because only changed files were inspected again. The column holds the earlier commit. | The Carried from column |
| Carried from | The commit of the earlier inspection a problem was carried forward from. Blank when it was found this time. | The technical columns of All problems |
| Dependency advisory | A published vulnerability in a package you depend on. | The Dependencies sheet |
| Development-only | An advisory in a package used only for development, such as a build or test tool, and not by the running product. Its severity is lowered one level and never below Low. The original severity is still shown. It is lowered only where the lockfile confirms the package runs no install script, which is an npm lockfile of version 2 or 3. A Yarn, Cargo, npm version 1 or pub lockfile cannot confirm it, so those advisories keep their full severity. It is never lowered for a malware advisory or an advisory known to be exploited. When no rating is published for the advisory, there is nothing to lower and it stays as it is. | The Dependencies sheet |
| Status | The state the engine holds a problem in: active, carried-baseline (matched to a baseline record Cantus wrote) or waived-inline (covered by a waiver comment). Whether a tool in preview found it is in the Source column. For tools. | The technical columns of All problems |
| Row id | A short code that names one source row: one rule at one place. It is the same in every file of this package. A source row behind another row, such as a collapsed source, carries that row's Row id. | The technical columns; All source rows |
| Fix id | A code that names one fix. It matches a row of the Fix plan. | The technical columns |
| Rule ids | Every rule id behind a problem: its own rule and any rule that flagged the same place. | The technical columns of All problems |
| Review level | How closely the problem was reviewed. The data files name the same levels for programs. | The technical columns |
| Merged into | The Row id of the problem a reviewer merged this one into. | The technical columns; Reviewer decisions |
| Reviewer edited | Yes when a reviewer changed the text of this row. | The technical columns |
| Edit ids | The ids of the reviewer's edits to this row. | The technical columns |
| Standard links | The web addresses of the standards cited. | The technical columns of All problems |
| Group id | A code that names one group of problems: an area, a rule, a rule group or a fix. | The technical columns |
| Parent group id | The Group id of the group this one sits under. | How problems were grouped |
| Inherited from | The id of the group decision a decision for one place was written by. | Reviewer decisions |
| Order | The place of a fix in the plan: 1 is the first to do. | Fix plan |
| Places | How many places a row covers, each line of a file once. On All problems and Needs a decision: the places found, accepted risks included. In the Fix plan, Tasks, How problems were grouped and the tickets file: the places to do, without what the reviewer, a baseline or a waiver accepted. | Fix plan; Tasks; All problems; Needs a decision; How problems were grouped; the tickets file |
| Place list | The places a ticket names, one to a line: the file and line of each. Only in the tickets file. | The tickets file |
| Rules | The rules a fix or a problem breaks, by name. | Fix plan; All problems |
| Areas | The areas a fix touches. | Fix plan |
| Folders | The folders that hold most of a fix's places, with how many places each holds. | Fix plan |
| Reviewed by | How closely the places of a fix were reviewed. | Fix plan |
| Go to places | A link to the first place of a fix on All problems. | Fix plan |
| What is wrong | The cause the places of a fix share. | Fix plan |
| Why it matters to the business | What can go wrong for the product, its data, its users or the people who work on it, and when it starts to matter. | Fix plan; All problems; Needs a decision |
| Why it matters technically | What breaks and under what conditions. | Fix plan; All problems; Needs a decision |
| What to do | The change that makes the fix. | Fix plan; Departures; Dependencies |
| What to do here | The change to make at this place. | All problems; Needs a decision |
| File | The file a problem was seen in. | Every table of problems |
| Line | The line in the file, or whole file when the problem is the file itself. | Every table of problems |
| Repo | The code repo a place is in. | Every table of problems |
| Code seen | The lines of your code the problem was seen in. | All problems |
| Decision so far | What a reviewer has already decided about the problem. One nobody decided reads Reported by the inspection, not individually reviewed, or, when the reviewer edited it, Reviewed and edited by the reviewer, no decision made. | Fix plan; All problems; Needs a decision; Your conventions; Dependencies |
| Why it is waiting | Why a reviewer must rule on the problem first. | Needs a decision |
| Also found at | Other lines a Collapsed source of the same problem cited, and a note when the same credential name is also flagged elsewhere. | All problems; Your conventions |
| Why the severity changed | Why the severity is not the one the problem was first rated at: the rule's bound that moved it, or the reason of the reviewer who changed it. | All problems; Dependencies |
| What we checked | The thing we looked for, in words. | Your conventions; Patterns across services |
| What your code does | The convention your code follows, or the habits we saw when it follows none. | Your conventions |
| How consistently | Whether your code follows the convention everywhere we looked. | Your conventions |
| Places looked at | How many places we looked at to see the convention. | Your conventions |
| More detail | The longer explanation behind a row. | All problems; Your conventions; Not checked |
| Where the convention came from | Whether your code follows the convention or the reviewer set it, with the number of places that depart. | Departures |
| Places departing | How many places depart from the convention: the places found that Where lists, and the ones a row counts without saying where. Accepted risks are included. | Departures |
| Places checked | How many places we checked against the convention. | Departures |
| Worst severity | The highest severity among the departing places. | Departures |
| Where | The places that depart, up to a limit. All of them are on All source rows. | Departures |
| Package | The software package an advisory is about. | Dependencies |
| Advisory | The published description of the vulnerability. | Dependencies |
| Dependency scope | Whether a package ships to production (Production), is used only to build, test or lint (Development) or cannot be told (Unknown). | Dependencies |
| Fixed in | The first version of the package that has the patch. | Dependencies |
| Result | What a rule found: how many places (accepted risks included) or clean. | Rules checked |
| How we checked | What ran for the rule in this inspection: Deterministic, Tool, Model-reviewed or several of them. Deterministic, Model-reviewed means that a fixed check and a model both worked on it: each looked for problems, or the check found the candidates and a model decides which of them are real. Not checked when nothing ran. Not recorded when an older inspection did not keep it. | Rules checked |
| Alternative applied | For a rule with several accepted ways to do a thing, the way we judged your code against. | Rules checked |
| Evidence for it | The file and line that showed which alternative your code uses. | Rules checked |
| Go to fix | A link to a row of the Fix plan: the fix for a rule's problems (or the problems when no fix covers them), or the first fix of a Task. | Rules checked; Tasks |
| Ruled out by | Who ruled the problem out: the Reviewer or the Engine. | Ruled out |
| Reason | Why, in words. | Ruled out; Reviewer decisions |
| Kind of gap | What sort of thing was not checked. | Not checked |
| What | The rule, file or tool that was not checked. | Not checked |
| Why | Why it was not checked. | Not checked |
| Row role | Whether a source row is the Primary row of a problem or a row behind it: a Collapsed source (the same problem reported by a second source). | All source rows |
| Found how many ways | How many source rows share this Row id. | All source rows |
| Represented by | A link to the row that stands for this source row on the other sheets. | All source rows |
| Shown on | The sheet that holds the row standing for this source row. | All source rows |
| Decision id | A code that names one recorded decision. | Reviewer decisions |
| Scope | Whether a decision was made on one place or on a group of places. | Reviewer decisions |
| State | What the decision was: confirmed, ignored, ruled out, merged and so on. | Reviewer decisions |
| Rows covered | How many source rows a group decision covers. Blank for a decision on one place. | Reviewer decisions |
| Reason recorded | Yes when the reviewer wrote a reason down. | Reviewer decisions |
| Revoked | Yes when the decision was later undone. It stays in the record. | Reviewer decisions |
| Ruling scope | What a decision that rules a problem out or ignores it was about: This rule (only the rule it names, so other rules at the place stay open) or Whole place (nothing is wrong at the place, for any rule). Blank on any other decision and on one written before this column was filled. | Reviewer decisions |
| Carrier | A decision on a place that rules the place out or ignores it: the Row id of the row that headed the place when the decision was made. Blank on any other decision. | Reviewer decisions |
| Group | A group of problems: an area, a rule, a rule group or a fix. | How problems were grouped |
| Within | What kind of group it is: Area, Rule, Rule group or Fix. | How problems were grouped |
| Under | The group this one sits under. | How problems were grouped |
| Cause | Why the places of a fix belong together. | How problems were grouped |
| Summary | A short account of the group. | How problems were grouped |
| Reviewed with others like it | Problems a reviewer ruled on as part of a group of problems that share one cause. | How problems were grouped |
| Term | The word being defined. | Glossary |
| Plain meaning | What the word means in this package. | Glossary |
| Where you meet it | The sheets and columns where the word shows up. | Glossary |
| Sheet | A tab of this workbook. | Start here |
| What it is | One line on what a sheet holds. | Start here |
| Rows | How many rows a sheet holds. | Start here |
| Back to Start here | A link at the top of every sheet that returns you to the Start here page. | Every sheet |
| Start here | The first page: what this file is, a link to every sheet, the scorecard and the facts of the inspection. | The first tab |
| Glossary | This sheet: what every word and column means. | The second tab |
| Fix plan | One row for each fix, in the order to do them. | The What to fix tabs |
| All problems | Every problem once, with the place it was seen and what to do there. | The What to fix tabs |
| Your conventions | What your code already does consistently, and where it has no single habit. | The What to fix tabs |
| Departures | Where your code departs from a convention it mostly follows. | The What to fix tabs |
| Dependencies | Known vulnerabilities in the packages you depend on. | The What to fix tabs |
| Rules checked | Every rule we set out to check and what came of it. | The What we checked tabs |
| Patterns across services | How each service follows each rule, patterns and differences alike: violated in some places, clean, no single way, not applicable, not fully checked or not reviewed. It is an observation, so it carries no severity. | The What we checked tabs, for projects of several repos |
| Pattern | How one service follows one rule: violated in some places, clean, no single way, not applicable, not fully checked or not reviewed. A difference between services is a pattern too. | Patterns across services |
| Not checked | What we could not or did not check: rules that could not finish, rules that did not run, files we did not read. | The What we checked tabs |
| All source rows | The raw record: every row the engine produced, including the collapsed source rows behind a merged problem. This is the one sheet where a problem can be listed more than once. | The For reviewers tabs |
| Reviewer decisions | Every decision a reviewer recorded, with the reason where it is shared with you. | The For reviewers tabs |
| How problems were grouped | How problems were gathered into areas, rules, rule groups and fixes, with the counts at each step. | The For reviewers tabs |
| Technical (ids for tooling) | The grey columns at the right of every table, closed by default. Open them with the plus sign above the columns. They hold ids and codes for tools; you do not need them to read the sheet. | The right edge of every table |

<!-- glossary:end -->
