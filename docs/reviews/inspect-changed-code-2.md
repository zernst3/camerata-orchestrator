# Second look at `claude/inspect-changed-code`

- Reviewed head: `748c6942fe79fdace66f66f75454d8ea249439d5` (issue 264)
- Compared with: `2f70cff57ded66b6a7c07daa94b061e9008386bf`, the head of `feat/audit-report-export`, which the branch has merged in
- First review: `docs/reviews/inspect-changed-code.md`

**Must-fix 4 is solved for the case I reported, but not for the cases next to it.** A run can still say that a file is missing that is there. It can also read a folder with a missing file as the code of its commit. Three must-fixes are left, all in one function. With the switch off nothing changes, and the 15 Typst tests pass.

## Must fix

All three are in `crates/server/src/reinspection/changed/tree.rs`. Each example is a repository with `src/a.rs` to `src/e.rs`, `Cargo.lock` and `yarn.lock`. The later commit changed `src/a.rs` and the two lock files.

### 1. A file that was replaced counts as unchanged (line 104)

A changed path stops the run only when the walk read it or when nothing at all stands at its path (`symlink_metadata(...).is_err()`). When something else stands there, the change is dropped without a word.

| What is in the folder, not committed | Result now |
|---|---|
| `src/b.rs` is a link to `src/a.rs`, a dead link or an empty folder | Accepted. `src/b.rs` is missing from the code and named nowhere |
| `src/a.rs` (changed in the commit) is a link | Accepted. "a symbolic link; what it points to is not read through it" |
| `src/a.rs` is an empty folder | Accepted. "An inspection does not read this file." |
| `src/a.rs` has grown past 1 MB | Accepted. "over the 1 MB file size limit" |
| `src` is a link to another folder | Accepted. **No file is read at all**, and "not chosen" is 0 |

In the commit all of them are ordinary source files. In `run_scoped` the first row ends with `is_complete() == true`. A question about the replaced file gets "The file is not among the files the inspection reads."

**Fix:** refuse a changed path that the commit has, that the walk didn't read and that an inspection would read by its name. That is: `is_admissible_text(path)`, not `is_noise_path(path, ...)` with the same extra folders as the walk and not in `excluded`. Keep the check for a path where nothing stands. An edited lock file is then still no reason to refuse.

### 2. "The commit does not hold this file." about a file it does hold (line 148)

`in_commit` is filled from Git's index, not from the commit. The comment says "With no difference the index is the commit", but a difference in a file that the walk doesn't read is let through.

- `git rm --cached Cargo.lock`, and the file stays in the folder. Result: accepted, with "`Cargo.lock`: The commit does not hold this file." It is in the commit and in the folder.
- The same with `src/a.rs`, when `.git/info/exclude` names it. Result: accepted. The one changed source file isn't chosen, with the same untrue sentence.

**Fix:** fill it from the commit: `repo.index_from_tree(&repo.head_tree_id_or_empty()?)` in place of the entries of `repo.index_or_empty()`. The index is still needed for the hidden files. The second example then also needs the fix of point 1 to be refused.

### 3. A file that was never committed is read as the code of the commit (lines 115 to 123)

The walk and `git status` don't ignore the same files. A file that only the status ignores is read, and nothing says that it isn't in the commit.

- `.gitignore` has `gen/` and `.ignore` has `!gen/`, which people write so that a search tool finds generated files. `gen/x.rs` is in the folder and was never committed. Result: accepted, and `gen/x.rs` is among the files of the commit.
- The same with `src/new.rs`, when the repository's own `core.excludesFile` names it.

The reviewer can then open this file, and the count of files that were not chosen is one too high.

**Fix:** after the walk, count every file of `walk.files` that isn't in `in_commit` (from the commit, see point 2) as not committed.

**I tried the three fixes together in a copy.** Every example above was then refused or got the right sentence. All 318 tests of `reinspection`, the scoped runs and the checkpoints passed. An edited, new or untracked lock file was still accepted.

## Later

1. **A deleted file that no inspection reads** still stops the run: a deleted `Cargo.lock` gives "The folder has changes that are not in the commit: Cargo.lock.", but an edited one doesn't. Safe, but not consistent. The rule by name of point 1 could decide this too.
2. **A sparse checkout with a sparse index** is refused with a raw library text: "Cannot diff indices that contain sparse entries". The refusal is right.
3. **A named pipe in place of a source file** makes the choice wait forever. I didn't trace which of the reads waits. Very unlikely.
4. **`old_code_unchanged` is `false` when it can't be known:** the quote is empty, the line is 0 or the line is past the end of the file. The field's text says that a person looks at a set mark, so an unset one reads as "it changed". `Option<bool>` or `true` would be safer.
5. **Four breaks no test notices** (18 of 22 were noticed): a cut part names no opened files (`scope.rs`, `part_records`), the old quote isn't redacted before it is compared (`questions.rs`, `old_code_stands`), the rule's own fields are left out of the mark (the checklist covers most of them) and the code of the files is left out of the mark. The last two matter least, because the commit is part of the key.
6. The `FreezeError` sentences are as they were. The author says so.

## The four questions

### 1. Must-fix 4

Solved: lock files, images, source maps, object files, links in `node_modules`, names that aren't text, names with spaces, accents or quotation marks and files over the size limit in the commit. I tried 60 folders. These were refused as they should be: a deleted file (also behind a split index, a linked worktree, a file system monitor or an ignore rule), a missing index, a sparse checkout, a changed mode, changed line ends, an edit with the same size and time, a folder below the root, a bare repository and a work folder that is set elsewhere. A linked worktree, a folder reached through a link and a clone inside another repository are accepted, which is right. What is left is above.

### 2. The points under "Later"

| Point of the first review | Now |
|---|---|
| Mark when the old code still stands | Done. Works with other spacing and line ends and up to three lines away |
| No folder means nothing kept | Done, also inside another run. `with_run_checkpoints` works as before for its two callers |
| The mark covers titles, options, model and library | Done, each with a test that fails without it |
| Files opened between the parts and for questions | Done. After a resume the same files are named, without a new call |
| Lists of app and server | Not asked for any more |
| Folder inside a repository | Refused, with the root in the sentence |
| Pinned brief and limits of a full inspection | Done |
| User guide and the name of the design file | Done |

I found no new fault in these changes. Points 1 and 3 above were there before. Point 2 is what the fix for must-fix 4 left open.

### 3. The switch

**Same result.** I ran one test file in both versions. It writes down everything a full inspection is given and gives in 16 cases: 24,157 lines, all the same apart from the time of day. A client package, an internal one and the saved inspection are the same too (5,064 lines), apart from the build's commit and the hashes that follow from it. Nothing in the product calls `run_scoped` or `choose` yet.

### 4. The 15 tests that need Typst

**All 15 pass.** I installed the pinned program with `scripts/ci-install-typst.sh` (0.15.0, checksum checked). Without it the same 15 fail: 6 in `release_gate`, 6 in `report_export`, 2 in `client_wording` and 1 in `xlsx_export`. With it I also ran all tests about exports, packages and the release gate: 2016 passed, none failed.

## How this was checked

- Read: every change since the first review.
- Run: about 80 probes, 22 breaks on purpose, the two comparisons and the tests of `reinspection`, the scoped runs, the checkpoints and the exports.
- Not run: the whole test suite to its end and anything a model would do. Nothing in the author's branch was changed.

VERDICT: CHANGES
