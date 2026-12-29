Cloud review (Depends on a check 2: the stored check, the answer, the package)
Head: 44c29087d56901b08fc5330b5776070cce5b8033
VERDICT: CHANGES

Reviewed: the whole difference to `a03247d9eb` (piece 1c). The approved sentences a to m are in the package word
for word, and the ordinary way works from the form to the ticket. Three faults need a repair: two block the
export for ordinary questions, and one lets a wrong severity reach the client.

## Must fix

1. **Two rows of one Fix with the same question and a small difference block the export.**
   `crates/server/src/release_gate/checks_check.rs`, `ticket_problems`.
   - Scenario: two findings of one Fix, both high until checked, both with the ready question. On the second
     one the reviewer changes "How to check it" or what an answer means. The export is refused with "the
     ticket states 2 checks and the rows of its fixes have 1". Nothing a person can press explains or
     solves this.
   - Why: the ticket has a paragraph for each different check (question, way to check, answers and severity,
     `gathered` in `report_export/checks.rs`). The gate counts only question and severity.
   - Smallest repair: count the same thing as `gathered`, the whole check and the severity. `pdf_problems` in the
     same file already says that such checks are two entries. Tests: other answers, and another way to check.
2. **A question with code marks blocks the export.** Same file, `pdf_problems`.
   - Scenario: the question has a name in backticks, for example "The finder did not see `loadOrders`". The form
     itself puts such sentences in, because it takes over the finder's own words. The export is refused
     with "the list has a check, or a severity, that no row of json/all-findings.json has".
   - Why: the text for the PDF loses the backticks, and the row's text keeps them.
   - Smallest repair: clean both texts in the same way before they are compared. Test: a question with backticks.
   - Dashes, quotes, several lines, lists, links, Japanese, a leading `=` and very long texts went through.
3. **An undo that stops half way leaves a wrong severity, and the export goes out.**
   `crates/server/src/checks/write.rs`, `undo_check` and `undo_answer`; `checks/standing.rs`, `standing`.
   - The undo takes the decision back, then the severity, then the check. When the second or the third write
     fails, or the app ends in between, the message says "The row says what is missing and offers to
     finish it or to undo it. The export waits until then." Neither is true.
   - Scenario A: a medium finding is set to low until it is checked. **Undo**, and the write of the severity
     fails. The row then has no check and no decision, and it stays low. The package goes out with "Low" and
     "Severity set by the reviewer".
   - Scenario B: a high finding is answered with "No: medium". **Undo the answer**, and the write of the check
     fails. The row is high again, still counts as answered, and the package says "High" with "Checked: No"
     as the reason.
   - Smallest repair: write into the check first that it is being taken back, and let `standing` say
     `Unfinished` until the undo is complete. The row then has its two buttons and holds the export, as the
     message says. Test: let each of the three writes fail for both kinds of undo, start again, and look at
     the row and the gate. A second undo with the same ids repairs both scenarios today, but nothing on the
     screen offers it.

## Later

1. After **Undo the check** the keyboard is on nothing: the button is gone, and the arrows do nothing until a
   click into the table. After **Save** of an answer it is right.
2. A finding whose check was answered with "no problem" keeps the words "The severity depends on a check."
   under "Why the severity changed" in `false-positives.csv`, `false-positives.json` and the sheet All source rows.
   The answer stands beside it, so it is not hidden, but the sentence is no longer true.
3. Half an answer (who said it, note) is gone when another row is picked. The other forms of the pane do the
   same on this branch. The list of kept texts on the navigation branch should take this form in too.
4. **Undo on a very large group is slow.** In a debug build 1,000 rows take 21 seconds and 4,000 rows 256
   seconds. The time grows with the square of the number. Saving the same 4,000 takes 1.3 seconds and an answer 11.5.

## For the owner

- In the files for tools (`all-findings.csv`, `all-findings.json`, `inspection.json`) a finding with an open check
  has `disposition_label` "Confirmed by the reviewer (recommended: First)". The open check stands on the same row
  in its own field `check`, as the design says. Somebody who reads only the label takes the finding for
  decided. The workbook says "Confirmed, depends on a check". The same words could stand in the label.
  That changes a text a client reads, so it is not mine to decide.

## Does an open check ever read as decided?

Not in the workbook, the tickets and the PDF data. All problems, Fix plan, Tasks, Start here and All source rows
say that it depends on a check. The files for tools: see "For the owner". The names of those who wrote or
answered a check are in none of the files.

## How I checked

- Read the whole difference, server and screens.
- **Probes against the server** with real packages: 24 kinds of question text, pairs of checks on one Fix, answers with
  "no problem" and with a severity, a check on a group after one on a single row, a severity by hand before and
  after, saving twice, two answers at the same time (one is refused), undo in both orders, every write that
  fails in every undo, using a check again after a changed finding, merged rows, 1,000 and 4,000 rows.
- **10 click-throughs of my own**: a refused and a lost answer (what is typed stays), two quick presses (one answer),
  the next row's form while the first is saved, an answer given in another window (refused and said), a refused
  undo, a group with a refused save, an answer for all of its rows, a trip to another group with half a question.
- **The author's click-throughs** for this piece pass, except `a_check_is_written_undone_as_one_answered_and_said_in_the_package`.
  It waits for the word "Undone.", which goes when the row is back. The next commit on the branch (`5c734a768`)
  repairs the test.
- **The server's tests** for checks, the release gate, the report, deleting and importing pass (1,876), one of them
  excepted: `refetch_inspected_commit_checks_out_detached_sha` wants 10 GB of free disk, and my machine had 9.2.

Not run: the unit tests of the screens and Clippy on this head, breaking the code to see whether the tests notice,
a rendered PDF, and macOS.
