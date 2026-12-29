Cloud review (tools first 2)
Head: cc5cc085d6f7c858b65b2ed22f3d25c6897750c4
VERDICT: APPROVE

- **Live count (the must-fix of tools-first-1):** closed, and a test holds it.
- **One cost figure:** the box, the pre-flight, the command line's plan, the lowest accepted limit and a new
  run's resume show the same amount on both backends. Spending, pausing and stopping are untouched.
- **The rescan and run fixes underneath:** they meet this work without a conflict and without a changed result.

## Must fix

None.

## Later

1. **No test compares the box with the pre-flight for the Engine finder.** I raised one price by 10 percent in
   the pre-flight's Engine figure (the calibration model, both backends, `wording.rs`, `build`). Nothing failed
   in the 547 server tests, 94 screen tests and all command line tests that have to do with costs, limits and
   plans. `one_figure_tests.rs` reads the Agent finder only. The code is right today. A second case there with
   the Engine finder and one rule group would close the gap.
2. **For the Engine finder "the same one" is a few cents off.** The user guide says that the box and the
   pre-flight "all show the same one". The box counts each repository as one rule group, so it is 3 to 4 cents
   lower on the five recorded runs (11.01 against 11.05 dollars), and it leaves out the clone judge.
   `docs/TECHNICAL.md` says this correctly. One half sentence in the guide would do.
3. **Two sentences after a finished run don't fit a subscription.** They are older than this change
   (`crates/ui/src/cockpit/scan/scan_results.rs`, "Actual cost"):
   - "Real billed usage for this run": on a subscription nobody is billed that amount. It is the run's tokens
     at list prices.
   - "tok written (1.25x)": the CLI writes its cache at twice the input price, and the amount beside it counts
     that.
4. **The screen does not say that a run on the CLI backend can cost more than the box.** The user guide does,
   and the pre-flight does for a limit under the suggested one. The words beside the figure ("At API prices …
   real time, so the scan is full price") are true for a subscription, too.
5. **A run saved before this change keeps its old, higher figure when it is resumed.** The offer and the check
   read the same saved plan (from reading), so nobody is refused against a figure they can't see. A sentence in the design page
   would save somebody a search.
6. **Two older notes name the wrong function:** `docs/TECHNICAL.md`, "Pre-flight estimate", and the head of
   `crates/server/src/preflight.rs` still say `estimate_audit_cost`. The estimate comes from
   `estimate_run_cost_by_repo`.

## 1. The live count

- The rows of the tools no longer go to the job. `show`, `on_rows`, `RowsOfTool` and `run_scan_tools_telling`
  are gone.
- With the rows put back, `every_tool_is_over_before_the_first_model_call_and_no_line_counts_twice` fails
  ("line 2 counts once"). So the test fails without the repair.
- The other points of tools-first-1 are answered as well. The new test with a fixed text holds the join: I
  swapped two steps there, the new test failed and the older comparison did not notice. I built the real old code
  (`56294dda`), and its result is word for word that fixed text.
- A tool that never ends is now written down as a known limit.

## 2. The one cost figure

**One calculation.** The backend only decides whether the batch discount applies. No CLI price is left in the
estimate. Two places keep their own arithmetic, and the documents say so: the money spent, and the check right before the
group review, which asks what that stage may cost on the backend in use (about 4 percent more on the CLI).

**Does a changed price make a test fail?** I put seven faults in, one at a time:

| Fault | A test fails |
|---|---|
| another price in the box | yes |
| another price in the pre-flight, stages after the finder | yes |
| CLI arithmetic back in the shared calculation | yes |
| the lowest accepted limit reads another figure | yes |
| Engine finder in the pre-flight, other price on the CLI only | yes |
| Haiku billed at the calibration model's price again, CLI only | yes |
| Engine finder in the pre-flight, other price on both backends | **no** (Later 1) |

**Is a limit refused against another figure than the one shown?** No. I ran the pre-flight with real
limits: seven sizes from 2 to 330 files, two fix models, both backends. The figure in the box is accepted as a
limit in all 28 cases, and so is the lowest limit named. One cent under the box is refused, except in one of the
14 runs, where half a cent of rounding lets it through. The two backends give the same amounts throughout.

**Does the lowest accepted limit ever refuse a limit that would cover the run?** It can when a run turns out
cheaper than its estimate, because it is the estimate. That is the rule as it was, and it was to stay. On the
CLI backend the limit is lower than before, so it refuses less. On the API backend it is the same.

**Spending and stopping.** From `86715256` to this head nothing changed in the usage meter, the cost cap, the
checkpoint, the limit check (`run_plan`, `spend_check`) or the price list. What is new is only the figure they are given on the
CLI backend.

**The recorded runs.** The estimate is 0.75 to 1.06 times what the five runs cost. The other way round, they
cost 0.94 to 1.33 times the estimate. Both are inside 0.7 to 1.5. I worked out from their recorded costs what
each limit would have done, with the check before the group review:

| Limit | Result on the five recorded runs |
|---|---|
| the suggested one (1.5 times the estimate) | all five finish |
| exactly the estimate | all five pause before the group review |

These are runs of the Engine finder. The pre-flight warns about a limit under the suggested one, and the design page says
that such a run pauses more often than before on this backend.

## 3. Where the rescan and run fixes meet this work

- The author's merge (`a8e7c1bb7`) is, file for file, the merge that I get myself from the same two commits.
- The check for findings that are gone since the last inspection still runs after the results of the tools have
  joined the report.
- 521 server tests on the merged code pass: rescan, stop and resume, tools, saved steps, retest.

I did not review those fixes themselves. The further repair in `app_server/earlier` is not in this head.

## What I ran

No model was called. The code of this head is that of `e5787eed`: the last commit changes only the design page.

- All 1,500 tests of `camerata-ui-core`.
- Server: the 521 above, and 547 about costs, limits and plans.
- Command line: all tests about costs, limits and plans.
- Screen: all 2,430 tests, on this head.
- Click-throughs in a real browser: the four about the estimate and the pre-flight.
- My own checks: the seven faults, the limits at the shown figure, the five recorded runs.

**Not checked:** a real run, a Mac, and the full server suite on this head (the design page reports it as passed).
