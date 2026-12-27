# Review of `claude/inspection-after-fixes`

- Reviewed head: `6831e6c25ebf6a15b706e18b298109efe2037fe5` (issue 394)
- Compared with: `8a104089207b4d6196b5764f02a2d937604935de`, where the branch left `feat/audit-report-export`

**Verdict: eight points to fix before a real inspection uses it.** In three of them a problem can come out as "Fixed" although it is still in the code or its rule never ran again, and the release gate lets the full sentence through. With the switch off, the client package is unchanged. Nothing starts such an inspection yet, so no client can get a wrong report today.

Paths below are in `crates/server/src/reinspection/after_fixes/` unless they start with another folder. Every must-fix was shown with a test of mine.

## Must fix

### 1. Code that was moved is called fixed

`statuses/verify.rs:300` (`same_code_in`) looks for the old code in the other changed files. It misses these cases. Each gave "Fixed" and, in the first four, the full sentence "every critical and high problem in the original report is fixed, and the changed code shows no new ones".

| What the developer did | Why it is missed |
|---|---|
| Moved the line further down in the same file. The direct check says "gone" for the old place. | Line 308 leaves out the file itself. |
| Moved the code to another repository of the same inspection. | Line 308 stays in one repository. If the later inspection reports it there, `matching.rs` does match it, so the two disagree. |
| Deleted the file and pasted code shorter than 8 characters elsewhere, or the original row quotes no code. | Line 302 answers "not found". Nothing was compared. |
| Deleted the file and pasted the code into a new file whose text was not handed in (`FinalFile::text` is `None`). | Line 312 skips the file. |
| Deleted the file and moved the code with a renamed variable. The later inspection reports it there under the same rule. | The code differs, so the report shows the old problem as fixed and the same fault as a new one. |

The fourth case also happens without a deleted file. With a new file that nobody read, the old problem is "Fixed", and the report only says that it can't speak about new problems.

Fix, all in `same_code_in` and `doubt`:

- Search every changed file of every repository. In the file itself, don't count a line that another delivered place was matched to. The test `of_two_same_lines_the_one_that_is_left_stays_open` needs that.
- A changed file without a text gives a doubt: "Not every changed file could be searched for this code."
- A removed file whose row has no code, or fewer than 8 characters, gives a doubt: "The file was removed, and the original report quotes too little code to look for it elsewhere."
- A removed file gives a doubt when a report of the same rule in a changed file was matched to nothing.

I tried the first three locally. My cases became "Not confirmed". Of the other tests in `reinspection`, only two failed. One is the test named above. The other failed because I tried point 2 in the same run.

### 2. Code that nobody touched is called fixed

`statuses/verify.rs:222`. No file changed between the two commits. The direct check answers "gone" and quotes the old faulty line, which is still at its place. Result: "Fixed" with the full sentence and no refusal from the gate after the owner's confirmation. The same happens when the later inspection reports that very line under another rule: the page then shows the problem as fixed and lists a new one at the same line.

The engine knows it: `code_unchanged` is `true` at line 242. But the status doesn't use it, and the page doesn't show it. Only the raw answer of the `GET` route has it.

Fix: when `code_unchanged` is true and the answer says "gone", give a new reason: "The code at this place did not change, but the direct check says that the problem is gone." Add that reason to `PlaceStatus::supports_fixed` (`statuses.rs:187`). A fault can be fixed somewhere else, and then the owner can still call it fixed with a reason, as for `Contradicted`. The test `a_problem_with_several_places_is_fixed_when_every_place_is` needs a change in `src/b.ts`.

### 3. A rule that was off or failed this time is not noticed

- **Off:** `evidence.rs:128`. `has_unchanged` returns `true` as soon as the library digest is the same and never looks at `changed`. The digest covers the whole library, not the rules that were chosen, so a rule that was switched off leaves it the same. I named the rule in `changed` as one that the later inspection did not have. Result: "Fixed" and the full sentence. Exact change: check `changed` first, and use the digest only when `changed` is `None`. `Facts::same_rules` (`facts.rs:119`) needs the same.
- **Failed:** `statuses/verify.rs:103`. A rule that could not be completed arrives as a row of the kind `not_assessed`. `.filter(|row| row.is_problem())` drops it without a word. Result: "the changed code shows no new ones", although that rule never finished. Fix: keep those rows in `Verification`. Give the places of their rules the status "Not confirmed" with that reason, and make `Facts::no_new_major` false. The claim needs a sentence for it.

### 4. The report goes out after its own inspection was replaced

`crates/server/src/run_import.rs:906` and `routes.rs:106`. The final inspection has its statuses. Then its run is checked again and imported again. As it has no client package, `replace_report` puts the new report in its place and keeps the old statuses. I did this with a new critical finding in the new report. The answer of the route stayed the same, both confirmations were accepted and the PDF was made with "0 new critical and high problems were found".

Fix: save a digest of the final report in `Verification`. Refuse `/review` and `/report` when it differs from the entry's report: "The final inspection changed after its statuses were found. Find them again."

### 5. The page gives a reason that is about another file

`page.rs:176`. A problem has two places, `src/a.ts:10` and `src/b.ts:20`. The first was read in full and is gone. The second was not read. The page shows `src/a.ts:10`, "Not confirmed", "The file was not read at the final commit." That is untrue of `src/a.ts`, and `src/b.ts` appears nowhere.

Fix: let `ProblemStatus::why` also return its place, and put that place before the sentence when it isn't the first one: "At src/b.ts:20: The file was not read at the final commit."

### 6 to 8. Three points of the record this branch shares

They are points 2, 1 and 3 of `docs/reviews/inspect-changed-code.md`. The code is the same here, and here it reaches the client:

- **6. The counts don't meet.** `crates/server/src/reinspection/delivered.rs:218`. One line has a critical row that the client accepted and an open high row. The released package counts **1** problem (1 critical). The report after the fixes counts **2** "in the original report" (1 critical and 1 high). The gate compares with the same function, so it notices nothing. Fix: group by place as `review_tree::places_of` does for the package, and compare the total with `counts.problems` of the package in `freeze`.
- **7. The wrong package.** `crates/server/src/reinspection/earlier.rs:153` takes the last package whose rows were kept. When the rows of the newest one were not kept (the switch was off or saving failed), the link names the older package. The comment at `crates/server/src/lib.rs:1296` says the opposite. Fix: refuse unless the kept package is `entry.package`.
- **8. A damaged package is kept in part.** `crates/server/src/reinspection/delivered.rs:366`, `:371` and `:279`. A package without `kind`, `carried_by` or `disposition_kind`, with rows missing or with another package's hash is frozen without a word. Fix: refuse it, as is done for a missing severity.

## Later

1. **A corrected status has no reason on the page.** When the owner changes "Fixed" to "Not confirmed", "Still open" or "Returned", `detail` is empty (`page.rs:170` and `:179`). The design promises a reason for every "Not confirmed". A fixed sentence is enough: "Set by the reviewer after reading the code."
2. **A fixed dependency can never be shown as fixed if its lock file counts as `NotCode`**, which is what `evidence.rs:25` says of lock files. The place then gets "The file was not read at the final commit." and the owner can't correct it, even when the same check ran again and says "gone". Settle this before the first real run: for `SameCheckAgain`, `NotCode` should count as read.
3. **Any quote proves an answer.** A quote of `)` is accepted (`statuses/verify.rs:166`). Exact change: replace `!quote.is_empty()` with `quote.chars().count() >= SHORTEST_CODE`.
4. **One damaged value hides every inspection of the project.** A wrong word in `delivered` or `after_fixes` makes the whole file unreadable. It is moved aside as `.corrupt`, and the app lists no inspection. Other fields did this before, but these two are large and strict. Read them on their own and drop only them, with a message.
5. **Nobody notices a changed frozen row.** After an edit in the saved file, the gate refuses another severity. It lets another headline, place or decision through (`gate.rs:216`). Save a digest of the rows with the record.
6. **An older build of the app loses the record.** From reading, not tried: it opens the file, ignores the new fields and writes the file back without them.
7. **`Contradicted` hides `RuleChanged`** (`statuses/verify.rs:199`). The owner can then call a problem fixed although its rule is another one now.
8. **"Every problem in the original report is fixed."** also stands on the page when the original report had no problem (`page.rs:278`). Exact change: do this only when `facts.original.total() > 0`, otherwise "The original report listed no problems."
9. **The banned words miss some claims.** "compliance", "GDPR", "no vulnerabilities" and "no known issues" pass. No fixed sentence of the page has them, so only a quoted headline could bring them in. Replace `compliant` with `complian`, and add `vulnerabilit`.
10. **"Moved" can name the old place.** The owner may correct "Still open" to "Moved", and the page then says "Still open, now at src/a.ts:3." for the same line.
11. **"Direct checks: N"** also counts answers that were thrown away because of a wrong quote (`page.rs:284`).
12. **A new row with two new places** is listed with the first one only (`statuses/verify.rs:413`).

## The six questions

1. **Is anything called fixed that isn't?** Yes, see points 1 to 3. These came out right: a renamed file, a followed line, a file read in part or not at all, an answer for another commit, two answers that differ, a report against the answer and a finding with another headline. The headline is never used for matching.
2. **Does anything vanish, and do the counts meet?** Every row that `problems()` returns gets a status, and the page lists every critical and high one once. The totals don't meet the client's package in the case of point 6. Point 3 loses the rows of failed rules.
3. **Can the frozen record change?** Not through the app: a later decision, a second export, a replaced report and a rescan leave it as it was. For damaged records see point 8 and later points 4 to 6. An older record without rows is refused with a clear message. An older link names an older package, see point 7.
4. **Is everything as before with the switch off?** Yes for what I compared: the saved inspection and the files of a client package and of an internal one, built from the same made-up rows on both commits. The only differences were the build's commit and the hashes that follow from it. The author's test of the export route agrees. The three new addresses answer 403, and the list of switches has one more entry. There is no screen.
5. **Does the report claim too much?** Its fixed sentences don't: no claim of security or compliance. The two example PDFs and the design have no em or en dash. What is untrue comes from wrong statuses (points 1 to 4) and from point 5.
6. **Which tests stay green without the code?** See the next part.

## Code broken on purpose

I broke 73 places, one at a time, and ran the tests of `reinspection`, `inspections`, `feature_gate`, `earlier_link` and `delivered_rows_export`. **57 were noticed and 16 were not.**

**Noticed**, among others: each half of the claim, every reason for "Not confirmed" except the ones below, the quote, the commit, two answers that differ, the three line window, the rule in the matching, "all places" against "any place", carried rows, the owner's confirmation, every gate check I removed, the switch, the call that keeps the rows and the check that keeps one package once.

**Not noticed, and a test is needed:**

| What I broke | What would go wrong |
|---|---|
| The page leaves out the reason of "Not confirmed" (`page.rs:176`) | The client reads "Not confirmed" and nothing else |
| The page leaves out "The file was removed." (`page.rs:163`) | The same for a deleted file |
| A confirmation stays when only the evidence changes (`review.rs:219`) | The owner's name stands under evidence they never saw. The existing test changes the status too |
| An old correction to "Fixed" stays when the evidence no longer carries it (`review.rs:147`) | A problem stays fixed without proof |
| The owner may settle a contradiction as fixed in a file that was not read in full (`statuses.rs:188`) | The same |
| A new problem of another row within three lines of a matched one is dropped (`statuses/verify.rs:404`) | A new critical problem vanishes |
| A replaced report deletes the frozen rows and the review (`inspections.rs`, `replace_report`) | The record of the delivery is lost |
| A rescan does the same (`inspections.rs`, `update_latest_report`) | The same. Nothing in the product calls this function today |
| An internal export keeps rows too (`lib.rs:5408`) | A package that no client has counts as delivered |
| An event stays in memory when it could not be saved (`inspections.rs`, `review_after_fixes`) | The screen shows a confirmation that is not on disk |
| The report uses the rows of any package of the inspection (`routes.rs:178`) | With two packages the wrong one is compared |
| Files that are not code count as changed files (`facts.rs:149`) | An image blocks the full sentence |
| The naming check of the manifest, and the one of `json/inspection.json` (`earlier/naming.rs:120` and `:121`) | Two breaks. The test changes both files at once, so each hides the other |

**Not noticed, and harmless:** the step "same code in the same file" in `matching.rs` (the next step finds it too), and the reason `NotFollowed`, which turns into "The file was not read".

The gate also doesn't compare a problem's place or detail, the commits, the dates or the package hash on the page with the statuses. The page is built by the same function, so nothing wrong gets out today.

## How this was checked

- Read: the design, all code of the branch, its tests and both example PDFs.
- Run: 36 tests of mine in a separate copy, and the comparison of the package with the base commit. No model was called and the author's branch was not changed.
- The author's tests of `reinspection`, `release_gate`, `inspections`, `feature_gate`, `feature_flags`, `served_inspection` and `delivered_rows_export`: 1052 ran. Two failed on the first run, both because of my environment: one needs a home folder other than root's, and one needs a fixed PDF date, which my Typst did not take at first. Both passed once that was set right.
- The PDFs were made with Typst 0.15.0 from its Python package, not with the pinned program. The whole test suite did not run here. The checks of the head commit on GitHub are green, with the light set of tests.
