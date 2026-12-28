Cloud review (run open points)
Head: 599f2aa820b2c09a1c30319389c987025347a3c2
VERDICT: APPROVE

**Every must-fix of my last review is repaired, and I found no new one on this branch.** A rescan that was stopped or cut off and then finished with **Run what remains** ends as that rescan, and the unit has its result. **The join with the rescan branch needs one line changed**: without it a rescan finished with **Run what remains** can give old numbers as today's ("For the join" 1).

Read: `21734c88f`, `550a2dffd`, `5f75e543d`, `599f2aa82`, both sides of the merge `1a0f3c451` and `claude/rescan-one-story` at `62a3b02b6`. Paths are in `crates/server/src/`. The examples are runs of mine with made-up code and a scripted reviewer. No model was run.

## Must fix

None.

## Your questions

### 1. Is each must-fix repaired? Yes

I ran a full inspection, made a unit of its finding, committed the fix, started **Rescan changes** and stopped it in a call of the reviewer. Then:

| What happens before **Run what remains** | Result |
|---|---|
| Nothing | Ends as the rescan of the same inspection and commits. The unit reads "1 gone". The same as a rescan that ran straight through |
| It is stopped a second time and finished later | The same. Both stopped entries are saved as rescans too |
| A full inspection of the same commit ran in between | The same. The unit has one result |
| The first inspection no longer exists | The same. The unit has its result, because the answer also goes by the repository |
| A new commit | Refused: "Check out that commit to resume it, or start a new run". A new rescan then works and the unit has its result |
| A changed file that isn't committed | Refused, with the name of the file. A new rescan works too |
| The record is from before this change | Ends as a full inspection. The unit has no result (Later 1) |

- **After a crash and a restart:** the author's test covers it and passes. The rescan is written to the record right after the run is created and before the first paid call.
- **While the working copy is being changed:** the check now runs for **Run what remains** too, and says so. The author's test passes.
- **A record from before this change is safe.** It takes the kept baseline, reads only what is missing and carries the rest. In the app it can hardly happen, because a run of another build is refused and offers "Start again on this build". It isn't said to the person, only in `docs/TECHNICAL.md`.

### 2. The cost of a single file: right

Every note in the checkpoint holds the sum of all attempts that ended that way, and only the last note for a part counts. So nothing counts twice, also when a part was halved, refused and finished over several restarts. The sum before the start reads the same notes. The author's test covers three orders and a finished part, and passes. `599f2aa82` only moves a value to the heap.

### 3. The new texts: they match

- **No answer after ten minutes:** both buttons have these names, and the panel does close at the press.
- **Stop at the very end:** the guide now says that it ends as a finished inspection when nothing is missing. That is what the code does.
- **Start over:** right. Decisions that wait live above the open project, so they outlive the draft while the app is open. After a restart only the draft has them, and the text says so. See Later 3 for a design note that is out of date now.

### 4. The merge: both sides are kept

A fresh automatic merge of the two parents has no conflict and gives exactly the same files. The comparison of app and server is on by default now, and a stop in it is handled as a stop, not as a failure.

### 5. The rescan branch

I merged `0d6c2386a` into this branch in a scratch folder. `62a3b02b6` only changes one number in a test and has the same conflicts.

**Conflicts in the text, all simple:** `ai_audit/fn_batch_a_tests.rs` (56 is right), `client_source.rs` (keep both test modules), `client_source/rescan.rs` (keep both imports), `conventions.rs` (the longer import) and `docs/USER_GUIDE.md` (keep the sentence about a path outside its room).

**In meaning** there is one contradiction to repair, and one that is worth knowing. Both are below.

## For the join

### 1. Must change: a finished rescan can give old numbers as today's (`scan_cache.rs:217` at `62a3b02b6`)

`ScanManifest::files_gone` says that a file was deleted since the inspection. It is marked `#[serde(skip)]`. **Run what remains** reads the baseline back from the run folder (`lib.rs:3468` in the joined state), so the mark is gone there. This matters when the commit only deletes files, because then nothing else says that the code changed.

**Scenario.** 14 tests follow one way and 6 another. An inspection lists at most ten places of each way. A commit only deletes five of these files: four of the 14, none of them listed, and one of the 6. **Rescan changes** is cut off after its first stage and finished with **Run what remains**.

| | What the client's workbook says of the rule |
|---|---|
| Rescan that ran straight through | "Observed in your code in the earlier inspection. 5 places depart." |
| The same rescan, finished with **Run what remains** | "Observed in your code: 14 of 19 places follow it. 5 places depart." **Untrue: it is 10 of 15** |

**Fix:** `#[serde(default)]` in place of `#[serde(skip)]`. A saved inspection always writes the empty set there, so nothing else changes. I ran it: the workbook says the same as after the straight rescan. **For the test:** delete an unlisted place, let the job fail after stage one (`CAMERATA_TEST_FAIL_JOB_AFTER_STAGE_ONE`), finish it and compare the record with a straight rescan.

The rescan branch has this gap alone too. I missed it in my earlier rounds there.

### 2. Not blocking: the report asks, and the unit claims (`remediation.rs:983`, `retest_verdict`)

On the rescan branch an earlier difference between app and server becomes a question: "This inspection ... did not compare these two places again." A unit made of that row gets another answer from the same rescan. When the server got the missing address, which is the fix, the unit reads "still present at" the new commit. When the line of the call was written anew, it reads "not rechecked".

**Fix:** a row that only asks about an earlier difference counts as not rechecked. This branch doesn't cause it. It only lets a rescan finished with **Run what remains** give the unit this answer too.

### What fits together

- The notes about files that are read again and about set aside notes stay with the rescan over a restart.
- The questions about app and server come from the saved rows and are the same after a restart.
- The kept counts, judgments and chosen ways are saved with the baseline. Only `files_gone` is not.
- The guide's texts about rescans don't contradict each other.

## Later

1. **A rescan from before this change** ends as a full inspection without a word to the person, and **Rescan changes** then says that nothing changed. One sentence in the notes of the run would do. "Start again on this build" of a rescan is a full inspection too, so the unit has no result there either.
2. **After a stopped rescan, Rescan changes says that nothing changed**, although the AI review did not finish. The way on is **Run what remains**, and the message could name it.
3. `docs/design/2026-12-27_waiting-decisions-when-the-app-closes.md`, "A second way to the same loss", still describes the old text of **Start over**.

## How this was checked

- **On this branch:** my eight cases of question 1, and 205 server tests about rescans, resumes, checkpoints, cost and builds. All pass.
- **On the joined state:** my cases with deleted files, with and without the fix, a unit made of an app and server row, and two of the cases of question 1 again.
- **Tests on the joined state:** 979 server tests about sources, rescans, conventions, app and server, units and stops. 953 pass. The other 26 are known: they fail here on every branch, because this container runs as root.
- **Not run:** the CLI and UI tests. The full CI of this branch is green, as you wrote.
