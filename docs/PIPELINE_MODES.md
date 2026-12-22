# Pipeline modes and the runner pool

How the checks of this repository share GitHub's runners (#1569). The account stays on the GitHub
Free plan: every GitHub-hosted job of the account, whatever its runner label (x64, arm, macOS),
draws on one pool of 20 concurrent jobs, and macOS jobs may hold at most 5 of them
(https://docs.github.com/en/actions/reference/limits, read 2026-12-20). The goal is to use those 20
well, not to raise them.

## Who uses the pool

- **Heavy check workflows** (on `feat/audit-report-export` and the branches made from it): CI
  (`ci.yml`), UI checks (`ui-checks.yml`), Red first (`red-first.yml`) and Script tests
  (`script-tests.yml`).
- **Agent builds** (`agent-build.yml` on `main`): one job at a time per build, at most
  `AUTOPILOT_MAX_BUILDS` (4) builds the autopilot starts, plus the nightly cache warm (1 job).
- **Control jobs**: the autopilot pass, the merge gate, agent reviews, statuses and the short jobs
  around builds. They take minutes, but when they wait the whole loop waits.

## Measured (the 3 days to 2026-12-20 21:00 UTC)

1208 runs, 5270 jobs that ran on a runner (re-run attempts counted once).

| Workflow | Jobs per PR push | Median wall time | Job-minutes per run | Most jobs at once in one run |
|---|---|---|---|---|
| CI, full suite | 17 (up to 20 on a gate branch) | 88.5 min | 214 | 11 (median 5) |
| CI, light set | 7 | 124.7 min (mostly waiting) | 86 | 4 |
| UI checks | 1 | 92.5 min | 92 | 1 |
| Red first | 1 | 0.2 min | 0 | 1 |
| Script tests (macOS) | 1 | 2.0 min | 2 | 1 |

- The pool peaked at 20 jobs (its limit). The heavy check workflows alone reached 20. It sat at
  20 for 48% of the 3 days and at 18 or more for 64%. On average 15.5 jobs ran at once: CI 10.4,
  UI checks 3.35, agent builds 1.1, everything else under 1.
- Job-minutes: CI 67%, UI checks 22%, agent builds 7%, the rest 4%.
- Waiting for a runner: a CI job waited a median of 11 minutes (p90 112); an autopilot pass up to
  77 minutes, a merge gate run up to 30.
- Agent branches got the light CI set only from 2026-12-20 16:00; before that their CI runs were
  full. So the window overstates the CI load agents add from now on.

## What is bounded now

- **Fewer, larger test jobs.** The full suite's tests run in 2 partitions, not 4. Each partition job
  spent about 6.2 of its 19.6 minutes on setup, and the four ended well before the two long tests,
  so 2 partitions save 2 jobs and about 12 job-minutes per full run for about 2.5 more minutes of
  wall time ([NEXTEST_GATE.md](NEXTEST_GATE.md)). A full CI run is now 15 jobs on a branch push
  (18 on a gate branch, on `main`, on a pull request into `main` and on a hand run, which add the
  three heavy informational jobs), at most 9 of them at once (11 with those three).

## The lanes (off by default, ruled 2026-12-20)

Turning lanes on (repository variable `RUNNER_LANES` set to `on`) gives every job of the four check
workflows a lane: a job-level concurrency group with `queue: max`. A lane runs one job at a time;
the others wait in order and none is cancelled. There are 15 lanes (the UI checks run on four
machines since 2026-12-22; the pool of 20 cannot give each of the four its own lane, so a class has
three UI lanes: `-ui-1` for the build and then click-through shard 3, `-ui-2` for shard 1 and then
the visual check, `-ui-3` for shard 2 and the verify job):

- `lane-people-ci-1` to `-4` and `lane-people-ui-1` to `-3` for pushes and pull requests;
- `lane-auto-ci-1` to `-4` and `lane-auto-ui-1` to `-3` for dispatches (agents, the merge gate, hand runs) and
  for CI's run on a push to `feat/gate-*` (the merge gate's own branch);
- `lane-small`, shared by Script tests and Red first.

With lanes on:

- one CI run holds at most 4 jobs, one UI checks run at most 3 (the visual check waits behind a
  shard, so a run takes about one visual check longer than on four free machines), and one push with
  its pull request at most 8 (4 CI, 3 UI, 1 small): 40% of the pool;
- the check workflows hold at most 15 jobs at once, so **at least 5 runners are always left for
  control jobs and agent builds** (the rule is at most 16 lanes, 4 left). A burst of 14 PR pushes holds at most the 8
  people lanes (4 CI, 3 UI, small), whatever its size;
- a burst of pushes does not queue the merge gate's CI or UI checks. The gate pushes `feat/gate-<sha>`
  and dispatches CI, UI checks and Script tests on it. Its dispatches and CI's run for its push take
  the `auto` lanes; the push run counts because it shares the branch's workflow-level group with the
  dispatched run, which waits for it. Script tests share `lane-small` with every push (Script tests
  and Red first jobs take about 2 minutes), so the gate can wait behind a few of those.

**The cost, from the numbers above.** A lane runs one job at a time even when runners are free:

- **CI.** A full CI run keeps each of its 4 lanes busy for about 50 minutes, so the people lanes
  finish about one full run per 50 minutes. A burst of 14 full pushes takes about 12 hours to drain
  there. With all 20 runners it takes about 2.5 hours (14 x 214 job-minutes / 20).
- **UI checks.** They run one at a time per class (three lanes, one run each), so the 8 UI runs of
  the 2026-12-20 burst would take about 4 hours or more with lanes on instead of about 1.
- **Overall.** The check workflows averaged 13.8 jobs at once, more than the 15 lanes. So with lanes
  on, the checks fall behind in a busy day.

The cheaper lever is less work per push. For example, the light CI set on every branch push and the
full suite only at the merge gate and on main would cut a full push from 214 to about 86
job-minutes. That is in flight as #1529. The lanes ship off (ruled 2026-12-20): with the load above
they cost about 5 times the wall time.

The test keeps the lanes at 16 or fewer, which leaves 4 of the 20 for control jobs. The agent builds
(`MAX_BUILDS`, 4) are counted on top of the lanes by hand: 15 lanes and 4 builds leave 1, so keep
`AUTOPILOT_MAX_BUILDS` at 4 or less while the lanes are on.

Turning them off again: set `RUNNER_LANES` to any value but `on` (GitHub compares strings in any
letter case, so `ON` is on too) or delete it. Every job then gets a group of its own (its run, its job
id written out and its matrix value), the behaviour before #1569. A branch
gets the lanes once it contains the change: a push runs the branch's own `ci.yml`.

Pinned by `scripts/test-workflow-runner-pool.sh`.
