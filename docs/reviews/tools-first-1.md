Cloud review (tools first 1)
Head: 3c0cb3e2aa48f2f4cfdf5efc4bccb08765e597b1
VERDICT: CHANGES

One must-fix, and it is small: the number of findings shown while an inspection runs is wrong. The finished
report is right.

- **Report, prompts, saved steps, resumed runs:** the same as with the real old code (`56294dda`), in the app
  and on the command line.
- **A tool that fails or runs over its time** does not change the AI part.
- **A tool that never ends** now keeps the AI part from starting (point 1 under "Later").

The later head `86715256ac143039e42c24355b820b9ba9a9659e` changes nothing in this part, so the verdict holds for
it too.

## Must fix

### 1. The live count adds the same finding twice during the whole AI review

`crates/server/src/routes/scan_jobs.rs`, `collect_scan_preview`: `show` gives the rows of each tool to the job
as they come out of the tool. The floor and Camerata's own checks add their rows for the same lines a little
later. They are merged only when the results join the report. The screen shows the length of that list as
"N finding(s) so far".

The same inspection in the old and in the new code:

| Made-up inspection | Old: so far | New: so far | Finished report, both |
|---|---|---|---|
| Ruff and Semgrep on one repository | 405 | **812** | 407 |
| two repositories, stopped and resumed | 810 | **1624** | 814 |
| some files left out | 4 | **9** | 6 |

These examples are extreme, because Ruff and a built-in check report nearly every line both. But each line that
two of them see counts twice, on every inspection with tools, for as long as the AI review runs. The report
then shows fewer findings than the person was told.

The old count was not exact either: without a selected rule for these lines it said 405, and the report had 7. The
new code says 405 there as well. But it never counted a line twice.

The rows also make each answer larger that the screen asks for every 1.5 seconds: 0.54 MB instead of 0.29 MB
with 812 rows, so about 13 MB for 20,000 linter rows. Nothing uses them. The only two readers in the app
(`running_inspection.rs`, `audit_calls.rs`) take the length of the list.

**Smallest repair:** don't give the tools' rows to the job. Remove `show` and, with it, `on_rows`, `RowsOfTool`
and `run_scan_tools_telling`. The panel still shows each tool's own number as the tool ends. The labelled
dependency rows can stay: they were always added once.

I tried it by passing `None` for `Some(&show)`: the count is 405 again, and the report and the prompts are
still those of the old code. After that, three places need a change: the test
`every_tool_is_over_and_its_rows_show_before_the_first_model_call`, the sentence in the user guide that the
findings "show in the live view as each one ends", and the same in `docs/design/tools-first.md` and
`docs/TECHNICAL.md`.

A test should hold it: a line that both a tool and a built-in check report counts once during the review.

## Later

1. **A tool that never ends keeps the AI review from starting, also after a resume.** The dependency audit
   (60 seconds in the app) and Semgrep have a limit. ESLint, Ruff and Clippy have none, and Clippy runs build
   scripts of the repository. I let Ruff hang:
   - *Old order:* the reviewer had done its work before the tool hung. **Stop** did not end the tool, and 20
     seconds later nothing was saved.
   - *New order:* no AI work starts. **Stop** ends the tool and saves the run. **Run what remains** then hangs
     at the same tool.

   In neither order does such an inspection finish, and the new one costs no money, so this is no reason to
   hold the change back. But the only way to the AI review is now a new inspection without the checks. A limit
   for these three tools, with the note that the tool did not finish, would solve it. Until then it belongs
   under the known limits in the design page.
2. **The permanent test can't see a mistake in the join.** Its switch for the old order uses the same
   `ToolResults::join` for both runs. If two stages changed places there, both reports would change alike and the
   test would pass (from reading, not tried). Only the comparison with the real old code shows this, and that is not a test. One saved
   report of a made-up inspection, compared as text, would hold it.
3. **A sentence to correct.** `docs/TECHNICAL.md` says that the test compares the orders "on one repository"; it
   has nine cases, some with two.

The known limit for several repositories (the built-in checks of a later one run after the AI review of the
first) is written down correctly and is no fault: those checks need no download.

## What I ran

No model was called. All tools were small stand-ins.

**Against the real old code, not the test's switch.** I built `56294dda` and `3c0cb3e2` side by side and ran the
same inspections in both:

- **App, twelve inspections of my own:** Ruff and Semgrep on the same lines with 403 rows, files left out by
  agreement, checks only, AI only, a repository without a folder, two repositories with one lockfile left out,
  Semgrep broken, no rule for a tool, stopped and resumed, out of credit and resumed (once with both tools
  broken), and the same inspection twice with saved results. All 16 reports and all prompts are the same, with
  order, severities, merges, ledger and notes. Only times, ids and commits were left out of the comparison.
- **The tool panel at the end** is the same too, with one exception that the design page names: after an outage
  the panel says that the tools ran, while the report says that they did not.
- **Command line, 13 repositories, credit runs out, then a resume**, once without and once with vulnerable
  packages: the report, every saved step, the 95 kept files, every cell of the workbook and the text of the PDF
  are the same (122 and 150 findings).

**The author's tests:** the five of `tool_phase` pass. So do the order test, the feeds test and 14 files of
command line tests (stop, outage, kill and resume, spend limit, rehearsals): 115 of 118 in the first run. The
other three test a closed terminal and failed only because I had started them in a way that switches that
signal off. Started normally, they pass.

**Read, not run:** a stop while the private copy is being made, and the names in the progress panel.

**Not checked:** real tools on a real repository, and a Mac.
