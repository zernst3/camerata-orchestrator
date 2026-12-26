# Review: inspecting only changed code

Reviewed head: `e93ac8878` of `claude/inspect-changed-code`, against `631cb1988` of `feat/audit-report-export`. The probes and the broken versions ran on `791f5f394` with the later difference applied. That difference is two test files and four lines of the design, and it is fine.

**Verdict: four points to fix before it lands, all in the record of the earlier inspection and in one sentence. The full inspection is unchanged. I found no way for `run_scoped` to show an unread file as read.**

## Must fix

### 1. The link can name an older package than the one the client holds

- **Where:** `crates/server/src/reinspection/earlier.rs:149`, `earlier.delivered.last()`.
- **Scenario:** package A goes out and its rows are kept. Package B goes out later from the same inspection and its rows are not kept: `freeze` failed, saving failed or the switch was off for that export. The caller on `claude/inspection-after-fixes` only logs a warning then, and its comment says that "the refusal says so".
- **Wrong result:** there is no refusal. `link` returns A with A's date. I ran this: the entry's `package` was B and the link named A. The same happens when A's rows are kept after B's. Statuses would then be given to severities and decisions the client's last package doesn't have.
- **Fix:** take the kept rows whose `package` equals `earlier.package.zip_sha256`. When there are none, return `LinkRefusal::NothingDelivered`. Its sentence already says what to do. `default_earlier` (line 215) needs the same condition.

### 2. The frozen record can count more problems than the package

- **Where:** `crates/server/src/reinspection/delivered.rs:216`, `problems()`, described as "the rows that are one problem each in the package's counts".
- **Scenario:** two rows at the same file and line, one critical that the client accepted (`Ignored`) and one high that is confirmed. A closed row neither carries nor is carried (`report_export/row_facts.rs`), so both have an empty `carried_by`. The package still counts the place once (`counts_of`, `places_of`).
- **Wrong result:** in my run the package said 5 problems (critical 2, high 1, medium 1, low 1). `problems()` gave 6 with high 2. The report after the fixes takes its count of the original problems from here, so it would contradict the report the client holds.
- **Fix:** in `freeze`, group the problem rows with the same `places_of` the counts use and keep that head on each row. Then refuse when the number of problems isn't `counts.problems.total` minus `counts.problems.beside_ruled_out` of the same `json/inspection.json`.

### 3. A damaged package is kept in part instead of refused

- **Where:** `crates/server/src/reinspection/delivered.rs:251` to `283`, and lines `366` and `371`.
- **Scenario and result,** each run on a changed zip:

| Change to the package | Result today |
| --- | --- |
| Rows missing from `json/inspection.json` (2 of 5 left) | Kept, 1 problem instead of 3 |
| `carried_by` missing | Kept, 4 problems instead of 3 |
| `disposition_kind` missing | Kept, every decision lost |
| `kind` missing | Kept, a row that said `unspecified` now says `defect` |
| The record of another package | Kept under the other package's hash |
| File missing, JSON cut, half a zip, unknown severity, unknown row | Refused, as it should be |

- **Why it matters:** the function promises "nothing is kept then, never a part". No caller can produce these today, because the zip was made a moment before. The promise is still untrue, and the check is one comparison.
- **Fix:** refuse at the start when the SHA-256 of `released.bytes` isn't `package.zip_sha256`. Refuse a row in which `kind`, `carried_by` or `disposition_kind` is absent (empty is fine). The count in point 2 finds missing rows.

### 4. "The file is not there." is said of files that are there

- **Where:** `crates/server/src/reinspection/changed/tree.rs:56`.
- **Scenario:** a commit changes `Cargo.lock`, `yarn.lock`, a source map in `dist/`, an image or a link in `node_modules/`, an object file in `target/` or a file whose name is not valid text.
- **Wrong result:** each is listed as left out with "The file is not there." They are all in the commit. The operator would look for a file that was never missing.
- **Fix:** in `why_not_read`, use that sentence only when the path is missing from the folder (`symlink_metadata`, as `gone` does at line 78). Otherwise say "An inspection does not read this file."

## Later

1. **"No longer present" with the old code unchanged.** An answer that quotes the original faulty line, still at its old place, counts as `NoLongerPresent` and the run is complete. That can be right when the fix is in a caller. It should carry a mark, so that a person looks at it. Place: `questions.rs`, after the check at line 528.
2. **Tests to add.** The code below is right, and no test would notice if it broke:
   - A file read in part: `Read::InPart` is never produced by a test. The stand-in reads a file whole or not at all.
   - `is_complete()` when all files were read and only a rule has no answer.
   - An edited headline, a place of another source and the newest of two kept packages in the record.
   - The copy of the link from the run to the finished inspection (`lib.rs:1269`).
   - Files hidden from git's status, a changed binary file, a removed path that is new again, a high problem and an absorbed place in the choice after the fixes.
   - A quote or an old place the reviewer never opened. Both checks in `questions.rs` (512 and 528) can go without a test failing.
3. **A changed limit goes unnoticed.** See question 1. Pin one full brief and its limits beside `KEYS`.
4. **The mark leaves out part of the rule text.** It holds each rule's id and directive, but not its title, severity range or options, which are in the checklist too. With the same `library` string and other titles a resume replayed everything (0 calls). Add the rendered checklist to `mark_of`, or say in `Rules::library` that it must change with any text.
5. **`checkpoints: None` keeps parts all the same** when the caller runs inside another run's folder: `with_run_checkpoints(None)` doesn't clear the outer one. The parts have their own mark, so nothing wrong is replayed. The comment "None keeps none" is untrue there.
6. **`context_read` misses files.** It lists what the parts opened. A file opened by the call between the parts isn't in it (run), nor is one opened for a question (read).
7. **The lists for comparing app and server** are asked for when that switch is on (the brief grows from 4841 to 7624 characters), and `run_scoped` throws them away. Switch them off in its options.
8. **A folder inside a repository** gives "no changes in files an inspection reads" although a file changed. The app refuses to save such a folder, but one saved before that rule can exist. `tree::read` could refuse it with `repo_path_rule::enclosing_root`.
9. **Small texts.** The `FreezeError` sentences start in lower case and pass on raw parser text. `docs/USER_GUIDE.md` lists `inspect_changed_code` but not `inspection_after_fixes`. `reinspection.rs` names `docs/design/inspection-after-fixes.md`, which isn't on this branch.

## The five questions

### 1. The full inspection is unchanged: yes

I read the path without a scope line by line and found no difference. Then I compared the two versions by running them. One test file, put into both, writes down everything a full inspection is given and gives: briefs, follow-up turns, limits, every file of each room, rows, failures, usage and every saved checkpoint. It covers 16 cases, among them several parts, a problem found between the parts, the rule index, the app and server lists, every kind of stop with its resume, skipped files, the spending limit and an empty repository. **All 24,157 lines are the same, apart from the time of day.**

**Would the branch's own test notice a change?** Mostly. It compares a full inspection with a run in which every file was chosen, and both go through the same code:

| Broken on purpose | Only in the full inspection | In the code both share |
| --- | --- | --- |
| A file left out | Noticed | Noticed, by many older tests |
| A rule left out | Noticed | Noticed, by many older tests |
| Another key | Noticed | Noticed, by the pinned keys |
| Another limit | Noticed | **Not noticed by any test** |

`GET /api/feature-flags` returns two more fields, both off. That is the only visible difference.

### 2. Nothing unread looks clean: holds

| Case | Result |
| --- | --- |
| Read in part, then the next turn fails | `InPart` with the lines, not complete |
| Skipped, then stopped (failed, refused, spending limit) | `NotRead` with the reason, not complete |
| A rule nobody answers | Named as open, not complete |
| A question without an answer | `Open`, not complete |
| A question about a file the inspection doesn't read | `CannotTell` with the reason |
| A chosen file that is gone | `NotRead`, not complete |
| The earlier commit is gone, or one of two repositories fails | The whole choice is refused |
| A submodule added, changed, removed or with changes of its own | Refused |
| A renamed file | Chosen, with its old path as removed |
| A problem in a file nobody chose | In a list of its own, never lost |
| A tracked file that `.gitignore` hides | Chosen when committed, refused when edited |

Point 4 above is about the reason given, not about a missing file.

### 3. Resume and two runs at once: holds

Two callers in one folder at the same time each got their own rows. On resume each got its own rows again without a call. A mark without the caller is noticed by three tests. No test covers the rest of the mark (model, options, standards, library, files).

### 4. The record of a delivered package: not yet

Changed severities, headlines and rules are kept as delivered. So are decisions, accepted, merged and ruled-out rows. A later decision or a second export changes nothing in it. Points 1 to 3 are what is missing.

### 5. Nothing can be reached with the switches off: holds

No route, command or screen calls `run_scoped`, `choose`, `estimate`, `link`, `freeze`, `keep_delivered` or `record_earlier`. Only tests do. `run_scoped` also checks its switch before anything else. A default of "on" is noticed by two tests.

## Broken on purpose

I broke 64 places, one at a time, and ran 1056 tests of the touched modules on each. **41 were noticed, 23 were not.** A test elsewhere in the crate could still notice one of the 23.

| Area | Noticed | Not noticed |
| --- | --- | --- |
| Full inspection | File or rule left out (4 ways), limit, part key, joints key, both prompts, files served, standards, files owed between the parts, parts kept | A limit in the shared code |
| Result of a run | Row in an unchosen file shown as a row or dropped, its note lost, unreadable file not named, a standard decided from a few files | Read in part shown as read in full, read in part counted as whole, failed part ignored, open question ignored (its failed part still catches it) |
| Refusals | Switch, spending limit, other commit, missing file | A limit that can't be enforced, files hidden from the status |
| Mark | Caller | Files, model, options, standards, library |
| Questions | No answer read as an answer, quote that isn't in the file, stopped turn counted or stored, failed part not named | Quote never opened, old place never opened |
| Choice and estimate | Failing repository skipped, changed in whitespace only, left-out file not listed, every file priced | Binary change, path removed and new again, only critical problems counted, absorbed places |
| Record | Severity, decision, carried row, ruled-out row, unknown row, who found it, second export | Headline, places of other sources, first instead of last package, link not copied, link set on a resumed run |
| Switch | On by default | |

## How it was checked

- No model was called and nothing on the reviewed branch was changed. The probes and the broken versions are not on any branch.
- All 1056 tests of the touched modules pass. Four other tests fail here on both versions, because this machine runs as root: three on writes that must fail, one on the folder a session runs in.
- On `e93ac8878` the format check and Clippy are green. The light set of crate tests was still running when I looked.
- Not checked: anything a model would do with the new prompts, and the whole test suite of the crate.
