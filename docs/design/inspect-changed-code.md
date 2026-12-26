# Inspecting changed code: the groundwork (#264, G3 and G2)

**Status: being built.** Everything here is behind `CAMERATA_FEATURE_INSPECT_CHANGED_CODE`, which is off by default. The rulings on #264 of 2026-12-08, 2026-12-22 and 2026-12-23 hold; where section 3 of the comment of 2026-12-05 says otherwise, they win.

## 1. The scoped run

`run_scoped` (`agent_finder/run/scoped.rs`) reviews a given list of files of one repository at one commit. It returns its result and stores nothing: it has no handle on a store of inspections, so it can't change one. It doesn't take the project's claim on a run. The caller does both.

**Request**

| Part | What it holds |
| --- | --- |
| Tree | A folder and the commit it stands at. Any checkout will do, not only the project's own. A folder at another commit, or with changes that were not committed, is refused. |
| Files | Each chosen file with its reason. |
| Rules | The rules, their library and its version, and the standards already set for rules with options. The caller picks them: the current library each month, the original one after the fixes. |
| Questions | Direct questions about places: rule, place and quoted code. May be empty. |
| Spending | The caller's own meter and limit. |
| Caller | Its kind (monthly, after the fixes, check of a fix) and its id. |

**Result:** the rows in the chosen files; what was read of each chosen file; the unchanged files that were read for context; one answer per question; the rules each part answered and the ones it left open; what was used, by step; and every part that failed. `is_complete()` is true only when each chosen file was read whole, each question was answered and no part failed.

**Refused before anything is spent:** the switch is off, the AI review is blocked, the limit is already reached or can't be enforced, the folder isn't at the commit, nothing was asked for.

## 2. Section 3 of 2026-12-05 against today's code

| It says | Today |
| --- | --- |
| A full inspection is the same planner with every file chosen | Holds, and is kept: `find_repo` calls the same function without a scope. Prompts, parts, keys and rows of a full inspection stay as they are, and a test compares the two. |
| The tree is given to the reviewer, the chosen files are owed | Not so today. A part is served only its own files and the files it imports, up to 30 percent of its size. The delta path hands over the changed files alone. Section 3 below. |
| A read state for each file from the trace | Exists (`coverage.rs`) and is reused. Reading a context file covers nothing. |
| Rows only in owed files | Today a problem outside the part becomes a lead, then a row that needs a decision. A scoped run sets these apart. |
| The key of a part holds the caller, the commit and the files | Today it holds the repository, a number and the file names. A scoped run puts a scope mark in front: caller, commit and a digest of files, code, rules and questions. |
| Client lock, model input check, secret removal | Exist where the reviewer is built and where the room is filled. A scoped run goes through the same two places. |
| Questions with a checked answer | New. A step of its own, with its own prompt. |

New since then: the conventions step. It takes the way most places follow as the standard. Over a few changed files that is no evidence: one file that breaks the convention would become the convention. So the caller passes the standards of the earlier inspection. A rule with options and no standard is held open, never decided from the changed files.

## 3. A fault between a changed and an unchanged file

The reviewer of a scoped run can open and search **every** file of the repository. Only the chosen files count as covered. Its prompt gets one more paragraph: which files import the part and which it imports, to follow a change into them, and to report the fault at the changed line.

- **Caught:** a fault that shows from the changed side. A function that changed what it returns while an unchanged caller expects the old value, a check that was removed and that an unchanged route relied on, a call that no longer fits an unchanged function.
- **Not promised:** the reviewer has to open the other file, and nothing makes it. Links that the imports don't show (a queue, a name in a string, a database column) are found only when it searches for them. A fault that lies in an unchanged file alone is outside a monthly inspection by ruling.
- **Never lost in silence:** a problem noted in an unchanged file isn't a row. It goes to a list of its own in the result, which is for the operator. The files read for context are listed too.

## 4. Resume

The caller gives a folder for checkpoints. A finished part is stored under its key, so a resume pays only for what is left. The scope mark keeps lines of a full inspection, of another run or of changed code from being replayed. A failed part is named, and it is run again, in halves after a stop that would repeat. A question without an answer is asked once more and then named as open; it never counts as "no longer present".

## 5. Which files are read

`reinspection/changed.rs` compares the earlier commit with the current one through the existing diff map (#427) and the file walk of a full inspection. No model is called and nothing is written.

- **Reasons:** changed, new, renamed from another path, changed in whitespace only and, only after the fixes, holds an original critical or high problem. The purpose is an input. A monthly inspection doesn't accept earlier problems at all.
- **Listed and not read:** removed files, and changed files the inspection never reads (generated, binary, too large, excluded), each with the reason Coverage uses.
- **Size (#450):** files and counted lines by reason beside the whole repository. Above 60 percent of the lines a full inspection is recommended.
- **Rewritten history:** a commit that is gone is refused with the sentence "Rescan changes" uses. A repository without changes reads "no changes. Not read." The choice is made once and saved by the caller, so a resume reads the same files.

**From "Rescan changes"** the code reuses the reading of git, the file walk and the refusals. It doesn't reuse the carried findings, the made-up earlier record or the job, because these replace the project's current inspection.

## 6. Estimate

A pure function plans the parts of the chosen files with the same planner and prices them with the same rates, with the full inspection's estimate beside it. Reading for context isn't in the rates, which were fitted on full inspections.
