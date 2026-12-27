# Cloud review (client package)

Head: d503792854088cd8c1d9a48943a3e337d86c857e

VERDICT: CHANGES

Second look: only what changed since 09523b49f. The three must-fixes of the first review work for
every example I gave then. Two gaps are left, one in the first and one in the second. Both are small
to close.

## Must-fix

### 1. A group decision made at high still counts for a row that the reviewer's edit makes critical

**Where:** `crates/server/src/report_export/overlay/raised.rs`, `last_raise`. It compares only "critical
or high" with "lower" (`is_major`), so a step from high to critical is no raise.

**Input**, through the real routes:

1. Two rows of one rule without limits, both high, in one group.
2. Decide the group: "Tech debt, planned". Both rows are decided.
3. More than a second later, move the first row to a rule whose minimum is critical.

**Result:** the table shows the row as critical, the held list is empty and the client package is made.
It says critical, "Tech debt, planned (resolve later)". Nobody decided the row as critical.

The other two ways to raise a row treat this step as a raise. With the same two rows, decided the same
way, a next inspection that finds the first one critical holds it and refuses the package: "Its
severity was raised after it was decided with its group" (`mark_raised_since`, and
`settle_saved_report` when a saved inspection is loaded). So the same row is asked about or let through
depending on who raised it.

**Proposed fix:** compare the severity rank after each moment instead of the yes or no. A moment counts
as a raise when the row is critical or high after it and was less severe before it. Test: the example
above, beside `a_group_decision_does_not_cover_a_row_a_later_rule_edit_made_high`.

### 2. A dependency file in a folder with such a name still stops the export

**Where:** `crates/server/src/release_gate.rs`, `text_style::client_paths(&documents)`. For the finished
files the check takes the client's names from `json/inspection.json` alone. The PDF also lists the
dependency files that were checked ("Dependency files checked: 1. ..."). Their paths are not in that
file.

**Input:** a project with one ordinary row and one checked dependency file without an advisory.

| Dependency file | Result |
|---|---|
| `non_github/package-lock.json` | refused, PDF page 5 |
| `homework (problem 3) solution/package-lock.json` | refused, PDF page 5 |
| `homework (problem 3)/package-lock.json` | package made |
| each of them, with an advisory of its own | package made, the path then stands in a row |

It is the second must-fix of the first review with a smaller reach: such names are rare, but the
reviewer can't change this list and there is no other way out, so the package can't be delivered.

**Proposed fix:** put the paths of the checked dependency files into `json/inspection.json` under a
`path` key, so that a later check of a finished package knows them too, and take the names from there.
Test: the first two lines of the table.

## Later

1. **A decision that was rightly made is asked for again in two rare cases.** (a) The reviewer's rule
   edit made a row high, its group was decided after that, then the next inspection finds the row high
   by itself: it is asked about again, because the comparison reads the saved severity (medium) and not
   the one the table showed. (b) High and decided, medium in the next inspection, high in the one after.
   Both err on the safe side and one decision settles them.
2. **A text that names a file no row is about.** `The caller in src/hw (problem 3)-old.rs` prints as
   `src/hw-old.rs`, a file that doesn't exist, and a text with `non_github/a.rs` is refused (the text
   can be edited, so there is a way out). The same happens when the file's only row was discarded:
   `names_of_files` reads the findings and the conventions, not `discarded`.
3. **A file that is called exactly `(problem 3)`.** The export is refused where its name stands beside
   something else on the line: `csv/tickets.csv`, column Place list (`(problem 3):4 src/a.rs:4`), and
   the PDF's list of files that were not read.
4. **`hold` checks no word boundary.** With a client's file `non_github/a` a text with
   `non_github/app`, our own name for a repository, is let through. It needs such a folder and a file
   whose name is the start of a repository's name.
5. **Rows moved to a group of their own** read "Reviewed and edited by the reviewer, no decision made",
   and the glossary adds "changed its text or another detail of it". Moving 40 rows at once says this 40
   times. It agrees with "Reviewed in person: Yes", which such rows had before.

## Answers

**1. The three must-fixes.** Done for my examples. A row that a rule edit or a kind edit makes high is
held and a decision made since counts. The five file names of the first review and `(problem 7)/a.rs`
are printed in full. An edited, undecided row reads "Reviewed and edited by the reviewer, no decision
made" in every file and is counted apart.

**2. New ways to be wrong.** I built 3,000 made-up inspections of six rows, each with up to nine random
steps: rule and kind edits, edits taken back, rulings on a standard, replaced and withdrawn. After each
step I noted what the table shows and compared the last step from lower to critical or high with the
mark of the new code. All 1,170 rows that had been raised had the right moment, and no row had a mark it
shouldn't have. This ran on the overlay itself, not through the routes. The only difference is the step
from high to critical (must-fix 1). Through the routes: raised, lowered by a second edit, decided and
raised again is held, and one more group decision settles it. A decision on the row itself still counts
after a raise, as designed.

Client paths excuse almost nothing they shouldn't. With files called `a (problem 3)`,
`(problem 3)/x.rs` or `The value (problem 3)`, our own `(problem 3)` after "schema", "data" or "The
value" is still taken out. A number after a quoted word, or between two apostrophes, is taken out too.
Only a number inside quotation marks stays, as designed. The one case that slips through is Later 4.

**3. Later 1 to 4 and 8.** The new comparison between inspections holds a row that was medium and
decided, is missing in one inspection and comes back high. It doesn't ask about a row that was decided
at high and is missing once or stays high. For the cases that are asked again see Later 1.

**4. Counts.** I exported one project with two rules at one place of which one was edited, a split, an
edited advisory, an edited convention and an unsure row that was edited and confirmed. JSON, Start here,
the PDF, the sheets and the csv files agree: 2 problems, 1 advisory and 1 convention edited and not
decided; 2, 1 and 1 not individually reviewed; 4 places reviewed in person; 4 waiting. The release
gate's own recount accepts them. The table and the strip were not changed by these commits; I compared
their rows and held list through the routes and did not open the screen.

**Tests.** 651 of the 652 library tests I picked for these parts pass. The one that fails needs a file
that can't be deleted, which this container, running as root, can't give it. `package_same_as_table_e2e`
(11) and `package_says_what_was_decided_e2e` (9) pass.
