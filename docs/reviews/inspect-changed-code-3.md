Cloud review (inspection of changed code, third look)
Head: 5ec793b79a41ea5b47c154156973ff14d321665e
VERDICT: APPROVE

**My three must-fixes are solved. Points 1, 4 and 5 of "Later" are right and the join with `feat/audit-report-export` lost nothing.** With the switch off a full inspection is the same as on feat. What is left are small notes.

Read: every change since `748c6942`, the head of my second look. Paths are in `crates/server/src/`.

## My three must-fixes

I ran every example of my second look again, with other cases next to them: 46 folders in all.

| Example | Now |
|---|---|
| `src/b.rs` is a link, a dead link, an empty folder or a folder with a file in it | Refused, and `src/b.rs` is named |
| `src/a.rs` is a link or an empty folder, is over 1 MB, isn't text or has one very long line | Refused, named |
| `src` is a link to another folder, or is gone | Refused: "src/a.rs, src/b.rs, src/c.rs and 2 more" |
| `Cargo.lock` was taken out of the index and is still in the folder | Accepted: "An inspection does not read this file." The untrue sentence is gone |
| `src/a.rs` was taken out of the index and is named in `.git/info/exclude` | Refused, named |
| `gen/x.rs` is ignored by Git and not by the walk | Refused, named |
| `src/new.rs` is named in the repository's own `core.excludesFile` | Refused, named |

No folder was accepted that shouldn't be. Lock files that are edited, new, deleted or replaced by a link don't stop a run. The same holds for images, `dist` and `.min.js` files.

Each of the three has a test that fails without its fix.

## Points 1, 4 and 5 of "Later"

- **1. A deleted file that no inspection reads:** a deleted `Cargo.lock` is accepted.
- **4. `old_code_unchanged`:** it is empty when there is no quote, the line is 0 or the line is past the end of the file. The text of the field says that a person looks unless it is known that the old code is gone.
- **5. The four breaks no test noticed:** all four are noticed now. The author found a real fault behind one of them: a part that was cut in halves lost its list of opened files. It is stored now, and only for a run over chosen files.

## The join

**Nothing got lost.** The names of the files the reviewer isn't shown reach every call on both ways: the parts, the call that looks between the parts, the questions and the room without rule files. The four conflicts keep both sides, and nothing else of feat is changed.

**The same with the switch off.** I ran one test file on both branches. It writes down what a full inspection is given, stores and returns, in 145 runs: 257,905 lines, all the same apart from times. A client package, an internal one and the saved inspection are the same too (5,064 lines), apart from the build's commit and the hashes that follow from it.

**A correction to my second look:** its comparison never reached the call between the parts, because one part of its made-up repository always failed. This one reaches it.

### Would the author's comparison notice a difference?

**I can't say it of the 25,506 lines.** That test isn't on the branch, only its result is. What is on the branch are the fixed values in `every_file_chosen.rs`. I changed a full inspection in ten ways to see what they notice:

| Change | Tests on the branch | My comparison |
|---|---|---|
| One more space in the brief of a part, or in the one of the call between the parts | Noticed | Noticed |
| A part's room serves every file | Noticed | Noticed |
| Another key for the stored call between the parts | Noticed | Noticed |
| That call isn't told about the files it isn't shown | Noticed | Noticed |
| Records of the parts are kept | Noticed | Not written down |
| Another source for a counted way | Noticed by two older tests | Noticed |
| Another stored word for a part that was cut | **Not noticed** | Noticed |
| The room without rule files loses the names | **Not noticed** | Not noticed |
| A rule with neither a default nor a choice gets no standard | **Not noticed** | Not noticed |

By reading, the last three are as on feat.

## Later

1. **Pin the last three rows of the table.** The third matters most: `conventions.rs` has a new line right there (`None if set_before.is_some()`), and it decides whether a report names a standard.
2. **Four breaks in the new code that no test notices.** Three make the check refuse too much: without the noise filter, without the agreed exclusions or without the check of the name (`tree.rs`, `by_name`). The fourth leaves the names of the files that are not shown out of the mark (`scoped.rs`, `mark_of`).
3. **More is refused now than before, always on the safe side.** An edit in a file that Git holds and `.gitignore` or `.ignore` names stops the run, although no inspection reads it. So does an edit in a file with a "generated" header or one that was over 1 MB in the commit already.
4. **A new file whose name isn't text** and that was never committed is accepted, which is right. But the reviewer is told that it is in the repository: `keep_what_is_committed` leaves `names_not_text` out. Don't just add it to the list, because the walk writes such a name in another way than `in_commit` does. Very unlikely.
5. Points 2, 3 and 6 of my second look are in the design as open.

## Joining it with `claude/inspection-after-fixes`

You asked whether anything beyond keeping both sides needs care. I joined the two in a copy (`5ec793b7` and `49132ecd`), keeping both sides. It builds, and 459 of 460 tests of both areas pass. The last one needs an ordinary user and fails here without the join too.

- **`diff_map.rs`:** the conflict cuts through the end of a function. One needs its closing bracket back. Keep both functions: **`changed_files` counts a file that was only renamed, and `changed_paths` doesn't.** Don't merge them. The report after the fixes says "Changed files read in full: n of m" from the second, and the choice of files comes from the first, so the two numbers can differ.
- **`docs/USER_GUIDE.md`:** both sides have the row `inspection_after_fixes`. Keep the one from `claude/inspection-after-fixes` and add only the row `inspect_changed_code`. With both sides the switch is listed twice.
- **One mark, two meanings:** `old_code_unchanged` can be empty here ("nobody can say"). `code_unchanged` there is only yes or no. Whoever hands it over has to turn "empty" into a doubt and not into "no". Otherwise a problem can read "Fixed".
- **Two types are named `ChangedFile`,** in `diff_map.rs` and in `after_fixes/statuses.rs`. They live in different modules, so this is only a matter of reading.

## How this was checked

- Run: 46 folders, 26 breaks on purpose with the 1,026 tests of the reviewer, the reinspection and the checkpoints, and the two comparisons. One of those tests fails here in any case, because it needs an ordinary user.
- Not run: the whole test suite and anything a model would do. Nothing in the author's branch was changed.
