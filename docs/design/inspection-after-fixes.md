# The inspection after the fixes

Issue #394. Sessions G1 and G6 without screens, with the fixes of the independent review of 2026-12-27. All of it is behind the switch `inspection_after_fixes`, which is off.

## Summary

**What works**

- A released client package keeps its rows as they were delivered (#417), and they must meet the package's own counts. An inspection can record the delivered one it continues from (#416), and its package names that one by date and commit (#418).
- Every problem on the client's list gets a status: fixed, still open, moved, regressed or not confirmed with the reason. The owner confirms, corrects and revokes through server routes, without a button yet.
- The report of one or two pages comes out as PDF and JSON, only when its checks pass. Two examples: `inspection-after-fixes-example/`.
- With the switch off, an export writes the same files as before.

**What is missing until a real run is possible**

1. Starting such an inspection (#420): nothing calls `link`, `diff_map_within` or `verify` yet.
2. The evidence as plain records: the direct question for each problem (#424), how far each file was read, the text of every changed file, the rules that did not run and the later inspection's findings.
3. The fix record (#413). Until then it is made up.
4. The screens (#447), and the same pages at the front of the package's PDF (#445).
5. The command line's own export (`camerata inspect`) neither keeps rows nor names the earlier inspection.

**Questions for the owner.** Each recommendation is what the code does now.

| # | Question | Recommendation |
|---|---|---|
| 1 | When is the switch turned on? Until then a delivered package keeps no rows. | Before the first real delivery. An inspection delivered earlier can be exported again. The client must get that new package. |
| 2 | A file was deleted, so its place can't be read. Is its fault fixed? | Yes, if every changed file was read in full and none has the quoted code. The owner settles it when the report quotes too little code to look for or a changed file has a new problem of the same rule. Otherwise a deleted file of secrets could never be shown as fixed. |
| 3 | #394 says "moved" and "regressed", the user flows say "Still open, now at" and "Returned". | Keep "Moved" as the status with "Still open, now at" beside it. Print "Returned" for regressed: the fix record says fixed and merged, and the fault is there. |
| 4 | May the owner change a status to fixed? | Only where the place was read in full and the direct check says gone. A report at that place then counts as a new problem. A worse status is always possible, with a reason. |
| 5 | A new critical or high problem is in a file that did not change, or a medium or low one is reported again as critical or high. Does it block "the changed code shows no new ones"? | Yes, both. The second kind is listed with the new problems. |
| 6 | A rule changed, was switched off or could not be completed. | It blocks the second half of the sentence, and a problem of that rule is not confirmed. This also holds for a rule that the original inspection could not complete. |
| 7 | May the report go out with open problems, and with medium and low statuses nobody confirmed? | Yes to both. It counts them. |
| 8 | The direct check says gone, but nobody touched the code there. | Not confirmed. The fix can be in another file, so the owner may set it to fixed. |
| 9 | A headline of the original report has a banned word ("The session cookie is not marked secure"). | Allow it as a quotation, except "no critical problem" and its kind. |

## Records and where they are stored

The code is in `crates/server/src/reinspection/`. All records are optional fields of existing files. An old file opens and is written as before.

- `EarlierInspection` (inspection, package hash, commits, rule library, purpose): in `RunRecord.earlier`, copied to `InspectionEntry.earlier`. Written at the start (G4).
- `DeliveredRows` (every row with its places, code, rule, severity and decision): in `InspectionEntry.delivered`, one for each released package. A failure only warns, and then nothing can continue from that package.
- `AfterFixes` (the statuses, the hash of the final report and the owner's events): in `InspectionEntry.after_fixes`. Events are only added.

## How a status is found

1. The map gives the place where the original lines are now. Past 120 seconds it gives up, and there is no status.
2. Each later finding is matched to at most one original place, by rule and place (3 lines), then by rule and quoted code in the same file, then in another file. The headline is never used. If two places fit equally, nothing is guessed.
3. A match, or a direct check that says "still there", means open: *still open*, *moved* when it is only in other files, *regressed* when the fix record says fixed.
4. Without one it is *fixed* only when the file was read in full at the final commit, the direct check says gone and quotes code that is there, the code at the place changed, the rule ran unchanged and the original code is nowhere else in the changed files of any repository. Lines of other delivered problems don't count there. For a finding of a tool, running the same tool again is the direct check.
5. Anything else is *not confirmed*, with the reason. A problem with several places is fixed only when all of them are. A finding that was matched to nothing is new.

## The claim and the checks

The full sentence is: "At commit 2b2b2b2b2b2b, every critical and high problem in the original report is fixed, and the changed code shows no new ones." The first half needs every critical and high problem fixed. The second half needs every changed file read in full, every original rule run and completed and no new critical or high problem. Otherwise the text counts what is fixed, open and new.

`gate::release` is the only way to the PDF. It refuses unconfirmed critical or high statuses, unsettled disagreements with the fix record, wrong rows, counts or claims, banned words, an unnamed other rule library, a missing date or name and more than two pages. Above 25 critical and high problems the rest go to a marked annex. A confirmation holds for exactly the status and evidence the owner saw. When an import puts another report under the final inspection, review and report are refused until the statuses are found again.

## Open points from the review (the first three before the first real run)

1. A damaged value in `delivered` or `after_fixes` makes the project's whole list of inspections unreadable. Drop only the two, with a message.
2. A frozen row edited in the saved file is noticed only by its severity. Keep a hash of the rows.
3. An older build of the app writes the file back without the new fields.
4. "Direct checks: N" also counts answers discarded for a wrong quote.
5. A new finding with two new places is listed with the first one only.
6. The gate compares no place, reason, commit, date or package hash on the page with the statuses.
