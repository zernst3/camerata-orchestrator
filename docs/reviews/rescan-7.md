Cloud review (rescan)
Head: 62a3b02b61f4dc4a616076676758f495cf9f0977
VERDICT: CHANGES

**The three points under "For the join" are taken up, and the merge keeps both sides.** The note and the changed test are right. **The new question between app and server needs two small repairs.** After a commit that mends both sides, the rescan compares the two places and still says that it did not. And a unit whose fix is right reads "still present".

Read: `5cc8c2d73`, `ae90ed18b`, `b7e4707e2`, `0d6c2386a` and `62a3b02b6`. Paths are in `crates/server/src/`. The examples are runs of mine with made-up code and a scripted reviewer. No model was run.

## Must fix

### 1. The rescan compared the two places and says that it did not (`app_server/earlier.rs:148`, `add`)

**Scenario.** The app calls `POST /api/orders/remind`, and the server has no such address. The inspection has the row. One commit then adds the address to the server and changes another line of the app's file. **Rescan changes** reads both files.

| | |
|---|---|
| What the rescan did | Its own record says: 2 calls, 2 compared, no difference |
| What the report says | "The app may call an address the server does not have", with "This inspection read only the files that changed and did not compare these two places again." |

**Wrong.** The sentence is untrue, and it goes to the client. The export also waits until a person decides a question that the rescan has just answered. A commit that touches both sides is common, because that is how such a fault is often mended.

**Cause.** `add` only drops a question when the rescan found the same difference again. It never asks whether the call was compared and fits.

**Fix.** Give `add` the lists and the comparison of this rescan (`app_server` in `onboard.rs:4959`). Drop an earlier row when both are true:

- The list of its file has the call that the row names, with the same method and address.
- No such call is in `not_compared` or `fields_not_compared`.

A difference that the comparison found has a row of its own then, so nothing is lost. I ran it with the call's line in place of its address:

| Case | With the fix |
|---|---|
| Both files change, the server gets the address | No row. The sheet says "Not fully checked", never "Clean" |
| Both files change, the address is still missing | The question stays, because the call is in `not_compared` |

**For the test:** these two cases, in `rescan_app_server_tests.rs`.

### 2. The report asks, and the unit claims (`remediation.rs:1026`, `retest_verdict`)

**Scenario.** A unit is made of such a row. Its fix gives the server the address. **Rescan changes for** the repository checks the unit.

| | |
|---|---|
| Report of the rescan | A question: these two places were not compared again |
| Result of the unit | "0 of 1 findings gone, 1 still present", and the finding reads "still present at" the new commit |
| Full inspection of the same commit | No row |

**Wrong.** The fix is right, and the unit says that it failed. Nobody looked, as the row itself says. The unit said so before this change too. The report no longer claims it, so the unit may not either.

**Fix.** In `retest_verdict`, a finding whose row only asks about an earlier difference goes to `not_rechecked`. The question can be told by its reason (`FINDER_UNSURE_WHY_CAPTURE` is `UNSURE_WHY`). That also holds for one that moved to another file. I ran it: the unit reads "1 not rechecked". When the line of the call is written anew it says that already.

## Your questions

### 1. The note on every problem cited to several rules: right

I ran a full inspection, three rescans in a row and a full inspection again, with and without the reviewer's statement and with and without the note. The second and the third rescan read another file than the one before.

- **Rows saved before the note:** the high row for the whole app stays in all three rescans. In my cases it was right to stay each time.
- **A problem taken up by an engine row:** the note stays with it. The problem is saved whole before the notes are set aside, and it still has the note after it was saved and read again.
- **Two and three rescans in a row:** the same rows as in the full inspection, with the same severity. The note is still on the kept problem.
- **Reaching the client:** no. I searched all 23 files of the package, the parts of the workbook included, for the name of the note and for any name of that kind. Nothing. The note is on the list of the operator's notes, so it isn't in the exports and doesn't tell two rows apart.

One function for both callers is better than my version.

### 2. The changed test: right, it hides nothing

With the problem at line 1, as before, the row for the whole app stays and no wrong place loses its row. So nothing is lost there either. The test now checks what its name says: a problem at a counted place takes the place of the app's row.

### 3. The question between app and server

- **A decision survives.** Confirmed, False positive and Ignored all stay on the question, over two rescans and the next full inspection. The same holds for a changed title or severity. When the line of the call was written anew, the earlier decision is offered on the row and not applied, as for every other finding.
- **The export has a way out.** An undecided question stops the package with a sentence that names the file, the line and what to do. After a decision on the row, that stop is gone. It doesn't come back in the next rescan.
- **Nothing is counted twice** in the rows, on "Rules checked" or in the record of the rule. One number on the cover can be too high, see Later 2.

### 4. The merge: both sides are kept

`5cc8c2d73` is, file for file, the automatic merge of its two parents, without a conflict. It is the same joined state that I tested in my sixth review. Named faults, the shortlist and the recorded numbers are therefore those of the two sides. The one number that had to change, 38 fix texts, is right.

## Later

1. **The app's address is corrected and its last word stays,** as from `/api/order/remind` to `/api/orders/remind`. The question stays at the line and names the old address, although the call is gone. The list of the rescan has the new address, so the check of must-fix 1 can settle this too: drop the row when no listed call of the file has the old address any more. Not when the file gave no whole list.
2. **The cover counts dropped questions.** `onboard.rs:4130` adds all earlier differences to the findings that were carried. When one is dropped afterwards, the cover still says "1 finding carried". Count after `add`.
3. **A confirmed row becomes a question and stays Confirmed.** After the server was mended, a rescan leaves "The app may call ..." with the decision Confirmed. The export doesn't ask again, because the row is decided. A note on the row that it was decided before it became a question would help.
4. **A title that the reviewer wrote** stays on the question too. "Reminders never go out" then stands over a text that says nobody has compared it.
5. **From my review of the open points:** `files_gone` (`scan_cache.rs:217`) is `#[serde(skip)]`, so a rescan finished with **Run what remains** can give old counts as today's. On this branch alone such a run ends as a full inspection. It has to change with the join of `claude/run-open-points`, and `#[serde(default)]` is enough. See "For the join" 1 in `run-open-points-4.md`.

## How this was checked

- **My own cases:** six stories with decisions, each with a full inspection, two rescans and a full inspection again. Two and one more for the comparison, with and without the fix. Four series for the note. Two for the unit, with and without the fix.
- **Server tests at this head:** 2,628 about sources, rescans, conventions, named faults, the shortlist, app and server, units, fix texts, recorded numbers and the release gate. 2,601 pass, 1 is ignored and 26 fail. Those 26 fail here on every branch, because this container runs as root.
- **With the trial fixes** I ran only my own cases, not the server tests.
- **Not run:** the CLI and UI tests. I ran the CLI tests on the same joined state in my last review, before the three commits after it.
