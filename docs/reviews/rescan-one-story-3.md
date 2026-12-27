Cloud review (rescan)
Head: 9058cf06dcac00bdc0314d72f50909ae94b475cc
VERDICT: CHANGES

**Both must-fixes are solved, and the scan cache deletes what it should and no more.** One fault is new: after a rescan the package can give a deleted file as the place that shows the chosen way. It happens only with evidence that a model wrote, so not with the Agent finder. The fix is small, and I tried it.

Only the commits after the merge `a38041a7` were read (`b9e22c1a`, `f0ab4bf1`, `fba3181e` and `a7253811`), with the code that calls them. Paths are in `crates/server/src/`. Every example is a run of mine with made-up code and a scripted reviewer.

## Must fix

### 1. Evidence in a file that is gone is carried on (`onboard/one_way/chosen.rs:125`)

`evidence` keeps the earlier place when its file did not change. It also keeps it when `parse_evidence_citation` finds no file in the text. That function reads only `path:line`, so many texts that do name a file count as "words that name no file".

| Evidence in the inspection, then `src/a.test.ts` is deleted | "Rules checked" after the rescan |
|---|---|
| `src/a.test.ts:1` | Empty, which is right |
| `src/a.test.ts:1-2: mocks the mailer` | **`src/a.test.ts:1-2: mocks the mailer`** |

- It stays in the next rescan too, until a full inspection.
- A changed file does the same: its lines may say something else by now.
- The same happens with a path without a line, a path in backticks, `path:4 (a note)` and a second file after the first (`1.ts:4, gone.ts:9`).
- **It isn't made up.** The comment on `parse_evidence_citation` gives an evidence text with a range of lines from a measured run.
- **Who meets it:** projects with the Engine finder, whose evidence is the model's own text. The Agent finder writes `path:line` from its counted places, and there I found no wrong place.
- Before this change the evidence was missing after such a rescan. Now it can be untrue, in the client's package.

**Fix:** look at every word of the evidence that names a file (up to its first `:`), and keep the text only when all of those files are unchanged. A text that names none stays, as now. Tried with 12 forms: the 11 that name the deleted file are dropped or replaced by a listed place, and "package manifest" stays.

## Your questions

### 1. The two must-fixes

- **README:** solved. The author's test has my examples, with one way, with a departure and with two languages, over two rescans.
- **Nothing to read:** solved. I also tried a lock file, an unknown file type, a file over the size limit, a compiled file and a code file renamed to an image. All count as reviewed, no repository is listed as "not reviewed", and the rows about the way are the same.
- **Off, blocked or failed still says so:** yes, by the code and the author's tests. A run with the AI review off records nothing as carried on. A blocked one is listed whatever was carried on. A failed or stopped repository has its own line. A second repository that was read in full without a model keeps the count of carried files below the total. A repository without any file isn't "carried on" either.

### 2. The scan cache

- **Not too much:** only the slice of this repository in this project goes. Another project with the same repository keeps its own, and the deletion record names that project, as before. Saved inspections aren't touched.
- **Nothing left:** counted places, chosen ways, findings, file list, commits and judgments all go. What stays in a project with other repositories are the verdicts about similar code: a word, a short phrase and a time, no lines.
- The counted places are new in this branch, so no released version has left any behind.
- **Saved inspections keep up to ten lines of code for each way,** as they keep the lines of their findings. The deletion record speaks only of "code excerpts inside the inspection findings". See Later 2.

### 3. Carried on to changed code

- **The way:** made again from the joined counts, so it follows the code. An older inspection without counts keeps it as "In the earlier inspection: ...", without numbers.
- **The evidence:** must-fix 1. Otherwise it goes with its file, and another listed place takes over.
- **"Checked 17 of 19 files":** counted from the files that are there now. New files count, and deleted ones don't. One case says too much, see Later 1.

## Later

1. **"Checked 5 of 9 files (all files)" stands beside "not recorded".** When the earlier inspection kept no judgment of a rule, the first rescan rightly counts only the changed files. The second one counts all files, while the row above it says that "the earlier inspection did not record what came of this rule". `RuleJudgment::not_recorded` has `ran: true`, and the joined judgment is saved with it (`earlier_rules.rs:240`). **Fix:** ask also that `carried.open` isn't `NotRecorded`. Not tried.
2. Let the deletion record name the lines listed for each way too.
3. **A way chosen by a person stays on the sheet while the rows are judged by another.** I put a choice of B into the saved inspection, and the rescan found a new place that does it as B. The sheet says B was applied, and the row reports the place because "most of the code follows A". The row about the way already disagreed with the sheet before the rescan, so this is older. But now it lasts through every rescan.

## How this was checked

- Run on the head: 5 commits without a file to read, 12 forms of evidence, and whole runs with a deleted evidence file, an earlier inspection without judgments and a way chosen by hand.
- Tests of the touched areas: 735 pass and 37 fail. Those I looked into fail because of this container: it runs as root, has too little free disk space and sets its own git configuration. None of them is about the rows, the counts or the cache. They are about deleting and fetching source, except `the_job_path_drops_a_linter_result_in_an_excluded_file`, which uses a stand-in linter. **Please check that these are green in your own run,** I couldn't confirm it here.
- Not run: the app's screens, the rest of the workspace and anything a model would do.
