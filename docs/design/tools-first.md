# All tools before the AI review

Every deterministic tool of an inspection runs before the first model call: ESLint, Clippy, Ruff,
Semgrep, the end of life checks, the dependency audit and the lookup of known exploited
vulnerabilities. This holds in the app and in `camerata inspect`, for a full inspection, a rescan
and **Run what remains**. Only the order of the work changed. The finished report did not.

## Why the tools ran last

Nothing in the code or the documents needs it. The tools read a private copy of each repository, not
the checkout, and the review never read a tool's result. The one written decision on this order
(`docs/decisions/2026-06-23_dep_audit_nonblocking_and_tool_predeclare.md`) says that a slow
dependency audit must not hold the linters back. That still holds: the audit runs after them.

## How it works

`crates/server/src/tool_phase.rs` runs the tools and holds what they found.

1. The tool set is made ready, as before.
2. `run_tools` runs every tool. In the app the panel shows how much each tool found as it
   ends. The dependency rows count in "finding(s) so far" once they carry their labels. The rows of the
   linters and of Semgrep do not: a line that a built-in check reports too would count twice until the join
   merges them. A review found that fault (405 lines read as 812), so these rows are no longer given to the
   live view.
3. `audit_repos` runs: the floor, Camerata's own checks, then the AI review.
4. `ToolResults::join` adds the held results to the reviewed report, at the place where the tools ran
   before and in the same order.
5. The evidence check, the severity bounds and the group review follow. They read every row.

Because the results are held, the review does not see them, no prompt changes, and the reviewed rows
still take in a tool's row and not the other way round.

## How it was checked

- `tool_phase/tests.rs` runs nine made-up inspections in both orders and compares each whole report and
  every prompt. In most of them the repository has a line that a linter, a built-in check and the scripted
  reviewer all report, a package with a known exploited fault, and a runtime past its end of life. The nine:
  one repository, two repositories, a repository with nothing to report, a linter that fails, a dependency
  scan that fails, one that runs over its time, a stop during the review and then **Run what remains**, the
  same with two repositories and both tools broken, and a run that is out of credit and then resumed. A
  switch that exists only in test builds gives the old order.
- The same nine inspections were also run once on the real code from before this change (2026-12-28): 71
  prompts and every report are the same, row for row, with severities, merges, ledger and notes. Only times,
  ids and folders were left out of the comparison. The other tests of the file fail on that code.
- The command line uses the same two steps. Its own tests (`crates/cli/tests/`) hold its report; the nine
  inspections were compared in the app only.
- One more test holds the stages and rows of one report as a fixed text made by the code from before. The
  comparison of the two orders uses one join for both, so it would not see two stages change places.
- `stage_boxing_parity.rs` holds both paths to the order tools, review, join.

Not checked: a real inspection. No model was called, and the tools in these tests are small stand-ins for the
real programs.

## What ends a run early

- **A tool that cannot be set up** ends the run with the text it always had. No model was asked. The
  run can be resumed.
- **Stop in the app** ends the running tool within a fifth of a second, with everything it started.
  The saved inspection names "Checks by tools" as a part that did not run, and nothing the tools had
  found is kept in it.
- **Ctrl+C on the command line** ends the run after at most seven seconds, as at any other moment.
- **An outage or a used up credit during the review** still holds the tool rows back from the stopped
  report, and its notes still say that the tools did not run. They did run, and their results were
  held back. The text stayed so that the result stays the same (#582).

A resume always runs the tools again. Nothing of them is saved with a run, so a run from an older
build resumes in the same way, and no row is lost or counted twice. A stopped run looks the same in both
orders, so there is nothing in an older one that a resume could read wrongly.

## Known limit: several repositories

`audit_repos` works through one repository after the other: the floor, Camerata's own checks, then
the AI review. With several repositories, the built-in checks of the second one run after the AI
review of the first. The outside tools all run before the first model call. The built-in checks need
no download and cannot fail to be set up, so they cannot stop a run after money was spent. Moving
them too means splitting the loop in `audit_repos` in two. That is not done.

## Known limit: a tool that never ends

The dependency audit (60 seconds in the app) and Semgrep have a time limit. ESLint, Ruff and Clippy have none,
and Clippy runs build scripts of the repository. If one of them hangs, no AI work starts. **Stop** ends the
tool and saves the run, and **Run what remains** then hangs at the same tool. The way to the AI review is a
new inspection without the checks. In the old order such an inspection did not finish either, and the AI work
was paid for by then. A time limit for the three tools, with a note that the tool did not finish, would solve
it. That changes what an inspection reports, so it is not done here.

## Other effects

- The start time in the report's provenance is still taken when the review begins, so the time of the
  tools is not in it.
- The same tools now run in an attempt that an outage stops during the review. Before, they did not
  run then. This costs time on the computer and no money.

## Names in the progress panel

`crates/ui-core/src/det_tools.rs` gives each check a name and one sentence. The keys in the job, in
saved inspections and in the package are the old ones. None of the new names reaches the package. It
keeps its own tool names (`eslint`, `semgrep`, `osv-scanner`).
