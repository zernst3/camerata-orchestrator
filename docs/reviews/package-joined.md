# Review: the client package reads like a report and says what the review table says

Reviewed: branch `brief/package-joined`, commit `09523b49f` against `b25f94f3a`.

The verdict is the last line.

Severity words in this file: a must-fix is a real fault (a false result, a lost check or lost data).

## Must-fix

### 1. A group decision still counts for a row that became high through the reviewer's own edit

**Where:** `crates/server/src/report_export/overlay.rs:633` (`settle_rows` after the edits), with
`crates/server/src/severity_bounds/settle.rs:30` and
`crates/server/src/release_gate/needs_decision.rs:96`.

**What happens:** only `settle_saved_report` writes the mark `severity_raised_when_loaded`.
`settle_rows`, which the overlay uses, raises a row and writes no mark. `raised_after` then answers
false and an older group decision counts for the row that is high now. The commit message and
`docs/TECHNICAL.md` say the opposite: "A row raised to critical or high after it was decided with its
group is asked about again."

**Failing example**, run through the real routes:

1. Two rows of one rule without a floor, both medium, in one group.
2. Decide the group: "Tech debt, planned". Both rows inherit it.
3. Change the rule of the first row to a rule whose floor is high.
4. The table shows the row as high. The held list is empty and the client export goes through. The
   package says: high, "Tech debt, planned (resolve later)". Nobody decided it as a high problem.

The same happens when the kind of a departure is changed to a defect and the ceiling of the departure
falls away (medium before, high after). Before this commit the table said medium and the package said
high, but the package at least put the row on Needs a decision. Now the row counts as decided and
stands there as an ordinary planned problem.

**Proposed fix:** let the overlay mark the raise too. When `settle_rows` raises a row to critical or
high and an edit of the rule or the kind is applied to it, set the mark to the time of that edit (the
latest of them). The time is in the edit record, so the result is the same at every load and a
decision made after the edit counts. Add both examples as tests beside
`a_row_moved_to_another_rule...`, whose row has no earlier group decision and so can't notice this.

### 2. The export refuses a file name of the client and the reviewer has no way out

**Where:** `crates/server/src/client_text/engine_words.rs:120` (`is_in_a_file_name`) and `:75`
(`LocalOwner`), read by `crates/server/src/release_gate/text_style.rs:114`.

**What happens:** the brackets count as part of a file name only when a letter, a digit, `_`, `/` or a
file ending follows at once. Other names are taken for the number of a problem. The path of a row
can't be edited, the window for client wording doesn't list it, and this check doesn't read the texts
the reviewer accepted. Ruling the row out doesn't help either: the sheet Ruled out prints the path
and the export is refused there. The package can't be delivered.

**Failing examples**, each a row at line 4 of the file, exported as a client package:

| Path | Result |
|---|---|
| `src/hw (problem 3).rs` | package made |
| `src/hw (problem 3) solution.rs` | refused, 8 places |
| `src/hw (problem 3)-old.rs` | refused, 8 places |
| `src/hw (problem 3)` | refused, 8 places |
| `non_github/a.rs` (a folder of the client) | refused, 19 places |

The first name shows that such names were thought of: the test beside it uses `exams/week 2
(problem 3).md`. A copy, a solution or an older version beside it is just as likely.

**Proposed fix:** don't guess from the next character. The check knows the names of the client: the
paths of the rows in `json/inspection.json`, as check 21 (framework claim words) already uses them.
Leave out a hit that lies inside one of these paths, and give the same list to
`without_engine_words`, so a path quoted in a text isn't cut. The fields that hold only a path or a
place (`path`, `File`, `Place list`, `also_locations`) can be left out of the check altogether.

### 3. A row the reviewer worked on is called "not individually reviewed" beside "Reviewed in person: Yes"

**Where:** `crates/server/src/xlsx_export/sheets.rs:476` (`decision_cell`) beside `:696`, and the
same words in `disposition_label` of `json/all-findings.json`. The wording is
`crates/server/src/xlsx_export/vocabulary.rs:541`.

**What happens:** a row whose title, text, fix or rule the reviewer edited, without a decision, counts
as reviewed in person. The new wording for an undecided row then denies it in the same line of the
sheet.

**Failing example:** two medium rows. The reviewer edits the title of the first and the rule of the
second, decides neither and exports. All problems prints for both:

| Reviewed in person | Decision so far |
|---|---|
| Yes | Reported by the inspection, not individually reviewed |

Start here says of the same two rows, the only ones in the report: "2 places were reviewed in person."
and further on "Reported by the inspection, not individually reviewed: 2 problems." The JSON has
`reviewed_in_person: 2` beside `not_individually_reviewed.problems: 2`.
Before this commit the second cell was empty, so nothing false was said.
Editing a title without a decision is ordinary work, so this will be seen often.

**Proposed fix:** give such a row its own words, for example "Reviewed and edited by the reviewer, no
decision made", in `decision_cell`, `place_decision`, the Fix plan and `disposition_label`. The
release rule stays as it is: a changed text is still no decision. Count these rows on their own in
`UndecidedCounts` or leave them out of it. Whether an edit should count as a decision is a question
for the owner; the contradiction has to go either way.

## Later

1. **A rescan can still carry an old group decision to a high row.** A group is decided at medium, the
   next inspection of the same project finds the same row as high by itself, and the old decision
   counts: nothing is held and the package is made. `settle_saved_report` marks only a raise that its
   own bounds make, not one between two inspections. This was so before this commit, so it isn't a
   must-fix of this branch, but it is the same lost check as must-fix 1. Proposal: when an inspection
   is added, compare each row with the same row of the one before and set the mark when it is high or
   critical now and was lower then.
2. **Words of the client are taken out of a text.** `NUMBER` (`engine_words.rs:115`) removes the
   bracket from `The heading "Homework (problem 3)" is shown twice`, although it quotes a title in the
   client's app. `GROUNDED` (`:97`) removes everything up to the end of the text when no `]` follows:
   `The label says [Grounded to earth, see plate and nothing stops the reader here. The last sentence
   matters.` becomes `The label says`. Nothing says that something was cut. Proposal: keep a number that
   stands inside quotation marks, and cut an unclosed mark only when a rule id follows.
3. **The check and the cleaner don't agree.** The check looks for `\s+`, the cleaner for one space. A
   text with two spaces or a line break in `(problem 4)` is left by the cleaner and then refused. The
   reviewer can edit the text, so there is a way out, but the message stops an export that the cleaner
   should have passed. Proposal: use `\s+` in both. The same holds for a finding that says "This check
   has not yet been added to the CI pipeline" about the client's own pipeline: it is refused until the
   reviewer rewords it.
4. **Half headlines are still possible.** `soft_boundary` (`classification.rs:856`) ends a text of over
   200 characters without a sentence end at its first line break and adds a full stop. A sentence that
   only wraps becomes "The route takes the name of the file from the request and passes it to the
   reader.", without "without any check of the folder it is in". A text that ends in a colon before a
   list becomes "...which is common here:.". Before, the first text ended in "...", so a reader saw
   that it goes on. The full text still stands under More detail. Proposal: take a line break only
   when a blank line or a list follows, and no full stop after a colon.
5. **A ticket names only the first of several problems at one place.** With two rules at one line,
   `csv/tickets.csv` holds neither the title nor the fix of the second problem, only the name of its
   rule. All problems, the CSV and the JSON hold both. This was so before this commit. Proposal: list
   the other problems in the ticket's description, as the sheet now does.
6. **A decision in the same second as the raise counts.** Times are whole seconds and only an earlier
   decision is refused. It takes a script to hit it (my probe did), because the raise happens while the
   app opens. No change needed unless the times get finer.
7. **A failed write while settling at the start is only logged.** The file stays whole, because it is
   written beside the old one and then renamed. The next start marks a later time, so a group decision
   made in between is asked for again. That is the safe side.
8. **Two planted faults no test noticed** (see the table below): the tree isn't rebuilt after a saved
   report was settled (`settle.rs`, `attach_tree` in `settle_saved_report`), and the copy of the report
   in memory loses the notes and marks (`copy_settled`). Proposal: one assertion on the tree in
   `opening_the_store_settles_an_older_file_and_saves_it_once` and one on the mark for `copy_settled`.

## Checked and found good

**Severity on save and load**

- Rows with a floor or a ceiling, departures, a rule moved by an edit, a row put back, a folder outside
  GitHub and an older saved file: the table, All problems, the JSON and the CSV gave one severity.
- A severity the reviewer set isn't moved by any limit, and a row the reviewer added isn't either.
- A row put back is held until it is ruled on, also when a floor makes it high.
- The order of decisions holds: a group decision before a raise on load doesn't count, one after it
  does, the reviewer's own severity counts, undoing that edit brings the hold back and deciding the
  group again releases it.
- Settling is stable: over two starts the second one changed neither severity nor notes.
- The file is written beside the old one and renamed, so a write that fails half way loses nothing.
- Time with 30,000 rows in an unoptimized build: 2.6 seconds to open a store that is settled already,
  the same as without rules, and 6.5 seconds for the one time an older file is settled and saved.
- The new export check found no row in any probe that it refused after a normal load.

**`rehearsal_full.inspection.entries` fell from 3318 to 3285: no problem was lost**

I wrote out the entries of both commits and compared them by field. The guess about shared titles of
tasks is wrong.

| Field | Before | After |
|---|---|---|
| `citation_label` of a finding | 117 | 79 |
| new review counts (four fields) | 0 | 4 |
| `title` of a task | 1 | 2 |
| every other field | the same number | the same number |

The fixture keeps only values with a digit in them. For 38 rows the label was "Preview check by ruff
(E722); not yet part of the CI pipeline" and is "Check by ruff" now, so it dropped out. The rows
themselves are all there: 117 findings in both, with the same `site_id`, `rule_id` and `line` in the
same order. The check's number E722 still stands in `rule_id`.

**Engineering Manager's edits**

- `CiNote` in the engine's own sentences only: right, a finding about the client's pipeline passes,
  except for the sentence in Later 3.
- `is_in_a_file_name`: right for the names it knows, too narrow (must-fix 2).
- `steady` in `both_comparisons_off.rs` drops only ids that belong to neither comparison, so the test
  still sees a comparison that ran although it was off. The 500 lines that left the fixture are those
  ids. The test passes.
- `model_stages_before_after_undo.rs` checks each change before it takes it back, and
  `text_style_tests.rs` plants each word on six kinds of file. Both notice what they are for.
- Column removal looks at every row; a column with one value stays. The CSV and JSON keep all columns.

**Joins**

- `EXPECTED_FIXTURE_TEXTS` 37 matches the tree, `conventions_table` has the optional column Also found
  at and the new column Decision so far in one order for heading and cells, and the new sentences pass
  the wording rules of both halves (the wording, vocabulary and text style tests pass).

**Faults planted on purpose**

19 faults, one at a time, against the tests of the touched areas and the three new package test files.
Without a fault all of them pass.

| Fault | Noticed by |
|---|---|
| no mark for a raise on load | 4 tests |
| mark set again when a report is replaced | 1 |
| a time that can't be read counts as decided | 1 |
| export check for severity as shown switched off | 1 |
| overlay doesn't settle | 2 |
| tree not rebuilt after settling | none |
| copy in memory loses notes and marks | none |
| draft of another inspection changed | 1 |
| settled file not saved | 1 |
| file name guard off | 2 |
| engine words not removed | 11 |
| engine words not found by the check | 3 |
| column left out although its first row has a value | 2 |
| undecided cell empty | 2 |
| partly decided place shown as decided | 3 |
| second problem at a place not named | 3 |
| added finding leads its place | 1 |
| undecided count one too low | 1 |
| group decision counts after a raise | 1 |

**What I ran**

- 2,421 server library tests of the touched areas: all pass except
  `the_gate_refuses_the_operators_home_directory_on_every_surface`. That one
  depends on the home folder of the machine: it fails in this container and passes with another one.
- `package_readable_e2e` 8, `package_same_as_table_e2e` 4, `package_says_what_was_decided_e2e` 7,
  `machine_export_dataset_parity_e2e` 5, `product_export_manifest_gates` 6: all pass.
- `both_comparisons_off`: passes.
- Click-throughs in Chrome with Typst 0.15.0: `package_same_as_table` 2 and `export_words` 2: all pass.
- About 15 scenarios of my own through the real routes, on both commits where it mattered.

**What I didn't do**

- The whole server suite. A wider run for the two unnoticed faults was stopped before its end; over
  6,000 tests had not noticed the first one, and the second had no wider run.
- A write that really fails during settling, and a rescan through the app: read in the code, or
  simulated by adding an inspection to the store.
- A look at the finished PDF page by page. Its text was only read by the tests and the export checks.

VERDICT: CHANGES
