Cloud review (Semgrep, the later points)
Head: db0ad6bb9c1320b6aa782119ae6b04eca3b70103
VERDICT: APPROVE

Read: the one commit against its parent 72b6aa1dc, and the commit texts of claude/kind-bohr-m5d67y up to
f4caccb15.

## Must-fixes

None.

## 1. Read, but named as not read, or the other way round

I made 10,200 small files in eight languages: whole and broken code, with and without a byte order mark,
comment blocks, triple quotes, Windows line ends and UTF-16. The real Semgrep read them, and the program's own code
said which count as not read. In the second lot of 6,000, each language had a fault that Semgrep reports. A file with
a row was read for sure, so it must not be on the list.

- **A file that was read, named as not read:** 10 of 6,000, all odd, and always in the harmless direction:
  - 7 in Rust, where the only line that could be read starts with an attribute: `#[inline] fn f() { … }`. The `#` is
    taken for a comment. That was so before this commit.
  - 3 in JavaScript and TypeScript with a `/*` that is never closed: Semgrep went on after it, the program does not.

  The rows of these files stay in the report. Only the note "could read nothing of" is wrong there (Later 1).
- **Byte order mark, comment block, triple quotes:** right in every file I looked at.
- **UTF-16:** no file with that mark had a row, in any of the eight languages. So "not read at all" is true.
- **Not read, but taken as read in part:** this remains wherever something small is left over, as
  `package a;`, `using System;`, an import or `'use strict';` before a class that Semgrep can't read. Then the
  note says "could not read every part of", and the rules read clean. That is the known open point the owner approved.
  But in Java and C# nearly every file starts with such a line, so there it is the usual case (Later 2).

## 2. `files_left_out_for_time`

- **Filled for every way?** There is one way that a file is left out for its time: the second run, for files over
  64 KB. There the list has every file that the note names or counts. Tried with the real Semgrep. A file on which
  a single check ran out of time isn't on it. That fits the name, and its note names it.
- **When the second run is over the limit too,** the list is empty: Semgrep counts as a tool that failed, and the
  package is held.
- **An older saved inspection:** it is read, and the list is empty. An inspection without such files is saved
  without the field, so it looks as before. The recheck compares the ledger in the report with the one on file. Both are
  saved after the tools ran, so they agree.
- **The client's folder names** stay whole, `non_github/…` and `homework (problem 3) solution/…` among them. With the new line
  in `names_of_files` switched off, a test fails.
- **A second pass** over a repository replaces its list and leaves the others alone. I tried it; no test holds it (Later 3).

## 3. Temporary files

With the real Semgrep and the whole pass, I looked during the run, right after it and eight seconds later:

| End | Left in the system's folder | Left beside the private copy |
|---|---|---|
| Normal | nothing | nothing |
| Over the limit, second run done | nothing | nothing |
| Over the limit twice | nothing | nothing |
| Stopped after 1 second and after 5 | nothing | nothing |

During the run they are in `mirror-target/<name>/semgrep-temp`. That is beside the copy that Semgrep reads and inside the folder of
this one run. So they can't get into a scan, and the package is made from the report, not from that folder. If the app is
killed, they are in the run folder that the sweep at the next start removes; that part I only read. A folder name with
blanks and "ü" is no trouble for Semgrep, which matters for the app's folder on a Mac.

## 4. 60 seconds for each megabyte

Yes, a run that is never done is still ended, both times, and its processes with it. The time is finite for every
size, since only files of up to 1 MB are counted. The price is a longer wait: with 100 MB of code, 110 minutes for the
first run and up to 110 more for the second (Later 4).

## Later

1. A file for which Semgrep reports a row was read. Taking the files with a row off the list of unread ones makes the
   note exact in all 10 cases above.
2. Ask the owner once more about files read in part, with this number at hand: a Java or C# file of which only
   `package` or `using` could be read leaves all its rules clean. A small step would be to count such lines like comments.
3. A test for `record_left_out_for_time` on two repositories and a second pass. With its `retain` switched off, all tests pass.
4. Count the limit of the second run from the files it reads. Most of the wait for a large repository would go away.
5. A few comment lines are still over 100 signs: in `semgrep_reach.rs` above `record_file`, and in `invoke.rs` and
   `semgrep_run_tests.rs`.

## Tests

- With Semgrep 1.185.0, all passed: `scan_tools` 200, `xlsx_export` 233, `saved` 225, `pinned_tools` 95, `scan_ledger` 93,
  `diagnostic_bundle` 37, `scan_mirror` 28, `client_wording` 12, `unfinished` 11, `repo_names` 6, `client_suppressions` 5,
  `files_in_notes`, `exec_receivers` and `scan_jobs` 4 each. All tests with `semgrep` in the name passed too, the live ones among
  them. The one that failed by chance last time has its 20 seconds.
- Seven new conditions switched off one at a time: six make a test fail, the seventh is Later 3.
- `cargo fmt --check` is clean.
- Not run: the whole suite of the crate, the user interface, and anything on a Mac or on Windows.
