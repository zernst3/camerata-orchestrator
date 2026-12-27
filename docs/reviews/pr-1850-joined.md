Cloud review (accurate findings and false alarms, joined)
Head: 1e162fe2d1ffe1fbff44eb3d6a1d610641d57736
VERDICT: APPROVE

Read: what the joining added, compared with 3689a7a5d and with the false alarms' own head 56ab01fec.
The checks themselves, approved at 66be74759, were not reviewed again.

## Must-fixes

None.

## The four points

1. **An unfinished check called clean: not found.** 400 packages with random content, made as the
   program makes them: one to three repositories (on GitHub or not), Semgrep running out of time or
   of memory on files with odd names or on no named file, with and without a row, and the rule also
   read in part, judged, not applicable or carried over from an earlier inspection. Looked at: every
   sheet of the workbook, every JSON file, the strengths, the scorecard and the number of rules with
   a gap. The rule with the open check was never called clean for the repository concerned. It
   counted as one gap each time, and the note named the repository and the files. "Clean" stood only
   in the cells of the other repositories, on "Patterns across services", which is right. The PDF
   was read in the runs of point 2. In 9 of the 400 the package was refused, because my test marked
   a rule as "did not run" although it had a row. The program doesn't write that state.
2. **The sentence for the operator: in no client file.** The mark "read in part" was set on the
   rule, on each other level and on all at once, together with an unfinished check on two rules, for
   one repository, two, and two with one outside GitHub: 15 projects, each as the client's package
   and as the operator's own. All workbook parts, JSON, CSV and the PDF were searched. The client's
   package never held the sentence or the mark, and it always named the unfinished check in the
   workbook, the PDF and the JSON. The operator's own package held both.
3. **File names.** 34 odd names in 6 kinds of note, alone and first in a list, and 11 lists in 5
   notes through the whole export. Commas, brackets, quotes, `a:12.ts`, a trailing full stop,
   "and 3 more" inside a name, non-ASCII signs and a name holding our own next sentence come through
   whole. One kind of name is cut (Later 1). A repository's name was still shortened beside all of
   them but one (Later 2). A path of the operator's machine can't get through by this: that check
   (`release_gate/operator_paths.rs`) doesn't use the names of the client's files.
4. **The join.** `Cargo.lock`, `crates/ui/Cargo.toml` and `deny.toml` are as on 3689a7a5d. I joined
   the two sides again by machine and compared: nothing of either side is missing. What differs is
   replaced on purpose: the separate list of unfinished checks in `xlsx_export.rs` is now the kind
   `NotFinished`, and the recorded output `both-comparisons-off.txt` is the one of 3689a7a5d.

## Later

1. **A list of files ends too early at ". " before a capital letter or a digit**
   (`files_in_notes.rs`, `up_to_its_full_stop`). It affects the files that could not be copied and
   the includes that were not followed. With `Week 1. Setup/a.ts, homework (problem 3) solution/a.ts`
   only `Week 1` is read, so the second name counts as words of ours and the export is refused. In a
   project that also has a repository outside GitHub, `non_github/a.ts` after such a name loses its
   folder in the client's files and the package goes out. No problem is lost and no rating changes.
   It needs a file that could not be copied, a numbered folder, and a name that reads like ours, all
   in one list, so it does not hold up the build. For the dependency audit's copy note it is a small
   step back: the reader on 3689a7a5d took the list up to the last full stop. The other two notes
   were not read there at all. A way out: end the list only where one of our known sentences starts
   (the openings `dep_audit.rs` already knows), or at the end of the text.
2. A file `non_github/shop/a.ts` named in a note of the repository `non_github/shop` itself: the
   repository's name is then not shortened, and the release check stops the package. Nothing wrong
   goes out.
3. Older than this join: the notes about runtime versions name files too (`homework (problem 3)/.nvmrc
   line 1`), and `files_named_in` doesn't know them. In a direct test of the check such a name was
   refused; I did not run it through a whole package.

## Tests

- Unit tests of `files_in_notes`, `client_wording`, `client_text`, `dep_audit`, `release_gate`,
  `report_export`, `scan_tools`, `xlsx_export`, `scan_ledger`, `scan_mirror`, `routes::scan_jobs` and
  `integrity_gate`: 2,353 passed, 1 failed
  (`the_gate_refuses_the_operators_home_directory_on_every_surface`), which fails in this container
  on every head I tested.
- `package_same_as_table_e2e` 16, `package_named_fault_e2e` 2, `package_says_what_was_decided_e2e` 9:
  all passed. `cargo fmt --check` is clean.
- Not done: the full run (it is on GitHub), clippy, the recorded output of the command line, and
  switching off the new parts one by one to see a test fail.
- The throwaway tests were not pushed.
