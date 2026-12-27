Cloud review (second attempts)
Head: 70c201ca9d3175e5ee35a15e3b5ca83704b7907d
VERDICT: CHANGES

**All three must-fixes are solved and the merge lost nothing.** One fault is new, and it comes from the fix I proposed: when the first attempt brought no problem at all, the problems of the second one can now be dropped without a word. The fix is small, and I tried it.

Only commit `6a5b79a4c` and the merge `4067ada9c` were read. Paths are in `crates/server/src/ai_audit/`. Every example is a run of mine with made-up code and scripted agents.

## Must fix

### 1. Problems of the second attempt are dropped, although the first one had none (`agent_finder/run.rs:608`, `run.rs:1417`)

The first attempt at a part writes no problems file that can be read. The second attempt finds three critical problems and leaves one rule without an answer.

| | Problems in the report | Part |
|---|---|---|
| Same attempt as the only one | 3 | Failed: one rule not answered |
| Head of my last review | 3 | Failed: one rule not answered |
| Now | **0** | Failed: output not usable |

- The first attempt "stands" with nothing in it. The failure says only that the second "could not be used either: no answer was given for SEC-TWO-1". Nobody learns that three critical problems were found.
- The same happens when a `clean` answer names no place.
- It also happens in the joints: the first call's only problems file is broken, and the second finds a problem but its answers to the leads can't be read. The problem is gone.

**Fix:** let the second attempt replace the first also when it isn't a reviewed part but more problems can be read of it than of the first (`Discarded::problems` holds that number already). Its own failures stay, so the part still counts as failed. I tried it for parts and joints: all the problems above are in the report, the run stays incomplete and your tests give the same result as without it.

My trial doesn't cover a second attempt that ends at its turn limit after it wrote its problems. Those are dropped too, so the same rule should apply there.

## Your questions

### 1. The three must-fixes

| Must-fix | Result |
|---|---|
| Joints without a problems file | Solved. The call is asked for the file once, then gets its second attempt. Silent twice is an incomplete run. An empty list still counts as an answer |
| The second replaces the first only as a reviewed part | Solved for what the first attempt found. See must-fix 1 for the other direction |
| Escalation in the wrong list | Solved for `reason` and `type`: `injection: ...`, `data loss: ...`, `Injection (SQL)`, `secret exposure / injection` and `unauthenticated reach - ...` all turn the reply down |

### 2. New faults

- **More attempts:** no. Never more than two in one run, and both are paid and counted as wasted where they brought nothing.
- **Cost:** a joints call without a problems file now costs up to one repair turn and one second attempt more. That is intended.
- **Complete before, incomplete now:** only joints calls without a problems file, also stored ones from an older run. They are asked again on a resume, their old cost is counted once, and after a good answer the next resume asks nothing.
- **Failed although one attempt was good:** not found. A second attempt that is good in full always counts.

### 3. Left out silently

- **Group review:** each loss is flagged on the rule or told in the run's notes. Two flags say less than the notes, see Later.
- **"and N others":** the number is right, also for remarks that name no place.
- **File paths and rule ids:** they no longer turn a good reply down, and an escalation next to a path is still seen.

### The merge

The change against `fix/accurate-findings` after the merge is line for line the one before it, apart from one renamed test helper (`two_parts` is now `two_part_options`) and blank lines. The start day of PR 1850 is in the brief of the first and the second attempt.

## Later

- An escalation in a field with another name (`kind`, `category` or `reason_code` with `injection: ...`) and `possible data loss` as a reason are left out. The flag names the place, so it isn't silent, but it doesn't say that it was a warning.
- When places stay as they were grouped, the flag doesn't mention a remark without a place or a reason text that is lost as well. The note does.
- The note cuts its list of reasons after a few hundred characters, so with five lost remarks the last ones can't be read there.
- `arch-no-sql-injection-1` in small letters and a tag like `sql_injection` still turn a good reply down. That costs a repeated call.
- When both attempts named problems and the first stands, say how many the second had named, as the note does the other way round.

## How I checked

- I built this head and ran 7 cases for parts, 6 for joints, 4 rounds of resume and 24 replies of the group review.
- The tests of the finder, the group review and the comparison: 1,014 pass and 1 fails, with and without the trial fix. The one that fails is `the_session_runs_in_isolation_with_the_room_as_its_folder`. It also failed here at the last head, this change doesn't touch it, and the cause is where this container puts the build folder.
- I didn't run the other tests of the workspace.
