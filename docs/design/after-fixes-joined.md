# The inspection after fixes beside the rescan and the saved runs

Issues #394 and #264. The inspection of changed code (`inspect-changed-code.md`) and the inspection
after the fixes (`inspection-after-fixes.md`) were built on an older state of the product. This page
lists what was decided when they met the newer one, where both had changed the rescan, the saved run
and the result of a part. Both features stay off by default. With both off nothing on this page
happens.

| Where they meet | What was decided | Why |
|---|---|---|
| A rescan and a delivered inspection | A run that is a rescan takes no link to a delivered inspection. | A rescan keeps results of files that it did not read again. Such a result says nothing about the code of today. |
| A rescan of an inspection that has the link | The rescan does not have it. | Its base is the inspection that it rescans, and the commits in the link would be wrong. |
| "Run what remains" | The run keeps its link, and so does the inspection that a stop leaves. | The link is saved with the run before the first model call. |
| "Start again on this build" | Refused for a run that has the link. | The new run would be a normal inspection without a word about it. It has to start from the delivered inspection. |
| A difference between the app and its server or database | "Gone" at one place gives "not confirmed". The reason is "The problem is between two parts of the app, and only this part was checked." The owner may settle it. | Either end can change without the other. |
| Such a difference that is still seen | Still open. | One end is enough to show it. |
| A run over chosen files | It does not compare the app with its server. | The comparison needs the lists of the whole app. Its questions still reach an earlier difference, with the limit above. |
| The second attempt at a part | A run over chosen files makes it too, for its parts and for the look between them. The attempt that does not count is a conversation of its own in the result: what it opened and what it cost, and no file covered. A resume knows it too. When both attempts come to nothing, only the start that made them names them. | It was paid for, and the files it opened were seen. |
| The second attempt at a sheet of questions | There is none. The questions stay open, and a resume asks them again. | An open question is never "gone", so nothing is lost. |
| A file the reviewer refused | Its earlier attempts are counted once each, also in a run over chosen files. | As in a full inspection. |
| The day the inspection started | A run over chosen files names the day of the saved run in every brief. A run that is not saved names today, and one whose record cannot be read names none. | As in a full inspection. |
| Severities that are settled when the app opens | A severity that changes makes a review of the fixes outdated. The owner verifies again. | The review was about another report. |

## With both features off

Checked on 2026-12-28 against the state before the join (`1b01cc3aa`). A temporary recorder, not part
of this branch, wrote down every text that the server's unit tests gave the reviewer, put into a
package or saved as an inspection, on both sides. Times, ids and temporary paths were replaced first,
because they differ in every run.

| Recorded | Before the join | Found again after it |
|---|---|---|
| Prompts for the reviewer | 5,659 | 5,659 |
| Files of the packages (report, workbook, data files, README) | 149,235 | 149,235 |
| Saved inspections | 1,233 | 1,232 |

The one that differs is the record of an import test that reads a folder all tests share. It holds the
digest of the rules or none, depending on the test that runs beside it, and before the join as well.
The PDF is compared by the data that it is drawn from. No golden file changed. The prompts of a full
inspection are also pinned in `every_file_chosen.rs`.

## To do with the start of such a run (#420)

The first review found no fault to fix now and named three things that the start has to do, because
nothing calls these functions yet.

1. **A comparison that was left out blocks the sentence about the changed code.** A run over chosen
   files does not compare the app with its server or its database, and a changed route can break a call
   in a file that did not change. When the original inspection compared them, the start names both rules
   in `RulesUsed.changed`, so "the changed code shows no new ones" is not given.
2. **The files of a part that failed count as not read.** The run marks them as read in full as soon as
   the reviewer had them, also when no answer could be used.
3. **The money limit needs the stored spend.** The start hands `RunControls::stored_spend_usd` over, as
   a full inspection does. Without it every start has a fresh limit.

## For the owner

1. **Should a difference between the app and its server be compared again after the fixes?**
   Recommendation: later. Until then the owner reads both ends and settles it with a reason.
2. **Should "Start again on this build" keep the link?** Recommendation: not now. The refusal is safe,
   and no such run exists before the screens do.
