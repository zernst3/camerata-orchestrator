Cloud review (rescan tells one story)
Head: af95d85e117c7643424f4d659ee230b5d86c8294
VERDICT: CHANGES

**Your answers to must-fixes 1 to 6 are right for all my inputs, and so is the new one about "zero violations".** Two real faults are left. One counts a problem that doesn't exist, and I overlooked it in the first review. The other is your open point 1, which is worse than "later". Both fixes are small, and I tried them.

Only the commits since `220ac332` were read, without what came in with `claude/accurate-findings`. Paths are in `crates/server/src/`. Every example is a run of mine with made-up code and a scripted reviewer. A and B are two ways of one rule.

## Must fix

### 1. Changing a README adds a problem that doesn't exist (`conventions.rs:836`)

When none of the changed files is one the rule covers, the reviewer's answer for the rule is "This check could not be run on this codebase: no web files matched this inspection's file set". That row should be dropped, because the rule had files before. It isn't dropped when the earlier inspection saw a way for the rule: `Rows::tag` calls `conventions::tag`, which makes a departure of every row of the rule that isn't about the way. After that, `earlier_rules.rs` doesn't recognize it as "not assessed" any more.

| Before | Only `README.md` changed | Package before | Package after |
|---|---|---|---|
| Six test files follow A, no problem | One new row, info, no file | "found no problems" | "found 1 problem", 1 for action, 1 Task |
| Twelve follow A and one does it as B | The same | "Found 1 place" | "Found 2 places", 2 for action |

- The next rescan keeps the row. In the first case it also takes away "The codebase consistently follows A", because a problem now seems to stand beside it. Only a full inspection gets rid of it.
- **It isn't rare.** In a project with two languages, a change in one adds such a problem for every rule of the other that has a way.

**Fix:** in `tag`, skip these rows where the rows about the way are skipped: `if row.repo != c.repo || is_info_kind(row) || matches!(row.kind, Some(FindingKind::NotAssessed(_)))`. Tried: the table is the same as before in all the cases, also after the next rescan. The test `a_rule_with_no_file_to_read_again_keeps_its_row_about_the_repository` has only the case without a way. It needs one with a way and one with a departure.

### 2. A rescan that reads no file says that the AI review did not run (`client_source/rescan.rs:149` and `report_export/coverage_gaps.rs:48`)

This is your open point 1. It is older than #1839. But it isn't only about deleted files: **a commit without changes and a new image do it too**, and so should any commit in which no file is read. Two things follow:

- **The package says something untrue.** Its coverage gaps list "acme/app, AI review (all passes): the advisory language-model review did not run". The same package says that the problems the models found were carried from an earlier inspection. The checks let it go out to the client.
- **The next rescan reads the whole repository,** for one changed file. "Rescan changes" says nothing about it. The inspection's message calls the earlier one "incomplete", which it wasn't. It costs a full inspection.

Both places take "no model was called" to mean "there was no AI review". When every file was carried on, no call was needed.

**Fix, one condition in each place:** let `report.ledger.incremental().is_some_and(|c| c.changed == 0)` count as reviewed.

- `rescan.rs:149`: `(report.provenance.audit_model.is_some() || <that>)`
- `coverage_gaps.rs:48`: `(report.provenance.audit_model.is_none() && !<that>)`

Tried: the sentence is gone, and the next rescan reads the one changed file and carries on the others.

With both fixes 495 of the 496 tests of the touched areas pass. The other one fails because of "Later" 1, which I had in the same copy: it expects the sentence that "Later" 1 changes.

## Your four questions

### 1. The must-fixes with my inputs

| Must-fix | Now |
|---|---|
| 1. Only deleted files | Your test has my three examples. The row about the way is there |
| 2. "Zero violations" beside a new problem | Gone, with and without saved counts |
| 3. The second rescan of an older inspection | "Most of the code **read again**", also in the third. Two A and seven B give "no single way" of the code read again |
| 4. Counts that may be too high | "Most of the code followed A in the earlier inspection", without "n of m". The three B nobody can place read "followed" too |
| 5. "No single way" with old counts | Gone when one way or no place is left. Otherwise it names its inspection, once |
| 6. A row joined with a higher one | Stays high |
| The new one: a problem that stands under another rule | "Zero violations" goes exactly where a full inspection leaves it out. Without saved counts it goes a little more often, because nobody knows which way the problem breaks. That is careful |

### 2. Does a new sentence say less than the rescan knows?

**Yes, one of them, but it says nothing wrong.** See "Later" 1: "Most of the code followed A in the earlier inspection" also stands where the listed places alone prove that most of the code still follows A. No severity, count of problems or decision changes with it.

### 3. A rescan with nothing changed

- **On the same commit** "Rescan changes" says that nothing changed and starts nothing.
- **On a commit without changes** the table is the same word for word. All severities and all keys that decisions hang on are the same too. That holds with one way, with a departure and with "no single way". Edits hang on the rule and the line of code, so the new sentences don't put them aside.
- **The package is not the same.** Must-fix 2 is one difference. "Later" 2 has the others.

### 4. Open points 1, 5 and 6

- **Point 1 is worse than "later":** must-fix 2.
- **Point 5 is "later".** It is about the command line only. "Rescan changes" has the note.
- **Point 6 is "later".** It can show a kept problem as high where a full inspection says medium, mostly at the first rescan of an older inspection. It never shows one too low. But a client could see a problem go up although its file didn't change, so do it before older inspections are rescanned for a client.

## Later

1. **"Followed in the earlier inspection" appears more often than it has to.**
   - With 40 places of A, ten of them listed, and one of B, any changed file makes the sentence of the departure uncertain. Ten listed places in unchanged files against one is already more than two thirds. **Fix:** in `way_sentence`, say "follows" when the listed places of the way are at least two thirds of them and all places of the other ways together. Leave out the numbers as now. Tried. The test for the 40 A and 13 B then has to expect "follows".
   - A new image counts as a file that is gone (`rescan.rs:693`), because it isn't among the files that are read. **Fix:** also ask whether the file is still on disk. Tried.
2. **The package of a rescan has less than the one before it.** The way that was chosen for a rule with its evidence is missing on the sheet "Rules checked", and so is "Checked 17 of 19 files". Neither is carried on. This is older than #1839.
3. **The second rescan always says that notes were set aside** (`rescan.rs:815`): "The last full inspection has them", also when there were none. It is only in the notes for the owner. Say "may have" or carry the number on.

## How this was checked

- Run on the head: my earlier examples and new ones at the level of the rows. Then eight whole runs from the inspection to the second rescan: two kinds of repository, each with a commit without changes, an image, an unrelated file and a README. For these I compared the packages.
- Run with the fixes: the same eight and four more with "no single way". The tables didn't change in any of the 12. A package with "no single way" can't be released without a decision, so for those four I compared only the table.
- Not run: the whole test suite, the app's screens and anything a model would do. Nothing in the author's branch was changed.
