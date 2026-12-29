Head: 54a002cfa525054b23fdb946c1c95748450b8c81
VERDICT: APPROVE

# After the fixes joined: first review

An independent review of the join of the inspection after the fixes (with the inspection of changed code) and the newest rescan and run work. Parents: fac8e214e and 1b01cc3aa. The tests ran on 3dba360c5 and, for the comparison with the features off, on f0669bda4. Between f0669bda4 and 3dba360c5 only tests and a document changed, and up to the head only one comment and the design page.

## Must-fixes

None.

## The four questions

1. **Both sides are kept.** Every line that one parent added or removed since their common base was looked up in the join. The lines that differ all have their counterpart: the second attempt with the record of the attempt that isn't used, the day in every brief, the link in the saved run and in the inspection a stop leaves, the export that names the earlier inspection. A rescan is always a run of its own with its own id, so it can't inherit the link of the inspection it rescans. An imported run keeps the link, and a replaced report makes the review of the fixes outdated.
2. **60224ba45..fac8e214e** was read in full. No fault. 11 guards of this part were switched off one by one, and each makes a test fail.
3. **With both features off nothing differs.** The whole server suite ran on 1b01cc3aa (twice, to learn what differs by itself) and on the join, writing down every prompt with its limits and files, every result, every saved file, every gate report and every package: 3,493 files. After taking out times, commits and random names, the join differs from the base only where two runs of the base can differ too: random names, and one text more or less in a workbook when the minute changes between inspection and export.
4. **With them on, nothing was called fixed that isn't or that nobody looked at.**
   - 59,999 made-up problems with random evidence (deleted, renamed and partly read files, several and contradicting answers, wrong quotes, reports of the same rule, problems between two parts of the app): no "fixed" without the evidence for it, and never one between two parts of the app without the owner. No "fixed" that the owner had confirmed survived worse evidence.
   - 400 runs over chosen files with a reviewer that fails at random (leaves its room, writes damaged output, stops at a limit, is refused, doesn't start), each started four times: no run was called complete with a file nobody read or an answer nobody could use, no problem of the last usable attempt got lost, every conversation of a start is named with its cost, and a good last start always completed the run.
   - Every package the suite assembles (1,749) was frozen as if delivered. None was refused, and the rows and problems counted the same as in the package. So the newer grouping of rows and the frozen copy agree.

## Later

The head has taken up all four: point 4 is corrected, and points 1 to 3 are written down in `docs/design/after-fixes-joined.md` as duties of the start of such a run (#420). They stay open until that is built.

1. **"The changed code shows no new ones" doesn't know that two ends were not compared.** A run over chosen files leaves out the comparison of the app with its server (`run/scoped.rs`, `app_server_lists: false`) and with its database, and nothing in the evidence says so. A fix that renames a route can break a call in a file that didn't change. Smallest repair, with the start of such a run (#420): when the original inspection compared them, name `ARCH-APP-SERVER-AGREE-1` and `ARCH-APP-DATABASE-AGREE-1` in `RulesUsed.changed`. The sentence is then not given.
2. **"Read in full" says nothing about the output.** When a part's output can't be read twice, or the part fails after reading, its files are still `Read::InFull` (`run/scoped.rs`, `files_read`). The run names them in `failed` and isn't complete. Whoever turns this into evidence (#420) has to count the files of a failed part as not read. A test for that belongs to it.
3. **The limit over several starts depends on the caller.** The meter takes resumed costs off again and expects the whole stored spend up front (`RunControls::stored_spend_usd`), as in a full inspection. A caller of `run_scoped` that gives a folder and not this sum gets a fresh limit at each start.
4. `review.rs`, `mark`: "In which order the evidence was handed in makes no difference" isn't quite true. In 109 of 59,999 cases, with the same code at several delivered places and several reports that fit, another order gave another mark. The owner then has to confirm again, so it is safe.

## How it was checked

- 14 guards of the join were switched off one by one: the second end, the two refusals, the day in the questions, the unused attempts (new, resumed, between the parts, stopped twice), the places that name the earlier inspection and their check, the rows kept only for a client's package. Each makes at least one test fail.
- Server tests: 11,208 pass. Six fail in this container, the same six on the base. Four need what the container lacks, and two failed only because the check made each package twice; alone they pass.
- Command line and `api-types`: all 1,285 tests pass.
- `cargo fmt --check` (on the head) and clippy with warnings as errors on the server and `api-types` are clean.
- Not run: a real model, `cargo-mutants`, the app's screens (there are none for this yet), the UI crates' tests and the server's integration tests (the author names them as passed).
