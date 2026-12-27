# The inspection after the fixes

Issue #394. Sessions G1 and G6 without screens, with the fixes of the four independent reviews of 2026-12-27, joined with `claude/inspect-changed-code`. All of it is behind the switch `inspection_after_fixes`, which is off. An export then writes the same files as before.

## Summary

**What works**

- A released client package keeps its rows (#417), and they must meet the package's own counts. An inspection can record the delivered one it continues from (#416), and its package names that one by date and commit (#418).
- Every problem on the client's list gets a status: fixed, still open, moved, regressed or not confirmed with every reason. The owner confirms, corrects and revokes through server routes.
- The report of one or two pages comes out as PDF and JSON, only when its checks pass. Two examples: `inspection-after-fixes-example/`.

**What is missing until a real run is possible**

1. Starting such an inspection (#420): nothing calls `link`, `diff_map_within`, `run_scoped` or `verify` yet.
2. The evidence as plain records: the reviewer's answers (#424, handed over by `DirectAnswer::of_question`), how far each file was read, the text of the changed files, the rules that did not run and the later findings.
3. The fix record (#413). Until then it is made up.
4. The screens (#447), the same pages in the package's PDF (#445), and the command line's export, which neither keeps rows nor names the earlier inspection.

**Questions for the owner.** Each recommendation is what the code does now.

| # | Question | Recommendation |
|--|------------------------------------|------------------------------------------------------|
| 1 | When is the switch turned on? Until then a delivered package keeps no rows. | Before the first real delivery. An earlier inspection has to be exported and delivered again. |
| 2 | A file was deleted, so its place can't be read. Is its fault fixed? | Yes, if every changed file was read in full, none has the quoted code and no direct check still finds it. The owner settles a copy of the code elsewhere, or a quote too short to look for. |
| 3 | #394 says "moved" and "regressed", the user flows say "Still open, now at" and "Returned". | Keep "Moved" as the status with "Still open, now at" beside it. Print "Returned" for regressed: recorded as fixed and merged, and there again. |
| 4 | May the owner change a status to fixed? | Only where the place was read in full and the direct check says gone. A report at that place then counts as new. A worse status is always possible, with a reason. |
| 5 | Does a new critical or high problem in a file that did not change block "the changed code shows no new ones"? And a medium or low one that is reported again as critical or high? | Yes, both. |
| 6 | A rule changed, was switched off or could not be completed. | It blocks the second half of the sentence, and a problem of that rule is not confirmed. |
| 7 | May it go out with open problems, and with medium and low statuses nobody confirmed? | Yes to both. It counts them. |
| 8 | The direct check says gone, but the old code still stands at its place, or nobody can say. | Not confirmed. The fix can be elsewhere, so the owner may set it to fixed. |
| 9 | A changed file has a new problem of the same rule as a fixed one. | The old one is not confirmed, because it can be the same fault in other words. The owner settles it. One new problem or advisory does this to every fixed one of its rule. |
| 10 | The owner decided on a status, and then the evidence changed. | The last answer counts, and only for its evidence. Otherwise it lapses with all before it, and the problem waits for the owner, whatever its severity. |
| 11 | A headline of the original report has a banned word ("The session cookie is not marked secure"). | Allow it as a quotation, except "no critical problem" and its kind. |

## Records and where they are stored

The code is in `crates/server/src/reinspection/`. All records are optional fields of existing files.

- `EarlierInspection` (inspection, package hash, commits, rule library, purpose): in `RunRecord.earlier` and `InspectionEntry.earlier`. Written at the start (G4).
- `DeliveredRows` (every row with its places, code, rule, severity and decision): in `InspectionEntry.delivered`, one for each released package. When that fails, nothing can continue from the package.
- `AfterFixes` (the statuses, the hash of the final report and the owner's events): in `InspectionEntry.after_fixes`.

## How a status is found

1. The map gives the place where the original lines are now. Past 120 seconds it gives up, and there is no status.
2. Each later finding is matched to at most one original place, by rule and place (3 lines), then by rule and quoted code in the same file, then in another file. The headline is never used. If two places fit equally, nothing is guessed.
3. A match, or a direct check that says "still there", means open: *still open*, *moved* when it is only in other files, *regressed* when the fix record says fixed.
4. Without one it is *fixed* only when the file was read in full at the final commit, the direct check says gone and quotes code that is there, the old code no longer stands at its place, every rule of the row ran unchanged and the original code is nowhere else in the changed files of any repository. Spaces and masked secrets make no difference to that search. Code under 8 characters is searched in its own file only. Lines of other delivered problems of the same rule don't count. For a finding of a tool, running the same tool again is the direct check.
5. Anything else is *not confirmed*, with every reason and its line. The page prints three. A problem with several places is fixed only when all of them are. A finding that was matched to nothing is new.

## The claim and the checks

The full sentence is: "At commit 2b2b2b2b2b2b, every critical and high problem in the original report is fixed, and the changed code shows no new ones." The first half needs every critical and high problem fixed, and every such dependency advisory, which are counted apart. The second half needs every changed file read in full, every original rule run and completed and no new critical or high problem. Otherwise the text counts what is fixed, open and new.

`gate::release` is the only way to the PDF. It refuses unconfirmed critical or high statuses, unsettled disagreements with the fix record, wrong rows, counts or claims, banned words, an unnamed other rule library, a missing date or name and more than two pages. A confirmation or correction holds for exactly the status and evidence the owner saw. When an import puts another report under the final inspection, review and report are refused until the statuses are found again.

## Open points from the reviews (the first six before the first real run)

1. Before the first real delivery: a report that was handed out isn't remembered. When a doubt comes later, the next report is refused, but nothing says that the last one is out of date.
2. A damaged value in `delivered` or `after_fixes` makes the project's whole list of inspections unreadable. Drop only the two, with a message.
3. A frozen row edited in the saved file is noticed only by its severity. Keep a hash of the rows.
4. An older build of the app writes the file back without the new fields.
5. Advisories of two packages in one lock file are matched by rule and file only. A fixed one can take the other's report and is then not confirmed.
6. An answer that quotes the fix in another file, or a line with a masked secret, counts as a quote that is not in the file: not confirmed, and the owner can't settle it. `DirectAnswer` needs the path of the quote.
7. `run_scoped` asks for the switch `inspect_changed_code` for every caller. With `inspection_after_fixes` alone it refuses. Whoever connects the two has to know.
8. An old line kept as a comment counts as code that is still there. The owner settles it.
9. Small: "Direct checks: N" counts discarded answers too, a new finding is listed with its first place only, and the gate does not compare the place, reason, commits, dates and package hash on the page.
