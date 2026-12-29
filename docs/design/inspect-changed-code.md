# Inspecting changed code: the groundwork (#264, G3 and G2)

**Status: the groundwork is ready, and nothing uses it yet.** Everything here is behind `CAMERATA_FEATURE_INSPECT_CHANGED_CODE`, which is off by default. The rulings on #264 of 2026-12-08, 2026-12-22 and 2026-12-23 hold; where section 3 of the comment of 2026-12-05 says otherwise, they win.

## Summary

**What works,** tested with a stand-in for the reviewer and never with a model:

- **A run over chosen files** (`run_scoped`, #422): it reviews the given files on any checkout, answers direct questions and says what was read of each file and what is incomplete. It stops at the spending limit, and a resume pays only for what is left. Two runs at once stay apart. It stores no inspection.
- **A full inspection stays as it was.** It is the same planner with every file chosen. A test compares the prompts, rooms, limits, parts and rows of the two and pins the keys and everything the reviewer is given.
- **The choice of files** (`reinspection/changed.rs`, #421 and #450): each file with its reason, what is left out and why, what was removed, and the size beside the whole repository, for several repositories.
- **The estimate** (`reinspection/changed/estimate.rs`): the chosen files and the questions, with the full inspection beside them.

The branch holds the commit "Earlier inspection record ready" (#416, #417), because the choice of files takes its commits and the delivered problems from there.

**Missing until a real run is possible:**

1. A caller: a command or a job that makes the choice, saves it, takes the project's claim, starts the run and stores the result. The record of the earlier inspection (G1) gives it the commits and, after the fixes, the rules and the delivered problems. The standards of the rules with options aren't in that record yet; they are in the saved inspection.
2. The steps after the reviewer: the evidence check, rule fit, the group review, the fix texts and the seal. They run inside the full inspection's job today, so the rows here are raw.
3. The checks without a model (secrets, linters, dependency advisories) for the chosen files.
4. The report and the screens.
5. A first paid run. The new paragraph in the prompt, the questions and the cost of reading for context have never met a model.

**Questions for the owner.** The recommended answer is what is built, where something is built.

| Question | Recommendation |
| --- | --- |
| The reviewer notes a problem in a file that did not change. Who sees it? | Only the operator, in a list of its own. It isn't in the client's report. |
| Where does the standard of a rule with options come from? | From the earlier inspection. Without one, a rule with a correct default is held to that default or to the project's own choice, and a rule that is a pure choice is held open. A few changed files never decide it. |
| Above which share is a full inspection recommended? | 60 percent of the lines. It is a warning, not a refusal. |
| Reading for context isn't in the estimate. What does the operator see? | A sentence that says so, until the first real runs give a figure. |
| Which checks without a model run for changed code? | All of them over the whole tree, keeping only what lies in a chosen file. An advisory for a dependency whose lockfile did not change stays out, and the report names that limit. |
| Is a file that was only moved read again? | Yes, as #421 says. It costs little, and its place can matter to a rule. |
| A submodule that changed can't be compared. What then? | Refuse the choice and point to a full inspection, as built. Reading the rest in silence would look clean. |

## 1. The scoped run

`run_scoped` (`agent_finder/run/scoped.rs`) reviews a given list of files of one repository at one commit. It returns its result and stores nothing: it has no handle on a store of inspections, so it can't change one. It doesn't take the project's claim on a run. The caller does both.

**Request**

| Part | What it holds |
| --- | --- |
| Tree | A folder and the commit it stands at. Any checkout will do, not only the project's own. A folder at another commit is refused, and so is one in which anything an inspection reads differs from the commit (section 5). |
| Files | Each chosen file with its reason. |
| Rules | The rules, their library and its version, and the standards already set for rules with options. The caller picks them: the current library each month, the original one after the fixes. |
| Questions | Direct questions about places: rule, place and quoted code. May be empty. |
| Spending | The caller's own meter and limit. |
| Caller | Its kind (monthly, after the fixes, check of a fix) and its id. |

**Result:** the rows in the chosen files; what was read of each chosen file; the unchanged files that were read for context, also between the parts and for a question; one answer per question; the rules each part answered and the ones it left open; what was used, by step; and every part that failed. A conversation about a part that had to be made again is named with what it opened and cost, and covers no file (`after-fixes-joined.md`). `is_complete()` is true only when each chosen file was read whole, each question was answered and no part failed.

**Refused before anything is spent:** the switch is off, the AI review is blocked, the limit is already reached or can't be enforced, the folder isn't at the commit or isn't the root of its repository, nothing was asked for.

**Questions** are a step of their own after the parts, because the check of a fix may ask and owe no file. An answer counts only when the code it quotes is where it says and the reviewer opened it, and "no longer present" also needs the old place opened. Otherwise the answer is "cannot tell". When the code quoted back then still stands at its old place, "no longer present" carries a mark (`old_code_unchanged`): the fix can be in a caller, so the answer can be right, and a person looks at it. The mark has three values, because without a quote or a line of the file nobody can say; a person looks at that too. An answer never makes a row.

## 2. Section 3 of 2026-12-05 against today's code

| It says | Today |
| --- | --- |
| A full inspection is the same planner with every file chosen | Holds, and is kept: `find_repo` calls the same function without a scope. Prompts, parts, keys and rows of a full inspection stay as they are, and a test compares the two. Both go through the same code, so the test also pins the keys, one whole brief, its limits and a digest of everything the calls are given. These values come from the branch without this work. |
| The tree is given to the reviewer, the chosen files are owed | Not so today. A part is served only its own files and the files it imports, up to 30 percent of its size. The delta path hands over the changed files alone. Section 3 below. |
| A read state for each file from the trace | Exists (`coverage.rs`) and is reused. Reading a context file covers nothing. |
| Rows only in owed files | Today a problem outside the part becomes a lead, then a row that needs a decision. A scoped run sets these apart. |
| The key of a part holds the caller, the commit and the files | Today it holds the repository, a number and the file names. A scoped run puts a scope mark in front: caller, commit and a digest of files, code, rules with their titles and options, and standards. A sheet of questions adds a digest of its own. |
| Client lock, model input check, secret removal | Exist where the reviewer is built and where the room is filled. A scoped run goes through the same two places. |
| Questions with a checked answer | New. A step of its own, with its own prompt. |

New since then: the reviewer is told the names of the files it isn't shown, such as lockfiles, so that it doesn't report them as missing. A scoped run does the same for its parts, the call between them and the questions. It names only files the commit holds, so every checkout of the commit gives the same names.

Also new: the lists for comparing an app with its server. A scoped run doesn't ask for them, because only a later step of a full inspection reads them.

Also new: the conventions step. It takes the way most places follow as the standard. Over a few changed files that is no evidence: one file that breaks the convention would become the convention. So the caller passes the standards of the earlier inspection. A rule without a standard keeps its correct default or the project's own choice. A pure choice without a standard is held open, never decided from the changed files.

## 3. A fault between a changed and an unchanged file

The reviewer of a scoped run can open and search **every** file of the repository. Only the chosen files count as covered. Its prompt gets two more paragraphs: where the files are listed that import the part or that it imports, to follow a change into them and to report the fault at the changed line. The call that looks between the parts gets the list of the chosen files and the same instruction.

- **Caught:** a fault that shows from the changed side. A function that changed what it returns while an unchanged caller expects the old value, a check that was removed and that an unchanged route relied on, a call that no longer fits an unchanged function.
- **Not promised:** the reviewer has to open the other file, and nothing makes it. Links that the imports don't show (a queue, a name in a string, a database column) are found only when it searches for them. A fault that lies in an unchanged file alone is outside a monthly inspection by ruling.
- **Never lost in silence:** a problem noted in an unchanged file isn't a row. It goes to a list of its own in the result, which is for the operator. The files read for context are listed too.

## 4. Resume

The caller gives a folder for checkpoints. Without one nothing is kept, also when the caller is itself part of a run. A finished part is stored under its key, so a resume pays only for what is left. The scope mark keeps lines of a full inspection, of another run or of changed code from being replayed. A failed part is named, and it is run again, in halves after a stop that would repeat. A question without an answer is asked once more and then named as open; it never counts as "no longer present".

## 5. Which files are read

`reinspection/changed.rs` takes the two commits of each repository from the record of the earlier inspection (`reinspection/earlier.rs`, #416) and compares them through the existing diff map (#427) and the file walk of a full inspection. No model is called and nothing is written.

- **Reasons:** changed, new, renamed from another path, changed in whitespace only and, only after the fixes, holds an original critical or high problem. The purpose is an input. Those problems come from the frozen rows of the delivered package (`reinspection/delivered.rs`, #417). A monthly inspection doesn't accept earlier problems at all.
- **Listed and not read:** removed files, and changed files the inspection never reads (generated, binary, too large, excluded), each with the reason Coverage uses. A file the walk leaves out without a reason (a lockfile, a link, a name that isn't text) reads "An inspection does not read this file." Only a file that the commit doesn't hold is said to be missing.
- **The folder has to be the code of the commit.** Refused, with the files named: a file an inspection reads that is edited, new, deleted or hidden from the status; one that was replaced, by a link or a folder, or grew over the size limit; and one that the commit doesn't have, also when git ignores it. Whether an inspection reads a file is decided by its name, as the file walk does, so a lockfile that was edited, added or deleted is no reason to refuse.
- **Size (#450):** files and counted lines by reason beside the whole repository. Above 60 percent of the lines a full inspection is recommended.
- **Changed in mode only:** a file whose content is the same isn't read.
- **Rewritten history:** a commit that is gone is refused with the sentence "Rescan changes" uses. A repository without changes reads "no changes. Not read." The choice is made once and saved by the caller, so a resume reads the same files.

**From "Rescan changes"** the code reuses the reading of git, the file walk and the refusals. It doesn't reuse the carried findings, the made-up earlier record or the job, because these replace the project's current inspection.

## 6. Estimate

A pure function plans the parts of the chosen files with the same planner and prices them with the same rates, with the full inspection's estimate beside it. Reading for context isn't in the rates, which were fitted on full inspections. Questions have no rate yet: a call with up to ten of them is priced like a part that holds the files they are about.

## 7. The independent review of 2026-12

The review is in `docs/reviews/inspect-changed-code.md` on its own branch. Point 4 of its must-fix list and all of "Later" are done here, with a test for each change of behavior. Points 1 to 3 and the `FreezeError` sentences are in the record of the earlier inspection and belong to `claude/inspection-after-fixes`. Two points were done differently than proposed:

- **"The file is not there."** The review proposed to look in the folder. A file whose name isn't text can't be found there by the name the comparison gives, so the code asks the commit's own list of files. The sentence for a missing file now reads "The commit does not hold this file.", which also holds for a file that is in the folder and was never committed.
- **"No longer present" with the old code unchanged.** The mark doesn't depend on what the reviewer quotes. It is set whenever the old code still stands at its place, also when the answer quotes code elsewhere.

**Tests after the review:** the 1,145 tests of the touched areas, the 298 of `camerata-api-types`, the 10 of the removal ledger, Clippy and the format check pass. In the whole unit test run of the server crate 46 other tests fail in the container this was built in, the same 46 as before the review: it runs as root, has Git settings of its own and lacks Typst. Before the review, 31 of them passed as an ordinary user without those settings. The 15 that need Typst still have to run elsewhere. The covered behavior was also broken on purpose in 20 places at once, and each of the new tests failed. No model was called.

## 8. The second review of 2026-12

The review is in `docs/reviews/inspect-changed-code-2.md` on its own branch. Its three must-fixes, all in `reinspection/changed/tree.rs`, are done: a file that was replaced is no longer taken for unchanged, the list of the commit's files comes from the commit and not from the index, and a file that was never committed isn't read as its code. Its examples are tests, which failed before. From "Later", points 1, 4 and 5 are done: a deleted file no inspection reads doesn't stop a run, the mark on "no longer present" can say that it isn't known, and each of the four breaks nothing noticed now fails a test. One of them hid a fault: a part that was cut in halves kept no list of the files it had opened, so a resume could not name them. It keeps one now.

**Open:**

- **A sparse checkout with a sparse index** is refused, which is right, but the reason is the raw text of the git library: "Cannot diff indices that contain sparse entries". It needs a sentence of its own.
- **A named pipe in place of a source file** makes the choice wait forever. Which of the reads waits wasn't traced. Very unlikely, since git can't store one.
- **The `FreezeError` sentences** are as they were. They are in the record of the earlier inspection and belong to `claude/inspection-after-fixes`.

**Joined with `feat/audit-report-export`,** which now tells the reviewer the names of the files it isn't shown. One test wrote down everything a full inspection is given, stores and returns, on that branch and here: two attempts in each of 64 settings, 25,506 lines. They are the same apart from the time of day and a running number of the stand-in.

**Tests:** in the server crate 10,400 unit tests pass as they are, and 31 more pass as an ordinary user without the Git settings of the container. One new test had a wrong assertion in that run; it was corrected and passes, as do the 564 tests of its area. The 15 tests that need Typst pass now that it is installed. The integration tests and binaries of the server and the whole command line crate give 996 passed and none failed, and the 4 doc tests pass. Clippy and the format check are clean. No model was called.
