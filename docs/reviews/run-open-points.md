Cloud review (run open points)
Head: 0d87ce725a9d0917f00d999e77f99171ec2d5a03
VERDICT: CHANGES

**Starting, stopping, retries and money are right: I found no way to pay twice and none to go on spending after a Stop.** Two things around the saved report of a stopped inspection still have to change. Both have a small fix.

Paths are in `crates/server/src/`. The examples are runs of mine with made-up code and scripted replies.

## Must fix

### 1. A stopped rescan that missed nothing becomes the latest inspection, but its unit never hears of it (`lib.rs:4184`)

- **Scenario:** a unit's only finding is mended and committed. The person presses **Rescan changes** and then **Stop inspection** once the AI review is through, for example while the checks run. No finding is left, so the group reviewer has nothing to do and the report has no missing part.
- **Wrong result:** the job reads as stopped, but the report is saved as complete and as the project's latest inspection. The branch for a stopped run calls only `set_stopped_scan`, so `record_retest_evidence` is never called and the unit goes on without its result. Pressing **Rescan changes** again answers "nothing changed", because the latest inspection already covers this commit. The unit can only be checked after another commit or a full inspection. Before this commit the evidence was written.
- **Tried:** with the Stop at the start of the checks and with the Stop just before `close_to_stops`. Both times: job `cancelled`, run `Complete`, a new latest inspection of the kind rescan, second rescan `NothingChanged`. That the unit is not told I read in the code.
- **Fix:** ask the report and not only the press. If nothing is missing in it (`is_finished`), take the way of a finished inspection: with the evidence for a rescan, and with `done` for the job. That also cures the case that the author names (question 2).

### 2. A stopped inspection lets an earlier inspection be exported with decisions that are not its own (`inspections.rs:356`, `earlier_export.rs:63`)

- **Scenario:** a project has two inspections and the second was saved before `recorded_at` existed (that field came on 2026-12-24). The person ruled on the second one. Then a new inspection is started and stopped.
- **Wrong result:** the stopped entry stands between the first and the second one and copies the missing `recorded_at`. `AsOf::of_entry` for the first inspection now takes the stopped entry as the next one and falls back to its `finished_at`, which is today. Nothing was changed after that, so the refusal does not come and the first inspection is given out with rulings that were made on the second.
- **Tried:** without the stopped entry the answer is the right refusal ("did not keep when it was recorded"). With it the export goes through and the first inspection's triage log holds the ruling made on the second. Client exports use the same function.
- **Fix:** when the next entry has no `recorded_at`, take the earliest `finished_at` of the newer entries up to the first one that has it. Do not write the second one's `finished_at` into the stopped entry: then the refusal would be lost too. A test belongs beside `a_next_inspection_without_its_recorded_moment_refuses_only_when_something_changed_since`.

## Your questions

**1. Paid twice, or spending after a Stop? No.**
- Job ids: an id from before a restart is unknown to the new server, so neither a poll nor a Stop meets another job. Nothing sorts or takes apart the ids.
- Ten minutes: when the window gives up, its request ends and so does the start on the server. The claim falls and nothing was started. If the job was already there, the second press gets the running one. This holds for start, **Run what remains**, start again and rescan, which all claim the project first.
- Stop during planning: planning makes no model call, and the Stop is asked before the work starts.
- Stop just before the end: after `close_to_stops` there is no model call any more. Before it every send is refused.

**2. Finished shown as stopped, or the reverse?** An incomplete one is never saved in place of a finished one, except in the rare case under Later, 2. The author's case is wider than "just before the end": with no finding left, or with the checks alone, it is every Stop after the AI review. For a full inspection that is only a wrong word, because the report is complete and is the latest. For a rescan it loses the evidence, so **cure it before it lands**, with the fix of must-fix 1.

**3. Retries and money: right.** Damaged replies and broken streams have their own count of one more try. The other failures keep theirs, so one call can have at most one try more than before. The wait for a busy provider keeps its limit. Between two tries the Stop, an outage and the spend limit are asked. A damaged reply is counted once on the meter, at the most it could have cost, and counts against the spend limit. The part's own sum has it now too, and a resume does not add it again.

**4. A failed deep review: yes, only that is repeated, with one exception.** After a failed call or a reply without JSON the resume asked the deep security review alone, the two other reviews came from the store and no failed part was left. The exception is Later, 1.

**5. A refusal in a one-file part: still stored and not asked again.** So such a run can never be complete by **Run what remains**. It is also true for a part that was planned with one file and refused once. Its sentence then says "and again when the file was reviewed on its own" (`ai_audit/agent_finder/run.rs:510`), which did not happen. A later point.

**6. Older runs:** nothing new is saved in a run or in a report, so everything older is still read. The one thing that an older inspection lacks and that goes wrong is must-fix 2.

## Later

1. **A deep security reply that is cut off at the output limit can never be made up** (`ai_audit/deep_tier.rs:863`). The resume sends the same request with the same limit of 8,192 tokens, pays for it and gets the same end. In my example it was the same at every resume. Since this commit that keeps the whole inspection incomplete, with no group review and no client package. The standard review asks again with more room. The deep review is off by default, so this need not wait for it, but it must be solved before the part is switched on.
   The two other deep reviews have the reverse gap: a cut-off or unreadable reply counts as "nothing found" and is no failed part (`:597` and `:602`). This is not new.
2. **Two inspections without a saved run** (`inspections/stopped.rs:44`): `is_this` compares two missing run ids and takes them as the same. The stopped partial report is then shown in place of the finished one until the app starts again. I tried it. It needs a state folder that cannot be written, twice. Comparing the id of the entry that `append_stopped` gives back solves it.
3. **A Stop during the check for possible duplicates:** the note says "a resume tries again" (`possible_duplicate/check.rs:603`), but the run is complete by then and cannot be resumed. Only the operator's hints are missing.
4. **Planning that takes longer than ten minutes** can never start an inspection now, because each press begins it anew. A sign of life from the server would be better than a longer limit.
5. **Damaged replies at their highest possible cost** count against the ceiling of a part. With 32,000 output tokens reserved per request, a few of them can end a small part early and have it cut in two on the resume, although little was really paid.
6. The text after ten minutes says "Press Start again" on every way, also for **Run what remains** and the rescan, whose buttons have other names.

## How this was checked

I read the whole change with the code around it. I ran the tests for jobs, stops, saved inspections, rescans, the finder's calls, resume costs and the plan at this head: 573 passed, none failed. Beside them I ran small tests of my own for must-fix 1 and 2, question 4 and Later 1 and 2. For must-fix 1 they press Stop at a fixed place in the job. The ten minutes, the retries and the screens I only read. I did not run the click-throughs and made no model call.
