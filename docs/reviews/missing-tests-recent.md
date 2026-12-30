# Missing tests in the newer code

**This page speaks only of the parts that it names.** They are a part of what landed since December 22 (`1ea24c73f` to
`436a2a49b`): the list of the brief, in its order. In the rest I looked for nothing, so nothing here says that it is held.
"Not looked at" below names it.

Looked at: in `checks` `text_fit` and `extract`; `secrets`; in `server` `two_ends`, `xlsx_export`, `report_export`,
`scan_ledger`, `dep_audit` and `feature_gate`; in `ui` the buttons that landed and 29 files of the
cockpit (in `scan`, `tree`, and the Engine Check, the history of inspections, the export words and the review shell).

**How the gaps were found.** A small tool outside the repository put a switch at each condition, comparison, number
and statement on the changed lines, so that one build holds every change. For each I noted which tests reach it, turned
it on and ran those tests. "Not held" below means: this change was on, and every test that reaches it passed (or none
reaches it). Most new tests were run once more against the same switches. No rule, severity, default, switch or sentence
that a client reads was changed, and no model was run.

## Bugs found and repaired

Each in its own commit, with a test that failed before.

1. **A list built in a class** (`checks/extract/python_program`). In Python a comprehension in a class body does not see
   the names of the class, only its first list does. The reader gave it the name of the class, so a call or a value was
   followed to the wrong place. Checked with a real Python.
2. **A getter behind a regular expression** (`checks/text_fit/exec_receiver`).
   `const N = { a: /x/, get a() { return cp; } }; N.a.exec(command)` runs the command. The reader took `N.a` for the
   regular expression, and the row was dropped as a search. The same with a method. It compared the whole text of the
   method with the key and not its name.

## What was not held, and is now

### What a client reads: workbook, tickets, report

`server/xlsx_export`, `server/report_export`. The change that no test noticed:

- A package whose fixed version could not be read was printed as "(no patch yet)".
- The note "in the earlier inspection" was missing.
- The heading of a convention did not say that places depart from it, or it counted those of another repository.
- A rule that could not finish was printed as "Clean" when the run had no record of it.
- "Clean where it applies" became "Clean", and the area of an unfinished rule that nobody selected did not count as a gap.
- Two compared places stood on one line, and a place was named as "also affected" by itself.
- In the text of a Task ticket: the general advice came twice, the compared places, the line about the client or the
  list of places was missing. A question with a fix of its own lost it.
- Joining rows lost that one of them was escalated, or its urgency. Decisions that differ were printed as one, and the
  effort of closed problems counted with the open ones.
- "problems" stood where "rules" belongs. Two equal "other problems" were both listed.
- Our own preview check was called an outside tool.
- A ticket that waits for the client did not say so.
- In the dependency file and the ticket file the newest columns were not last, so a file read by position shifts.
- Advice fitted to the project: a list was joined without its last word, a sentence was cut until nothing was left, a
  bracket in code counted as one in prose, a part of a name counted as the name, `.NET` was found in `ASP.NET`.
- A decision was lost when the export uses the shorter name of a repository. No test ran that line at all.
- The kind of a file, a line of a failed pass, the list of rules that were switched off, the caution beside "no
  problem", and results kept from an older package.
- Why a problem stands where it does: "Something else has to be true first" and "The review was not sure of it".
- Which note of a tool is left out because a line already says it: one of another repository or tool went too.

### What is lost or kept

`server/scan_ledger`, `server/dep_audit`, `report_export/overlay`:

- A rule left out for lack of time was forgotten, and so were parked rules and rules that were switched off.
- Joining two records did not forget what was worked out before the join, and kept one reason for two.
- A judgment carried over from an earlier run did not say from which one, was given to a rule of the wrong kind, or stayed
  after its files were read again.
- An advisory of one package was used for another. The spelling of names in each registry, a range without a start, an
  open range, the first number of a version, the platform of a gem, and the scheme of a requirements file.
- A correction of a saved package was stored without its fix.
- A row raised by hand lost its time, its mark or its reason. When a group is split: the notes and the exceptions
  stayed behind, the empty group stayed, or a group kept a name that belongs to another rule.

### What is reported: readers that call a row correct

`checks/text_fit`, `checks/extract`, `secrets/own_name`. A mistake here takes a finding away without a word.

- Secrets: when a value looks issued, is a reference (`${NAME}`), the address of an error service, a public page, a
  label or a placeholder; another long value on the same line; the text of a key, the 40 letters of a cloud key, a text
  joined from parts, a key in an address, a setting that turns the check of certificates off.
- Logs: which names hold a secret, a measured value, the id of a session or a cookie, the start of a key.
- Commands: the receivers that are no shell. With one condition less, these would pass for a regular expression or a
  database: a parameter with a default, a name set by a loop, an entry of a changed object, a second entry under the
  same key, a renamed import, a method of a prototype.
- SQL: where a value comes from, the lists it is checked against, the tags of templates. In each, what is fixed stands
  beside what only looks fixed.
- JavaScript and Python conventions: `const`, `var`, `==`, `any`, `!`, the rules of hooks, a test that is switched off
  with and without a ticket, a broad `except`. Which statement a comment speaks for.
- Own names in a key: which bytes of a line are code, the cut of a very long line, the shape of a host and of a model
  name, the path of a state file.
- `extract`: a route that is only compared makes no row. `.value` of a plain value, the file of a package, the first
  parameter of a method.

`server/two_ends`, the question of the brief: of 247 changes, its callers in `app_server` and `app_database` noticed
196, and 20 more in part. Nothing noticed 31: 21 ran without a failure and 10 lines were reached by no test. They were in
what an answer says, the evidence beside it, the rows, the sheet, the spelling of a name and the order of files. Its own
tests hold them now. `server/feature_gate` had no gap.

### Screens and buttons

Of the 80 buttons, keys and boxes that landed, 36 were pressed by no quick test, and 24 of those by no click-through
either. Now each of the 24 has a quick test that presses it and looks at what is written or shown:

- A stopped run: Approve, Amend and Reject. The project memory: Approve, Archive and Delete.
- The history of inspections: the search, both lists, Clear and Load more ask the server for what they say.
- The window over the texts that sound like a certificate: both Close buttons and Escape accept nothing. Escape and Cancel
  leave the text box, "Accept" takes one text, and Save is off for the same text or an empty one.
- The strip and the old lanes (the tabs, their keys), "Change" beside the line, both "Needed me" boxes, the filters of the
  table's toolbar, Enter in the address of a repository, the menu's Stories, Routines and Design.

And in the code behind the screens, no test noticed when

- a decision, an undo or a decision on checked rows was refused after another inspection was opened, and nobody was told;
- a held finding was ruled on and the place beside it refused: the form stayed open and a second press wrote it twice;
- a half typed text was thrown away when a filter hid its group;
- a card of the Engine Check stayed locked after a refused Yes, or offered no row to merge a duplicate into;
- a group decision that waits was taken back elsewhere, or gave way, without a word;
- the mode, the limit or another choice of a run was forgotten when the project became known;
- the Rescan card said nothing of a run that failed;
- the business reason of a group was written where the technical one was edited (no test had ever pressed that Commit);
- a refused "now" or "later" on a row of tech debt was not said.

## Not looked at

These have newer code too, and I did not try one change in it, beside the few of the first review (below). The brief did
not name them. **Whether a test would notice a mistake there is not known.** The first review tried 19 changes in some of
them, and 5 went unnoticed; so gaps like those on this page are to be expected.

- `checks`: `firebase`, `ai_app`, `query_grammar_injection_checker`, `weak_randomness_checker`,
  `one_import_path_checker`, `dead_code_checker`, `clone_rules`, `needless_complexity_checker`, `shared_constant_checker`,
  `state_shape_checker`, `resource_lifecycle_checker`, `effect_cleanup_checker`, `handler_no_db_checker`,
  `import_boundary_checker`, `strict_layering_call_checker`, `ai_reviewer_injection_checker`, `react_hooks_lint_checker`,
  `system_map`, `ui_dates`, `integration`, `database_calls`, `test_assertion_checker`, `python_testing`, the shared parts
  (`ends_*`, `arch_*`) and every other module that no list here names. `supabase` came after this page and has
  [its own](missing-tests-supabase.md).
- `checks`, with another session: `client_server`, `app_database`, `tool_ends`, `message_ends`, `setting_ends`,
  `schedule_ends`, `stored_ends`.
- `server`, what decides or changes a row: `ai_audit` (with `agent_finder`), `app_server` and `app_database` (only as
  callers of `two_ends`), `onboard`, `reinspection`, `rule_fit`, `conventions`, `scan_tools`, `runtime_audit`, `vuln_intel`,
  `reconcile`, `decisions`, `edits`, `suppression`, `severity_bounds`, `possible_false_positive`, `possible_duplicate`,
  `junk_finding`, `engine_check`, `engine_discard`, `consensus`, `dep_upgrade_groups`, `tool_row_groups`.
- `server`, what a client reads or what stops a package: `release_gate`, `export_recheck`, `client_wording`, `client_text`,
  `heading_rule`, `rated_text`, `integrity_gate`, `enforcement_ledger`, `remediation`, `files_in_notes`.
- `server`, the rest: `client_source`, `add_by_url`, `run_store`, `run_import`, `run_plan`, `review_tree`, `review_view`,
  `scan_cache`, `scan_mirror`, `inspections`, `routes`, `cost_cap` and every other module that no list here names.
- `ui`, beside the buttons: everything outside the cockpit. In the cockpit `rules`, `uow`, `viewer`, `stack`, `queue`,
  `site_detail`, `table`, `palette`, `runs`, `live_run`, `export_gate`, `decision_cards`, `remediation`, the settings, the
  list of projects and the smaller screens; in `scan` the rescan, the figures of cost, the choice of repositories and the
  panels before a start.
- Whole crates: `ui-core`, `api-types`, `cli` (with `prove_rule` and `run_compare`), `rules`, `llm` and every small crate
  that no list here names.

In this order I would go on: what stops a package, then `ui-core`.

## Still open

- **Checked readers.** About a third of the changes in `text_fit` and `extract` that no test noticed, and of those in
  `secrets`, are still not noticed. Almost all are a number or a boundary that is off by one (how many letters, lines
  or steps). In the rest, a few lists of SQL parts and of names in Python programs.
- **Report.** The place of a few lines in the workbook (column widths, order of equal rows), the order of equal groups
  in the PDF tables, and when the tree is built again after a correction.
- **Screens.** Reached by no test in my recordings: the retry after a failed proposal while an inspection is taken up
  again (`scan/onboard`; a click-through does press it, `clickthrough_crash_resume`, but no quick test), a refused second save
  of a package (`scan/exports`), another inspection that comes up under an open table (`tree`), an undo that is done by half (`tree`)
  and three lines of the command palette (`review_shell`). In the queue of decisions that wait
  (`scan/decision_desk`), many statements that ask for one more reading are not noticed one by one, for another reading
  comes anyway. For the changes behind the screens I ran the quick tests on 14 files, up to `scan/queue_reread`, and not
  the click-throughs. For the rest I know only which test reaches what.
- **Smaller weaknesses, all on the safe side.** The readers call these open though the value is fixed: `"x " * n` within
  a joined text, a key written as `['a']`, an entry set on a fixed object from outside, a column name that went through a
  variable in psycopg.

**A weakness that I did not repair, because no wrong row comes of it.** A file's own `class Date` in TypeScript is not
seen as declared (`checks/text_fit/sql`). `` sql`... ${new Date(req.query.b)}` `` with raw text in that class is then
called open, not a fault. The row stays.

## What was run

Format, clippy with `-D warnings` over the workspace and over `ui` with its two extra features, the check for early reads
in click-throughs, the check for personal paths, and all quick tests of `checks`, `secrets`, `server` and `ui`. Of those,
30 failed here:

- 28 only because this machine works as root, where a folder cannot be locked. They pass as an ordinary user.
- The count of fix texts in the tests (40, now 41), which one new test changed. Repaired, and run again.
- "Every file in `docs` is registered": this page was not. `reviews/` now stands in the list of folders that the chat does
  not read (`chat/registry_build.rs`). **The page and that line belong together:** leave both out, or take both.

Of the click-throughs, on the finished branch: the crash and the resume, the inspection without a key, the package and the
fix tier. All pass. The others ran only in my special build (with switches for the changes): all passed there but one that
needs a folder root cannot open. Not run for real: Semgrep's live tests (it is not on this machine) and everything with a
model.

## After the first review

- **The page** now says what was not looked at.
- **A getter behind a regular expression, one spelling further.** With `get 'a'()`, `get ['a']()` or `'a'()` the row was
  still taken for a search and dropped. Any name that is a text or is worked out now leaves the row, as for a pair.
- **Seven changes that the review found unnoticed** are held now, each tried again: the rights of a project's own role on a
  table without Row Level Security (a critical fault became a question), "the body of that one shows none" about a function
  that no file defines, a second condition beside a check, a runtime row without its rule in the ledger, "problem 3" within
  a quoted text, "Open" on an inspection that cannot be opened, and a second start of an inspection while the first one is
  sent.
- **Left as it was:** the three further readings of the table after an answer (`scan/decision_desk`, `scan/queue_reread`), as
  said under "Still open", and the tests that find a button by its number. A new button before those makes them fail, not
  pass; the few buttons without a mark could get one when somebody changes that screen.

Run after these changes: format, both clippy runs, both check scripts, all tests of `checks`, and in `server` and `ui` the
tests around what changed. Not run again: the other tests of `server` and `ui`, and the click-throughs. Outside the tests
only the getter changed.

## For the owner

**Advice that loses its meaning when it is cut to the project** (`server/report_export/fix_fit`). It changes what a
client reads, so I left it. I printed every text of the library for four kinds of project and read the ones that are cut.
Two are wrong:

| Rule, project | Printed now | Better |
| --- | --- | --- |
| `arch-parallel-independent-1`, Ruby | "... together and wait for all of them: in Ruby." | "...: one thread for each call to an outside service, read with value, in Ruby." |
| `sec-no-raw-sql-concat-1`, Django | "... `db.query(...)` in node-postgres, Django." | "...: `cur.execute('SELECT ... WHERE email = %s', (email,))` in Psycopg and Django." |

The cause is the same: an item that has a comma or "and" of its own is taken for two items. A made-up sentence shows it as
well: "Load it with `filter()`, `count()` and `sum()` in Django, or `reduce()` in TypeScript." becomes "Load it with
`filter()`, `reduce()` in TypeScript." Where an item cannot be told apart, the whole sentence as it was would do no harm.
