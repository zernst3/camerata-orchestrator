# The inspection after the fixes

Issue #394. Sessions G1 and G6 without screens. All of it is behind the switch `inspection_after_fixes`, which is off.

## Summary

**What works**

- A released client package keeps its rows as they were delivered (#417). An inspection can record the delivered one it continues from (#416), and its package names that one by date and commit (#418). The release gate checks the naming.
- Every problem on the client's list gets a status: fixed, still open, moved, regressed or not confirmed with the reason.
- The owner confirms, corrects and revokes through server routes. There is no button yet.
- The report of one or two pages comes out as PDF and JSON, only when its checks pass. Two made-up examples are in `inspection-after-fixes-example/`.
- With the switch off, an export writes the same files as before (tested).

**What is missing until a real run is possible**

1. Starting such an inspection (#420): nothing calls `link`, `diff_map_within` or `verify` yet.
2. The evidence: the direct question for each problem (#424), which files were read in full, and the later inspection's findings as rows. `verify` takes all of it as plain records.
3. The fix record (#413). Until then it is made up.
4. The screens (#447), and the same pages at the front of the package's PDF (#445). Today the report stands alone.
5. The command line's own export (`camerata inspect`) neither keeps rows nor names the earlier inspection. `docs/CLIENT_PACKAGE.md` gets its line about the earlier inspection when the switch goes on.

**Questions for the owner.** Each recommendation is what the code does now.

| # | Question | Recommendation |
|---|---|---|
| 1 | With the switch off, a delivered package keeps no rows. When is it switched on? | Before the first real delivery. An inspection delivered earlier can be exported again: that makes a new package with its rows, and the client must get that one. |
| 2 | A file was deleted, so its place can't be read. Is its fault fixed? | Yes, if every changed file was read in full and none has the quoted code. Otherwise not confirmed. |
| 3 | #394 says "moved" and "regressed", the user flows say "Still open, now at" and "Returned". | Keep "Moved" as the status with "Still open, now at" beside it. Print "Returned" for regressed. |
| 4 | When is a problem regressed? | When the fix record says fixed and merged, and the fault is there. |
| 5 | May the owner change a status to fixed? | Only where the place was read in full and the direct check says gone. A report at that place then counts as a new problem. Changing to a worse status is always possible, with a reason. |
| 6 | A new critical or high problem is in a file that did not change. Does it block "the changed code shows no new ones"? | Yes. The sentence would mislead. |
| 7 | A medium or low problem is reported again as critical or high. | List it with the new critical and high problems. It blocks the same sentence. |
| 8 | The rule library changed. | It blocks the second half of the sentence, and a problem of a changed rule is not confirmed. |
| 9 | May the report go out with open problems? | Yes, with a claim that counts them. |
| 10 | Does the owner also confirm medium and low statuses? | No. The report shows them as counts. |
| 11 | A headline of the original report has a banned word ("The session cookie is not marked secure"). | Allow it as a quotation, except "no critical problem" and its kind. |

## Records and where they are stored

All of them are optional fields of files that exist already. An old file has none of them, opens as before and is written as before.

| Record | Where | Written |
|---|---|---|
| `EarlierInspection`: inspection, package hash, two commits for each repository, rule library, purpose | `RunRecord.earlier`, copied to `InspectionEntry.earlier` | At the start (G4) |
| `DeliveredRows`: every row of the released package, with its places, quoted code, rule, severity and decision | `InspectionEntry.delivered`, one for each released package | At release. A failure only warns |
| `AfterFixes`: the statuses and the owner's events | `InspectionEntry.after_fixes` | Statuses once, events only added |

Code: `crates/server/src/reinspection/` (`earlier`, `delivered`, `after_fixes`). Used as they were: `diff_map` (which lines and files moved), `fix_record_agreement`, the release gate's secret and text checks, and the fonts and brand of the PDF. The map now has a time limit of 120 seconds (comment of 2026-12-10). Past it there is no status, and the refusal says why.

## How a status is found

1. The map gives the place where the original lines are now.
2. Each later finding is matched to at most one original place, by rule and place (3 lines), then by rule and quoted code in the same file, then in another file. The headline is never used. If two places fit equally, nothing is guessed.
3. A match, or a direct check that says "still there", means open: *still open*, *moved* when it is only in other files, *regressed* when the fix record says fixed.
4. Without one it is *fixed* only when the file was read in full at the final commit, the direct check says gone and quotes code that is there, the rule is unchanged and the original code is in no other changed file. For a finding of a tool, running the same tool again is the direct check.
5. Anything else is *not confirmed*, with the reason.

A problem with several places is fixed only when all of them are. A finding that was matched to nothing is new.

## The claim

The full sentence is: "At commit 2b2b2b2b2b2b, every critical and high problem in the original report is fixed, and the changed code shows no new ones." The first half needs every critical and high problem fixed. The second half needs every changed file read in full, the original rules and no new critical or high problem. Otherwise the text counts what is fixed, open and new. A test pins the sentences and the banned words and tries every combination of small counts.

## The checks before the report

`gate::release` is the only way to the PDF. It refuses unconfirmed critical or high statuses, unsettled disagreements with the fix record, wrong rows or counts, a claim that the counts don't give, banned words, an unnamed other rule library, a missing date or name, and more than two pages. Above 25 critical and high problems the rest go to a marked annex.

A confirmation holds for exactly the status and evidence the owner saw. When either changes, it ends.
