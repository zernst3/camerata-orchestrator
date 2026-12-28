Cloud review (run open points)
Head: 71eb061b666fa6c72192af548983ff202dd1b4bf
VERDICT: CHANGES

**What you changed is right: both must-fixes hold in every case I ran, and the refused file is asked for once at each press.** One way to the wrong result of must-fix 1 is still open, beside your three commits: a stopped rescan that is finished with **Run what remains** is complete, and the unit never gets its result. My last review did not name it.

Read: `249d668f9`, `e0fc121ca`, `0514e8905` and the text of `71eb061b6`. Paths are in `crates/server/src/`. The examples are runs of mine with made-up code and a scripted model.

## Must fix

### 1. A stopped rescan finished with "Run what remains" leaves the unit without its result (`routes/scan_jobs.rs:2056`, `lib.rs:4218`)

`run_resume_start` starts the job without `delta`. The end of the job then takes the way of a full inspection (`set_last_scan`), so `record_retest_evidence` is not called.

- **Scenario:** a unit from a finding is mended and committed. **Rescan changes** is stopped while the AI review runs, so a part is missing. The run is offered with **Run what remains**. The person presses it and it runs to its end.

| | Job | Latest inspection | Result on the unit | **Rescan changes** again |
|---|---|---|---|---|
| Rescan without a stop | done | rescan, complete | 1 finding gone | nothing changed |
| Rescan stopped, then **Run what remains** | done | "full" inspection, complete | **none** | **nothing changed** |

- **Wrong result:** the check is complete and paid for, and the unit goes on as if it had never been checked. Another rescan answers "nothing changed", so it takes a new commit to get one. The rescan is also saved as a full inspection.
- **Where it comes from:** the resume never knew that its run was a rescan, which is older than this branch. Since `888614c58` a stopped rescan leaves nothing on the unit, where it used to leave a result with "not rechecked". So the stopped case has had no result at all since this branch. I read the older behaviour and did not run it.
- **Fix:** let the resume know the rescan. Keep the base inspection and the two commits in the run's record when it starts, and fill `delta` from there in `run_resume_start`. The end of the job then does the rest by itself. Taking them from the saved entry with the same `run_id` also works for a Stop, but not after a crash, because then there is no entry. `delta` also switches off the check for a busy working copy at the start (`lib.rs:3148`), because a rescan holds its own claim. The resume doesn't, so that check has to stay on for it.
- **Test:** the one in `client_source/rescan_stopped_tests.rs`, with the Stop during a model call and **Run what remains** after it.

If you would rather have this as a package of its own, nothing in the three commits speaks against landing them.

## Your questions

**1. Are both must-fixes closed?** Yes, apart from the way above.

- **Stop at each call.** I pressed Stop before and after each of the six model calls of one run. With something missing it ends as stopped and names the missing parts. At the last one nothing was held back, so nothing is missing and it ends as done.
- **Rescan, stopped when every step was over.** It is done, the latest and complete, and the unit has its result. After a restart of the app it is still the latest, the same run is shown and a rescan says "nothing changed". After another commit the next rescan starts from it.
- **When it still ends as stopped with nothing missing:** only if a newer inspection was finished meanwhile, or if the project or its source was removed. Both are right.
- **Earlier export.** Without a kept moment the earliest end among the newer entries counts, so a stopped entry in between no longer lets later decisions in. With a kept moment the stopped entry carries the one of the finished inspection after it. Where it can't know, it refuses and does not guess.

**2. A refused single file: once at each press?** Yes. I pressed three times, with a refusal each time.

- Each press sends that one file and nothing else. A refusal gets no second attempt within a press.
- The cost of each attempt is added once, in the report and in what is stored. The estimate for the next press names the new sum.
- The run stays incomplete and names the part, with "It had refused this file on an earlier attempt too".
- When the model answers at last, the run is complete, and the earlier refusals stay in the cost.
- One mix of causes loses an attempt in the sum: Later, 1.

**3. Are the new texts true?** Yes, with two small gaps: Later, 2 and 3. The note about possible duplicates is true in every state I found: the check only marks pairs, and no finding depends on it.

**4. Finished read as unfinished, or the reverse?** Neither. A run without a Stop goes the same way as before. A stopped run is called done only if the report itself says that nothing is missing. An older run with a stored refusal of a single file is now asked for once more, as intended.

## Later

1. **An attempt missing in the cost** (`ai_audit/agent_finder/run.rs:330`). A single file ends once at the turn limit and once with a refusal, in either order. The report after that leaves out the attempt at the turn limit, because the branch for a refused file doesn't look at the `#split` line. What is stored has both, and the estimate and the spend limit use that. Several ends at the turn limit in a row keep only the last one, also in what is stored. That was so before.
2. **The button after ten minutes.** After a first start the text says to press "Start inspection" again, but the panel with that button closed at the press. What is on screen is "Inspect code against selected rules", which opens the panel again. The guide says "that button is on again" (`docs/USER_GUIDE.md:1663`). One half sentence in the text would do.
3. **The guide on Stop** (`docs/USER_GUIDE.md:1645`) says that a press always ends in "Cancelled" with **Run what remains**. If nothing was held back it now ends as finished. `docs/TECHNICAL.md` says so already.
4. The limit you name yourself, a window that has already seen "cancelled": fine as it is.

## How this was checked

- Your tests for the areas you touched: 1081 passed and 1 failed. The one that failed asks that its folder isn't under `/tmp`, and here it is. It has nothing to do with the change.
- I took out three repairs one at a time: `missed_nothing`, the earliest end in the export and the comparison by the entry's id. Each time at least one of your tests failed.
- Runs of my own: Stop at each call, the refused file over several presses, a refusal mixed with the turn limit, a restart after a late Stop and the rescan of must-fix 1. No model was run and no code was changed.
- Only read, not run: the app's screens and texts, a second inspection that finishes during a Stop and a project removed meanwhile.
