# Review: the client package reads like a report and says what the review table says

Reviewed: branch `brief/package-joined`, commit `09523b49f` against `b25f94f3a`.

This file is written in pieces. The verdict is the last line.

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
falls away (medium before, high after). Before this commit the table showed medium in both cases, so
the export check of undecided highs is lost here for the first time in a way the reviewer can see.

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
the reviewer accepted. The package can't be delivered.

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
