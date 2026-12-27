Cloud review (inspection after the fixes)
Head: 47f5f1fd0659071015ddbc749177da3c1531cd4f
VERDICT: CHANGES

**The cases of my eight must-fixes are solved, and each has a test that fails without its fix. But a problem can still come out as "Fixed" in new ways, and the package's dependency advisories make the counts differ again.** Seven points are left. All are small, and I tried a fix for the first six. With the switch off nothing changes.

Paths are in `crates/server/src/reinspection/after_fixes/` unless they start with another folder. Every example is a run of mine with made-up rows. "Full sentence" is "every critical and high problem in the original report is fixed, and the changed code shows no new ones".

## Must fix

### 1. The check says "still there", and the problem is "Fixed" (`statuses/verify.rs:367`)

For a removed file `doubt` never looks at the direct answer.

- **Example:** `package-lock.json` is removed and `yarn.lock` is new. The original row is `left-pad@1.0.0`. The dependency check runs again and answers `StillPresent`.
- **Result:** "Fixed", "The file was removed." and the full sentence. The same happens with any row of a check without a model, and with an answer of the AI review.
- **Fix:** at the start of the `if removed` branch, give a doubt when an answer for this place says `StillPresent`. Read it from the evidence, because `answer` turns an AI answer about a removed file into `CannotTell`. `CannotTell` itself should not count here: a run answers that for every removed file.

### 2. Code that was moved is hidden by another problem's report (`statuses/verify.rs:180`)

The search leaves out every line that was matched to a delivered place with the same code, whatever its rule.

- **Example:** rule A at `src/a.ts:10` and rule B at `src/a.ts:11` quote the same code. The block moves to line 90. The later inspection reports only rule B there. Both direct checks say "gone" for the old place.
- **Result:** the problem of rule B is "Not confirmed", and the one of rule A is "Fixed". The code of A stands at line 90.
- **Fix:** leave out a reported line only when its report has a rule in common with the wanted place (`same_rule`). The lines from the map (line 175) can stay as they are.

No test notices when line 180 is taken out, so the new rule needs one for each side.

### 3. A comment nearby makes untouched code "Fixed" (`statuses/verify.rs:384`)

`code_unchanged` is false as soon as anything changed within three lines.

- **Example:** the only change is a new comment two lines above the faulty line. The answer says "gone" and quotes the faulty line itself.
- **Result:** "Fixed" and the full sentence.
- **Fix:** also give `CodeUnchanged` when the map still has the line (`Target::At` with a `line`) and the answer's quote contains the original code. Such an answer proves nothing. A guard above the line still counts as a fix, because the answer then quotes the guard.

### 4. Moved with a new variable name, while the old file stays (`statuses/verify.rs:407`)

A new report of the same rule in a changed file gives a doubt only when the old file was removed.

- **Example:** a critical query in `src/a.ts:10` moves to a new helper file `src/n.ts`, with `term` renamed to `word`. `src/a.ts` stays. The later inspection reports the same rule at `src/n.ts:1`, this time as medium.
- **Result:** "Fixed" and **the full sentence**, because the new report is only medium. With a critical report the first half still stands: "every critical and high problem in the original report is fixed."
- **Fix:** do this check for every place, not only for removed files. `FileRemovedSameRule` then needs a second sentence without "The file was removed". The owner can still settle it.
- The test `short_code_identifies_nothing` (`statuses_tests.rs:316`) expects "Fixed" for such a case: `run()` moved to a new file and was reported there under the same rule. It has to change.

**NEEDS EM:** this has a price. One truly new problem of a rule sends every fixed problem of that rule to the owner. I recommend it, because the design already does so for removed files. A narrower rule would be to count only reports in lines that are new since the original commit.

### 5. Short code that moved down in its own file (`statuses/verify.rs:396`)

- **Example:** the row quotes `eval(x)` (7 characters). The line moves from 10 to 40 in the same file, and the direct check says "gone" for line 10.
- **Result:** "Fixed" and the full sentence.
- **Fix:** for code of 1 to 7 characters, search the place's own file. Leave the other files out, as the design says that short code identifies nothing there.

### 6. The second rule of a row was off (`statuses/verify.rs:345`)

`rule_doubt` looks only at the rule of the place. A row can stand for more rules (`also_rules`), and `same_rule` does use them.

- **Example:** the row has `ACME-SQL-1` and also `ACME-INJ-2`. The later inspection had `ACME-INJ-2` switched off.
- **Result:** "Fixed".
- **Fix:** go through `row.also_rules` too, both for a changed rule and for one that wasn't completed.

### 7. The counts differ when the package has dependency advisories (`facts.rs:132`)

- **Example:** a package with four problems and one advisory of high severity. The package counts **4** problems (2 critical and 1 high) and says that advisories are "listed separately". The report after the fixes counts **5** "in the original report" (2 critical and 2 high).
- `same_counts` in `crates/server/src/reinspection/delivered.rs` compares only the findings. Its comment says that the report starts from "the client's own number of problems", which isn't so here. The gate doesn't notice either.
- **Fix:** keep the list of the row in `ProblemStatus` and count advisories apart, as the package does. Or name both: "5 in the original report (4 problems and 1 dependency advisory)".

I tried points 1 to 6 together in a copy. Every example became "Not confirmed". Of the 260 tests of `reinspection` only the one named in point 4 failed. Each point alone:

| Point | Tests that fail |
|---|---|
| 1, 2, 3, 6 | None |
| 4 | `short_code_identifies_nothing` |
| 5 | The same one, because my trial searched all changed files. With only the own file it should pass. I didn't run that |

## Later

1. **What a text search can't find.** Each gave "Fixed" with the full sentence, when the later inspection reports nothing at the new place:
   - The row quotes three lines, and only the faulty one moved.
   - A formatter broke the moved line into several (`db.query(` and so on). Comparing without any spaces would find it.
   - The row's quote has a masked secret, and the file's text was handed in unmasked. Mask the text the same way before searching.
2. **"The same code is in src/a.ts."** also comes when the old line was kept as a comment. That is safe, and the owner can settle it.
3. **The sister branch has the same idea in another form.** `claude/inspect-changed-code` marks an answer with `old_code_unchanged` when the old code still stands there. Whoever connects the two should hand that mark over, so that point 3 above has one rule and not two.
4. The six open points in the design are named rightly. I agree that the first three have to be done before the first real run.

## My eight must-fixes

| # | Now |
|---|---|
| 1. Moved code | The five cases of the table are solved. New ones: points 2, 4 and 5 |
| 2. Untouched code | Solved for code with nothing changed around it. New one: point 3 |
| 3. A rule that was off or failed | Solved, also in the claim and the gate. Left: point 6 |
| 4. Report replaced after the statuses | Solved. `/review` and `/report` answer 409, and `GET` says `outdated`. The hash is the same after a restart |
| 5. A reason about another file | Solved. The page names the place |
| 6. Counts | Solved for findings: an accepted row beside an open one, three rows at one place and a ruled-out row among them. Left: point 7 |
| 7. The wrong package | Solved. An inspection whose last package has no kept rows is refused |
| 8. A damaged package | Solved. Missing fields, missing rows and another package's hash are refused, and nothing is kept |

Later points 1, 2, 3, 7, 8, 9 and 10 of the first review are done as the author says.

## The switch

**With `inspection_after_fixes` off nothing changes.** A client package, an internal one and the saved inspection are the same as on `feat/audit-report-export` at `2f70cff57` (5,064 lines). The only differences are the build's commit and the hashes that follow from it. The routes are refused.

## How this was checked

- Read: the change since the first review in `reinspection`, `inspections.rs`, the export test and the design.
- Run: 25 made-up cases for the statuses and 7 packages for the record. Two of the seven were refused by the release gate before the record was made, so they say nothing.
- Broken on purpose: 36 places, among them those my first review found without a test. **35 were noticed.** The one that wasn't is line 180, see point 2.
- 1095 tests of `reinspection`, `inspections`, `release_gate`, the switches, the routes and the exports: all passed, with the pinned Typst 0.15.0.
- Not run: the whole test suite and the command line's tests. No model was called, and nothing in the author's branch was changed.
